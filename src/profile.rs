//! Public profile data shared with the games, badges and friends pages.
pub mod card;

use crate::{
	color::Tint,
	emojis, http,
	steam::{self, Player, request},
	text::{group_digits, iso_date, truncate},
	thumbnail,
};
use futures_util::join;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;

// Start this budget only after Steam confirms the profile is public.
// Allow the full one-second avatar fetch, even on a cache miss.
const DETAILS_MS: u64 = 1_200;

#[derive(Deserialize)]
pub struct Badges {
	pub player_level: Option<u32>,
	pub player_xp: Option<u64>,
	pub player_xp_needed_to_level_up: Option<u64>,
	pub badges: Option<Vec<EarnedBadge>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EarnedBadge {
	pub badgeid: u32,
	pub appid: u32,
	pub level: u32,
	pub xp: Option<u64>,
	pub completion_time: u32,
	pub border_color: u32,
}

pub async fn badges(id: &str, key: &str) -> Option<Badges> {
	request("IPlayerService/GetBadges/v1", &[("key", key), ("steamid", id)], 1800)
		.await
		.ok()
}

#[derive(Deserialize)]
struct Activity {
	total_count: Option<u32>,
	#[serde(default)]
	games: Vec<Game>,
}

#[derive(Clone, Deserialize)]
pub struct Game {
	#[serde(default)]
	pub appid: u32,
	#[serde(default, deserialize_with = "crate::text::steam_text")]
	pub name: String,
	#[serde(default)]
	pub playtime_2weeks: u32,
	pub playtime_forever: Option<u32>,
}

pub async fn recent_games(id: &str, key: &str) -> Option<Vec<Game>> {
	let params = [("key", key), ("steamid", id)];
	let mut activity: Activity = request("IPlayerService/GetRecentlyPlayedGames/v1", &params, 600)
		.await
		.ok()?;
	activity
		.games
		.sort_by_key(|game| std::cmp::Reverse(game.playtime_2weeks));
	let mut seen = HashSet::new();
	activity
		.games
		.retain(|g| g.playtime_2weeks > 0 && g.appid != 0 && !g.name.trim().is_empty() && seen.insert(g.appid));
	// An empty object can mean that the user's game details are private.
	(!activity.games.is_empty() || activity.total_count == Some(0)).then_some(activity.games)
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
pub struct Library {
	pub game_count: u32,
	pub games: Option<Vec<Game>>,
}

impl Library {
	// Avoid presenting a partial total when playtime is hidden.
	pub fn minutes(&self) -> Option<u64> {
		let games = self
			.games
			.as_ref()
			.filter(|list| list.len() == self.game_count as usize)?;
		games.iter().map(|game| game.playtime_forever.map(u64::from)).sum()
	}
}

pub async fn library(id: &str, key: &str, include_names: bool) -> Option<Library> {
	let mut params = vec![("key", key), ("steamid", id), ("include_played_free_games", "1")];
	if include_names {
		params.push(("include_appinfo", "1"));
	}
	request("IPlayerService/GetOwnedGames/v1", &params, 1800).await.ok()
}

#[derive(Deserialize)]
struct FriendsResponse {
	friendslist: Friends,
}

#[derive(Deserialize)]
struct Friends {
	friends: Vec<Friend>,
}

// Never retain individual Steam IDs.
#[derive(Deserialize)]
pub struct Friend {
	pub friend_since: Option<u32>,
}

pub async fn friends(id: &str, key: &str) -> Option<Vec<Friend>> {
	let params = [("key", key), ("steamid", id), ("relationship", "friend")];
	let data: FriendsResponse = steam::api("ISteamUser/GetFriendList/v1", &params, 1800).await.ok()?;
	Some(data.friendslist.friends)
}

#[derive(Default)]
pub struct Profile {
	pub player: Player,
	pub tint: Tint,
	pub image_cache: thumbnail::CacheStatus,
	pub partial: bool,
	pub background: Option<String>,
	pub level: Option<u32>,
	pub badges: Option<usize>,
	pub friends: Option<usize>,
	pub owned: Option<u32>,
	pub library_minutes: Option<u64>,
	pub bio: Option<String>,
	pub games: Vec<Game>,
}

pub async fn fetch(id: &str, key: &str) -> Result<Profile, steam::Error> {
	let player = steam::get_player(id, key).await?;
	let mut profile = Profile { player, ..Profile::default() };
	if profile.player.restriction().is_some() {
		return Ok(profile);
	}

	// Save each result as it arrives. Dropping the join at the deadline
	// aborts pending requests and keeps all completed fields.
	let mut animated_avatar = None;
	let details = async {
		join!(
			async {
				profile.games = recent_games(id, key).await.unwrap_or_default();
			},
			async {
				profile.bio = bio(id).await;
			},
			async {
				let (tint, cache) = thumbnail::community_tint(profile.player.avatarfull.as_deref()).await;
				profile.tint = tint.unwrap_or_default();
				profile.image_cache = cache;
			},
			async {
				let params = &[("key", key), ("steamid", id)];
				let items = request::<Equipped>("IPlayerService/GetProfileItemsEquipped/v1", params, 1800).await;
				if let Ok(items) = items {
					profile.background = items.profile_background.and_then(Artwork::url);
					animated_avatar = items.animated_avatar.and_then(Artwork::url);
				}
			},
			async {
				if let Some(data) = badges(id, key).await {
					profile.level = data.player_level;
					profile.badges = data.badges.map(|list| list.len());
				}
			},
			async {
				if let Some(data) = library(id, key, false).await {
					profile.owned = Some(data.game_count);
					profile.library_minutes = data.minutes();
				}
			},
			async {
				profile.friends = friends(id, key).await.map(|list| list.len());
			},
		);
	};
	profile.partial = http::within(DETAILS_MS, details).await.is_err();

	// Sample the original avatar even when Steam returns an animated one.
	if let Some(avatar) = animated_avatar {
		profile.player.avatarfull = Some(avatar);
	}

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

	pub fn stats(&self, extra: Option<Tint>) -> Vec<String> {
		let mut details = Vec::new();
		if let Some(level) = self.level {
			details.push(format!("{}Level {level}", emojis::TROPHY.optional(extra)));
		}

		if let Some(count) = self.badges {
			details.push(emojis::MEDAL.optional(extra) + &count_label(count as u64, "badge"));
		}

		if let Some(count) = self.friends {
			details.push(emojis::FRIENDS.optional(extra) + &count_label(count as u64, "friend"));
		}

		details
	}

	pub fn library_stats(&self, tint: Option<Tint>) -> Vec<String> {
		let mut details = Vec::new();
		if let Some(count) = self.owned {
			details.push(emojis::LIBRARY.optional(tint) + &count_label(u64::from(count), "game"));
		}
		if let Some(minutes) = self.library_minutes {
			details.push(format!("{}{} played", emojis::ACTIVITY.optional(tint), lifetime(minutes)));
		}

		details
	}

	pub fn playing(&self) -> Option<&str> {
		self.player
			.gameextrainfo
			.as_deref()
			.filter(|game| self.player.restriction().is_none() && !game.is_empty())
	}

	pub fn joined(&self) -> Option<u32> {
		self.player
			.timecreated
			.filter(|&time| self.player.restriction().is_none() && time > 0)
	}

	pub fn description(&self) -> String {
		if let Some(message) = self.player.restriction() {
			return message.to_owned();
		}

		let mut details = Vec::new();
		if let Some(game) = self.playing() {
			details.push(format!("Playing {game}"));
		}

		details.extend(self.stats(None));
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
	let time = recent_time(games);
	format!("**Recent activity**\n-# Last two weeks • {time} • {}", count_label(games.len() as u64, "game"))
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

pub fn count_label(count: u64, noun: &str) -> String {
	format!("{} {noun}{}", group_digits(count), if count == 1 { "" } else { "s" })
}
