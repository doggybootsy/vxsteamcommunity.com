//! Only profile previews need the extra API calls. Author lookups stay lightweight.
use crate::{
	color::Tint,
	emojis, http,
	steam::{self, Player, request},
	text::{group_digits, iso_date, truncate},
};
use futures_util::future::{join, join3, join4};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Badges {
	player_level: Option<u32>,
	badges: Option<Vec<serde::de::IgnoredAny>>,
}

#[derive(Deserialize)]
struct Activity {
	#[serde(default)]
	games: Vec<Game>,
}

#[derive(Deserialize)]
pub struct Game {
	pub appid: u32,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub name: String,
	#[serde(default)]
	pub playtime_2weeks: u32,
	pub playtime_forever: Option<u32>,
}

#[derive(Deserialize)]
struct ProfileXml {
	#[serde(deserialize_with = "crate::text::steam_text")]
	summary: String,
}

#[derive(Deserialize)]
struct Equipped {
	animated_avatar: Option<Artwork>,
	profile_background: Option<Artwork>,
}

#[derive(Deserialize)]
struct Artwork {
	image_large: Option<String>,
}

impl Artwork {
	fn url(self) -> Option<String> {
		let path = self.image_large.filter(|path| path.starts_with("items/"))?;
		Some(format!("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/{path}"))
	}
}

async fn bio(id: &str) -> Option<String> {
	let url = format!("https://steamcommunity.com/profiles/{id}/?xml=1");
	let response = http::get(&url, json!({"Accept": "application/xml"}), 600).await.ok()?;
	let data = http::bytes(response).await.ok()?;
	let xml: ProfileXml = quick_xml::de::from_reader(&data[..]).ok()?;

	// Only use plain summaries. Steam can also return rich HTML inside the XML field.
	let summary = xml.summary.replace("<br>", " ").replace("<br />", " ");
	let text = summary.split_whitespace().collect::<Vec<_>>().join(" ");
	if text.is_empty() || text == "No information given." || text.contains("</") || text.contains("<img") {
		return None;
	}

	Some(truncate(&text, 240))
}

#[derive(Deserialize)]
struct Library {
	game_count: u32,
	games: Option<Vec<OwnedGame>>,
}

#[derive(Deserialize)]
struct OwnedGame {
	playtime_forever: Option<u32>,
}

#[derive(Deserialize)]
struct FriendsResponse {
	friendslist: Friends,
}

#[derive(Deserialize)]
struct Friends {
	// Discard individual IDs and friendship dates.
	friends: Vec<serde::de::IgnoredAny>,
}

#[derive(Default)]
pub struct Profile {
	pub player: Player,
	pub tint: Tint,
	pub background: Option<String>,
	pub level: Option<u32>,
	pub badges: Option<usize>,
	pub friends: Option<usize>,
	pub owned: Option<u32>,
	pub library_minutes: Option<u64>,
	pub bio: Option<String>,
	pub games: Vec<Game>,
}

pub async fn fetch(id: &str, key: &str) -> Result<Profile, String> {
	let player = steam::player_summary(id, key, 120).await?;
	let mut profile = Profile { player, ..Profile::default() };
	if profile.player.communityvisibilitystate != Some(3) {
		return Ok(profile);
	}

	let params = &[("key", key), ("steamid", id)];
	let library_params = [("key", key), ("steamid", id), ("include_played_free_games", "1")];
	let friend_params = [("key", key), ("steamid", id), ("relationship", "friend")];
	let avatar = profile.player.avatarfull.as_deref().unwrap_or_default();

	// Start the optional requests together. Each result can fail independently.
	let profile_requests = join4(
		request::<Badges>("IPlayerService/GetBadges/v1", params, 1800),
		request::<Activity>("IPlayerService/GetRecentlyPlayedGames/v1", params, 600),
		bio(id),
		request::<Equipped>("IPlayerService/GetProfileItemsEquipped/v1", params, 1800),
	);

	let library_requests = join3(
		request::<Library>("IPlayerService/GetOwnedGames/v1", &library_params, 1800),
		steam::api::<FriendsResponse>("ISteamUser/GetFriendList/v1", &friend_params, 1800),
		crate::thumbnail::try_get_thumbnail(avatar),
	);

	let (profile_results, library_results) = join(profile_requests, library_requests).await;
	let (badges, activity, summary, equipped) = profile_results;
	let (library, friends, thumbnail) = library_results;

	if let Ok(stats) = badges {
		profile.level = stats.player_level;
		profile.badges = stats.badges.map(|list| list.len());
	}

	if let Ok(mut activity) = activity {
		activity
			.games
			.retain(|g| g.playtime_2weeks > 0 && g.appid != 0 && !g.name.trim().is_empty());
		activity
			.games
			.sort_by_key(|game| std::cmp::Reverse(game.playtime_2weeks));
		profile.games = activity.games;
	}

	if let Ok(items) = equipped {
		profile.background = items.profile_background.and_then(Artwork::url);

		if let Some(avatar) = items.animated_avatar.and_then(Artwork::url) {
			profile.player.avatarfull = Some(avatar);
		}
	}

	if let Ok(data) = library {
		profile.owned = Some(data.game_count);

		// Avoid presenting a partial total when playtime is hidden.
		if let Some(games) = data.games.filter(|list| list.len() == data.game_count as usize) {
			profile.library_minutes = games.iter().map(|game| game.playtime_forever.map(u64::from)).sum();
		}
	}

	profile.tint = thumbnail.and_then(|image| image.tint).unwrap_or_default();
	profile.friends = friends.ok().map(|data| data.friendslist.friends.len());
	profile.bio = summary;

	Ok(profile)
}

impl Profile {
	pub fn flag(&self) -> Option<String> {
		let code = self.player.loccountrycode.as_ref()?;
		if self.player.communityvisibilitystate != Some(3)
			|| code.len() != 2
			|| !code.bytes().all(|b| b.is_ascii_uppercase())
		{
			return None;
		}

		code.bytes()
			.map(|b| char::from_u32(0x1f1e6 + u32::from(b - b'A')))
			.collect()
	}

	pub fn vanity(&self) -> Option<&str> {
		if self.player.communityvisibilitystate != Some(3) {
			return None;
		}

		let path = self.player.profileurl.strip_prefix("https://steamcommunity.com/id/")?;
		let name = path.trim_end_matches('/');
		if name.is_empty() || name.eq_ignore_ascii_case(&self.player.personaname) {
			return None;
		}

		Some(name)
	}

	pub fn stats(&self, badge_prefix: &str, extra: Option<Tint>) -> Vec<String> {
		let mut details = Vec::new();
		if let Some(level) = self.level {
			details.push(format!("{}Level {level}", emojis::TROPHY.optional(extra)));
		}

		if let Some(count) = self.badges {
			details.push(format!("{badge_prefix}{}", count_label(count as u64, "badge")));
		}

		if let Some(count) = self.owned {
			details.push(emojis::LIBRARY.optional(extra) + &count_label(u64::from(count), "game"));
		}

		details
	}

	pub fn library_stats(&self, tint: Option<Tint>) -> Vec<String> {
		let mut details = Vec::new();
		if let Some(minutes) = self.library_minutes {
			details.push(format!("{}{} played", emojis::ACTIVITY.optional(tint), lifetime(minutes)));
		}

		if let Some(count) = self.friends {
			details.push(emojis::FRIENDS.optional(tint) + &count_label(count as u64, "friend"));
		}

		details
	}

	pub fn private(&self) -> bool {
		matches!(self.player.communityvisibilitystate, Some(1 | 2))
	}

	pub fn playing(&self) -> Option<&str> {
		self.player
			.gameextrainfo
			.as_deref()
			.filter(|game| !self.private() && !game.is_empty())
	}

	pub fn joined(&self) -> Option<u32> {
		self.player.timecreated.filter(|&time| !self.private() && time > 0)
	}

	pub fn description(&self) -> String {
		if self.private() {
			return "Private profile".to_owned();
		}

		let mut details = Vec::new();
		if let Some(game) = self.playing() {
			details.push(format!("Playing {game}"));
		}

		details.extend(self.stats("", None));
		details.extend(self.library_stats(None));

		if let Some(created) = self.joined() {
			details.push(format!("Member since {}", &iso_date(created)[..10]));
		}

		if !self.games.is_empty() {
			details.push(format!("{} in the last two weeks", recent_time(&self.games)));
		}

		if details.is_empty() {
			return self.bio.clone().unwrap_or_else(|| "Steam profile".to_owned());
		}

		let mut text = details.join(" • ");
		if let Some(bio) = &self.bio {
			text += &format!("\n{bio}");
		}

		truncate(&text, 300)
	}
}

pub fn recent_time(games: &[Game]) -> String {
	let minutes = games.iter().map(|game| u64::from(game.playtime_2weeks)).sum();
	duration(minutes)
}

pub fn activity_heading(games: &[Game]) -> String {
	let time = recent_time(games).replace(' ', "");
	format!("**Recent Activity** – {time} • {}", count_label(games.len() as u64, "game"))
}

pub fn lifetime(minutes: u64) -> String {
	if (1..60).contains(&minutes) {
		return "<1h".to_owned();
	}

	format!("{}h", group_digits(minutes / 60))
}

pub fn duration(minutes: u64) -> String {
	match (minutes / 60, minutes % 60) {
		(0, m) => format!("{m}m"),
		(h, 0) => format!("{}h", group_digits(h)),
		(h, m) => format!("{}h {m}m", group_digits(h)),
	}
}

fn count_label(count: u64, noun: &str) -> String {
	format!("{} {noun}{}", group_digits(count), if count == 1 { "" } else { "s" })
}
