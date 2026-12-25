//! Previews from Steam's public Store, Community and Web APIs.
use crate::{
	http,
	routes::Target,
	steam,
	text::{group_digits, to_plain_text, truncate},
};
use futures_util::future::join;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::collections::HashMap;
use worker::Url;

const CACHE_SECONDS: u32 = 300;

pub struct Preview {
	pub section: &'static str,
	pub title: String,
	pub description: String,
	pub image: Option<String>,
}

impl Preview {
	fn new(section: &'static str, title: &str, description: &str, image: Option<String>) -> Self {
		Self {
			section,
			title: truncate(title, 200),
			description: truncate(description, 900),
			image: image.filter(|url| url.starts_with("https://")),
		}
	}
}

pub async fn fetch(target: Target<'_>, key: &str) -> Option<Preview> {
	match target {
		Target::App(id, section) => {
			let game = app(&id).await?;
			let title = if section == "Game hub" { game.name } else { format!("{} :: {section}", game.name) };
			Some(Preview::new(section, &title, &game.short_description, game.header_image))
		}
		Target::UserSection { vanity, user, section, review } => {
			let id = if vanity { steam::resolve_vanity(user, 1, key).await.ok()? } else { user.to_owned() };
			if let Some(appid) = review {
				let (player, game) = join(steam::get_player(&id, key), app(appid)).await;
				let game = game?;
				let title = format!("{} :: Review for {}", player.ok()?.personaname, game.name);
				return Some(Preview::new(section, &title, "Read the review on Steam", game.header_image));
			}
			let player = steam::get_player(&id, key).await.ok()?;
			let title = format!("{} :: {section}", player.personaname);
			Some(Preview::new(section, &title, "", player.avatarfull))
		}
		Target::Group(owner, name) => {
			let details = group(owner, name).await?.group_details;
			let mut description = details.headline;
			if let Some(count) = details.member_count {
				if !description.is_empty() {
					description.push_str(" • ");
				}
				description += &format!("{} members", group_digits(count));
			}
			Some(Preview::new("Group", &details.group_name, &description, details.avatar_full))
		}
		Target::Discussion { owner, name, forum, topic } => {
			let group = group(owner, name).await?;
			discussion(group, forum, topic, key).await
		}
		Target::Announcement { owner, name, post } => announcement(owner, name, post, key).await,
		Target::Listing(id, hash) => listing(id, hash).await,
		Target::MarketSearch(appid, query) => {
			let game = match appid {
				Some(id) => app(&id).await,
				None => None,
			};
			let title = game.as_ref().map_or_else(
				|| "Steam Community Market".to_owned(),
				|g| format!("{} :: Community Market", g.name),
			);
			let search = query.split_whitespace().collect::<Vec<_>>().join(" ");
			let description =
				if search.is_empty() { String::new() } else { format!("Search results for {search}") };
			Some(Preview::new("Market search", &title, &description, game.and_then(|g| g.header_image)))
		}
		// Landing pages have no specific resource to look up.
		Target::Workshop => Some(Preview::new("Workshop", "Steam Workshop", "Browse community creations", None)),
		Target::Market => {
			Some(Preview::new("Community Market", "Steam Community Market", "Browse market listings", None))
		}
	}
}

async fn public_json<T: DeserializeOwned>(url: &str) -> Option<T> {
	let response = http::get(url, json!({"Accept": "application/json"}), CACHE_SECONDS).await.ok()?;
	serde_json::from_slice(&http::bytes(response).await.ok()?).ok()
}

#[derive(Deserialize)]
struct AppResponse {
	success: bool,
	data: Option<App>,
}

#[derive(Deserialize)]
struct App {
	name: String,
	#[serde(default)]
	short_description: String,
	header_image: Option<String>,
}

async fn app(id: &str) -> Option<App> {
	let url = format!("https://store.steampowered.com/api/appdetails?appids={id}&filters=basic&l=english");
	let mut apps: HashMap<String, AppResponse> = public_json(&url).await?;
	let result = apps.remove(id)?;
	result.data.filter(|game| result.success && !game.name.is_empty())
}

// Steam's Community XML API returns group metadata and members in the same
// response. Only deserialize the group identity and public summary.
#[derive(Deserialize)]
struct Group {
	#[serde(rename = "groupID64")]
	id: String,
	#[serde(rename = "groupDetails")]
	group_details: GroupDetails,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupDetails {
	group_name: String,
	#[serde(default)]
	headline: String,
	avatar_full: Option<String>,
	member_count: Option<u64>,
}

async fn group(owner: &str, name: &str) -> Option<Group> {
	let url = format!("https://steamcommunity.com/{owner}/{name}/memberslistxml/?xml=1");
	let response = http::get(&url, json!({"Accept": "application/xml"}), CACHE_SECONDS).await.ok()?;
	let data = http::bytes(response).await.ok()?;
	quick_xml::de::from_reader(&data[..]).ok()
}

#[derive(Deserialize)]
struct ForumResponse {
	forum_details: ForumDetails,
	topics: Vec<Topic>,
}

#[derive(Deserialize)]
struct ForumDetails {
	is_public_forum: bool,
}

#[derive(Deserialize)]
struct Topic {
	gidforumtopic: String,
	title: String,
	originalpost_accountid: Option<u32>,
	full_text: Option<String>,
	textpreview: Option<String>,
	#[serde(default)]
	deleted: bool,
}

async fn discussion(group: Group, forum: &str, topic: &str, key: &str) -> Option<Preview> {
	let input = json!({
		"steamid": group.id, "forumtype": "General", "gidfeature": forum,
		"gidtopics": [topic], "include_preview": true, "include_full_text": true,
	});
	let result: ForumResponse = steam::unified("IForumsService/GetTopicDetails/v1", input, key).await.ok()?;
	if !result.forum_details.is_public_forum {
		return None;
	}
	let post = result.topics.into_iter().find(|p| p.gidforumtopic == topic && !p.deleted)?;
	let mut description = to_plain_text(&post.full_text.or(post.textpreview).unwrap_or_default());
	if let Some(account) = post.originalpost_accountid.filter(|id| *id != 0) {
		let player_id = (76561197960265728u64 + u64::from(account)).to_string();
		if let Ok(author) = steam::get_player(&player_id, key).await {
			description = format!("by {}\n{description}", author.personaname);
		}
	}
	let title = format!("{} :: {}", post.title, group.group_details.group_name);
	Some(Preview::new("Discussion", &title, &description, group.group_details.avatar_full))
}

#[derive(Deserialize)]
struct EventResponse {
	success: u32,
	event: Event,
}

#[derive(Deserialize)]
struct Event {
	announcement_body: Announcement,
	jsondata: Option<String>,
}

#[derive(Deserialize)]
struct Announcement {
	gid: String,
	clanid: String,
	headline: String,
	body: String,
}

async fn announcement(owner: &str, name: &str, post: &str, key: &str) -> Option<Preview> {
	let scope = if owner != "groups" && name.bytes().all(|b| b.is_ascii_digit()) {
		format!("appid={name}")
	} else {
		let kind = if owner == "groups" { 2 } else { 3 };
		let id = steam::resolve_vanity(name, kind, key).await.ok()?.parse::<u64>().ok()?;
		format!("clan_accountid={}", id as u32)
	};
	let url = format!(
		"https://store.steampowered.com/events/ajaxgetpartnerevent?announcement_gid={post}&{scope}&lang_list=0"
	);
	let result: EventResponse = public_json(&url).await?;
	let announcement = result.event.announcement_body;
	if result.success != 1 || announcement.gid != post {
		return None;
	}
	// Event localization data is itself a JSON string. Index zero is English.
	let image = result.event.jsondata.and_then(|data| {
		let metadata: serde_json::Value = serde_json::from_str(&data).ok()?;
		let filename = metadata["localized_capsule_image"][0].as_str()?;
		Some(format!("https://clan.fastly.steamstatic.com/images/{}/{filename}", announcement.clanid))
	});
	let text = to_plain_text(&announcement.body.replace("[/p]", " "));
	Some(Preview::new("Announcement", &announcement.headline, &text, image))
}

#[derive(Deserialize)]
struct Prices {
	success: bool,
	lowest_price: Option<String>,
	median_price: Option<String>,
}

async fn listing(appid: &str, hash: &str) -> Option<Preview> {
	let name = percent_decode_str(hash).decode_utf8().ok()?;
	if name.trim().is_empty() || name.contains(char::is_control) {
		return None;
	}
	let mut url = Url::parse("https://steamcommunity.com/market/priceoverview/").ok()?;
	url.query_pairs_mut()
		.append_pair("appid", appid)
		.append_pair("currency", "1")
		.append_pair("market_hash_name", &name);
	let (prices, game) = join(public_json::<Prices>(url.as_str()), app(appid)).await;
	let prices = prices.filter(|p| p.success)?;
	let mut details = Vec::new();
	if let Some(game) = game {
		details.push(game.name);
	}
	if let Some(price) = prices.lowest_price {
		details.push(format!("Lowest {price} USD"));
	}
	if let Some(price) = prices.median_price {
		details.push(format!("Median {price} USD"));
	}
	Some(Preview::new("Market listing", &name, &details.join(" • "), None))
}
