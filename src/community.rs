//! Previews from Steam's public Store, Community and Web APIs.
mod user;

use crate::{
	emojis::{self, Icon},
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

pub enum Details {
	Standard,
	Submissions(Vec<Submission>),
	Reviews { game: String, rating: String, total: u64, percent: f64, recent: usize, recent_positive: usize },
	Review { verdict: &'static str, stats: Vec<String>, text: String },
}

pub struct Submission {
	pub title: String,
	pub url: String,
	pub image: Option<String>,
	pub game: Option<String>,
	pub subscribers: Option<u64>,
	pub views: Option<u64>,
	pub favorites: Option<u64>,
	pub updated: Option<u64>,
}

pub struct Preview {
	pub section: &'static str,
	pub title: String,
	pub description: String,
	pub description_icon: Option<Icon>,
	pub image: Option<String>,
	pub details: Details,
}

impl Preview {
	fn new(section: &'static str, title: &str, description: &str, image: Option<String>) -> Self {
		Self {
			section,
			title: truncate(title, 200),
			description: truncate(description, 900),
			description_icon: None,
			details: Details::Standard,
			image: image.filter(|url| url.starts_with("https://")),
		}
	}

	fn with_icon(mut self, icon: Icon) -> Self {
		self.description_icon = Some(icon);
		self
	}
}

pub async fn fetch(target: Target<'_>, key: &str) -> Option<Preview> {
	match target {
		Target::App(id, "Reviews") => user::app_reviews(&id, key).await,
		Target::App(id, section) => {
			let game = app(&id).await?;
			let title = if section == "Game hub" {
				game.name
			} else {
				format!("{} :: {section}", game.name)
			};

			Some(Preview::new(section, &title, &game.short_description, game.header_image))
		}

		Target::UserSection { vanity, user, page } => {
			let id = if vanity {
				steam::resolve_vanity(user, 1, key).await.ok()?
			} else {
				user.to_owned()
			};

			user::fetch(&id, page, key).await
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

			let description = if search.is_empty() {
				String::new()
			} else {
				format!("Search results for {search}")
			};

			Some(
				Preview::new("Market search", &title, &description, game.and_then(|g| g.header_image))
					.with_icon(emojis::SEARCH),
			)
		}

		// Landing pages have no specific resource to look up.
		Target::Workshop => Some(
			Preview::new("Workshop", "Steam Workshop", "Browse community creations", None).with_icon(emojis::LINK),
		),
		Target::Market => Some(
			Preview::new("Community Market", "Steam Community Market", "Browse market listings", None)
				.with_icon(emojis::LINK),
		),
	}
}

async fn public_json<T: DeserializeOwned>(url: &str) -> Option<T> {
	let response = http::get(url, json!({"Accept": "application/json"}), CACHE_SECONDS)
		.await
		.ok()?;
	let body = http::bytes(response).await.ok()?;

	serde_json::from_slice(&body).ok()
}

#[derive(Deserialize)]
struct AppResponse {
	success: bool,
	data: Option<App>,
}

#[derive(Deserialize)]
struct App {
	#[serde(deserialize_with = "crate::text::steam_text")]
	name: String,
	#[serde(default)]
	#[serde(deserialize_with = "crate::text::steam_text")]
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
	#[serde(deserialize_with = "crate::text::steam_text")]
	group_name: String,
	#[serde(default)]
	#[serde(deserialize_with = "crate::text::steam_text")]
	headline: String,
	avatar_full: Option<String>,
	member_count: Option<u64>,
}

async fn group(owner: &str, name: &str) -> Option<Group> {
	let url = format!("https://steamcommunity.com/{owner}/{name}/memberslistxml/?xml=1");
	let response = http::get(&url, json!({"Accept": "application/xml"}), CACHE_SECONDS)
		.await
		.ok()?;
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
	#[serde(deserialize_with = "crate::text::steam_text")]
	title: String,
	originalpost_accountid: Option<u32>,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	full_text: Option<String>,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	textpreview: Option<String>,
	#[serde(default)]
	deleted: bool,
}

async fn discussion(group: Group, forum: &str, topic: &str, key: &str) -> Option<Preview> {
	let input = json!({
		"steamid": group.id, "forumtype": "General", "gidfeature": forum,
		"gidtopics": [topic], "include_preview": true, "include_full_text": true,
	});

	let result: ForumResponse = steam::unified("IForumsService/GetTopicDetails/v1", input, key)
		.await
		.ok()?;

	if !result.forum_details.is_public_forum {
		return None;
	}

	let post = result
		.topics
		.into_iter()
		.find(|p| p.gidforumtopic == topic && !p.deleted)?;
	let body = post.full_text.or(post.textpreview).unwrap_or_default();
	let mut description = to_plain_text(&body);
	let mut byline = None;

	if let Some(account) = post.originalpost_accountid.filter(|id| *id != 0) {
		let player_id = (76561197960265728u64 + u64::from(account)).to_string();

		if let Ok(author) = steam::get_player(&player_id, key).await {
			description = format!("by {}\n{description}", author.personaname);
			byline = Some(emojis::GROUP);
		}
	}

	let title = format!("{} :: {}", post.title, group.group_details.group_name);
	let mut preview = Preview::new("Discussion", &title, &description, group.group_details.avatar_full);
	preview.description_icon = byline;
	Some(preview)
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
	#[serde(deserialize_with = "crate::text::steam_text")]
	headline: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	body: String,
}

async fn announcement(owner: &str, name: &str, post: &str, key: &str) -> Option<Preview> {
	let scope = if owner != "groups" && name.bytes().all(|b| b.is_ascii_digit()) {
		format!("appid={name}")
	} else {
		let kind = if owner == "groups" { 2 } else { 3 };
		let steam_id = steam::resolve_vanity(name, kind, key).await.ok()?;
		let id = steam_id.parse::<u64>().ok()?;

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
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	lowest_price: Option<String>,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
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

	let price_request = public_json::<Prices>(url.as_str());
	let (prices, game) = join(price_request, app(appid)).await;
	let prices = prices.filter(|p| p.success)?;
	let has_price = prices.lowest_price.is_some() || prices.median_price.is_some();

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

	let preview = Preview::new("Market listing", &name, &details.join(" • "), None);
	Some(if has_price {
		preview.with_icon(emojis::PRICE)
	} else {
		preview
	})
}
