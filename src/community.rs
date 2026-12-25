//! Previews from Steam's public Store, Community and Web APIs.
pub(crate) mod achievements;
pub(crate) mod announcement;
pub(crate) mod badges;
mod changelog;
pub(crate) mod discussions;
mod files;
pub(crate) mod friends;
mod html;
mod hub;
pub(crate) mod inventory;
pub(crate) mod listing;
pub(crate) mod market;
mod user;

use crate::{
	emojis::Icon,
	http,
	routes::Target,
	steam,
	text::{group_digits, html_text, truncate},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::collections::HashMap;

const CACHE_SECONDS: u32 = 300;

pub enum Details {
	Standard,
	Announcement(announcement::Post),
	Announcements(Vec<announcement::Entry>),
	Group { headline: String, summary: String, stats: Vec<String> },
	Badges(Vec<badges::Badge>),
	Changelog(Vec<changelog::Change>),
	Friends(friends::Summary),
	Listing(listing::Stats),
	Discussion(discussions::Post),
	Discussions(Vec<discussions::Thread>),
	ReviewList(Vec<user::ReviewLink>),
	Achievements(Vec<achievements::Achievement>),
	GameHub { byline: String, players: Option<u64>, achievements: Option<u64>, rating: Option<String> },
	Inventory(Vec<inventory::Item>),
	Library { games: Vec<crate::profile::Game>, most_played: bool },
	RecentGames(Vec<crate::profile::Game>),
	Market(Vec<market::Listing>),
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

pub async fn fetch(target: Target<'_>, key: &str, deadline: http::Deadline) -> Option<Preview> {
	match target {
		Target::GameHub(id) => hub::fetch(id, key).await,
		Target::AppReviews(id) => user::app_reviews(id, key).await,
		Target::MarketApp(id) => market::fetch(Some(id), None).await,
		Target::PopularFiles(query) => files::popular(query, key).await,
		Target::Changelog { file, page } => changelog::fetch(file, page).await,
		Target::Achievements(id) => achievements::fetch(id, key).await,
		Target::AppDiscussions(id, forum) => discussions::fetch(id, forum, key).await,
		Target::GroupDiscussions { owner, name, forum } => discussions::group_index(owner, name, forum, key).await,

		Target::UserSection { vanity, user, page } => {
			let id = if vanity {
				steam::resolve_vanity(user, 1, key).await.ok()?
			} else {
				user.to_owned()
			};

			user::fetch(&id, page, key, deadline).await
		}

		Target::Group(owner, name) => Some(group(owner, name).await?.group_details.preview()),
		Target::Discussion { owner, name, forum, topic } => {
			discussions::discussion(group(owner, name).await?, forum, topic, key).await
		}
		Target::Announcements { owner, name } => announcement::list(owner, name).await,
		Target::Announcement { owner, name, post } => announcement::fetch(owner, name, post, key).await,
		Target::Listing { appid, hash, detail } => listing::fetch(appid, hash, detail.as_deref()).await,

		Target::MarketSearch(appid, query) => market::fetch(appid.as_deref(), Some(&query)).await,
		Target::Market => market::fetch(None, None).await,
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

#[derive(Default, Deserialize)]
struct App {
	#[serde(deserialize_with = "crate::text::steam_text")]
	name: String,
	#[serde(default)]
	#[serde(deserialize_with = "crate::text::steam_text")]
	short_description: String,
	header_image: Option<String>,
	#[serde(default)]
	developers: Vec<String>,
	release_date: Option<hub::Release>,
	achievements: Option<hub::Achievements>,
}

// Use an ID label only when an independent Steam response confirms content for this game.
impl App {
	fn unnamed(id: &str) -> Self {
		Self { name: format!("App {id}"), ..Self::default() }
	}
}

async fn app(id: &str) -> Option<App> {
	app_details(id, "basic").await
}

async fn app_details(id: &str, filters: &str) -> Option<App> {
	let url = format!("https://store.steampowered.com/api/appdetails?appids={id}&filters={filters}&l=english");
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
	#[serde(rename = "groupURL")]
	group_url: Option<String>,
	#[serde(deserialize_with = "crate::text::steam_text")]
	group_name: String,
	#[serde(default)]
	#[serde(deserialize_with = "crate::text::steam_text")]
	headline: String,
	avatar_full: Option<String>,
	member_count: Option<u64>,
	members_online: Option<u64>,
	members_in_game: Option<u64>,
	members_in_chat: Option<u64>,
	#[serde(default)]
	summary: String,
}

impl GroupDetails {
	fn preview(self) -> Preview {
		let mut stats = Vec::new();
		if let Some(count) = self.member_count {
			stats.push(crate::profile::count_label(count, "member"));
		}
		for (count, label) in
			[(self.members_online, "online"), (self.members_in_game, "in game"), (self.members_in_chat, "in chat")]
		{
			if let Some(count) = count {
				stats.push(format!("{} {label}", group_digits(count)));
			}
		}
		let headline = truncate(self.headline.trim(), 180);
		let summary = html_text(scraper::Html::parse_fragment(&self.summary).root_element());
		let description = std::iter::once(&headline)
			.chain(&stats)
			.filter(|s| !s.is_empty())
			.map(String::as_str)
			.collect::<Vec<_>>()
			.join(" • ");
		let mut preview = Preview::new("Group", &self.group_name, &description, self.avatar_full);
		preview.details = Details::Group { headline, summary: truncate(&summary, 900), stats };
		preview
	}
}

async fn group(owner: &str, name: &str) -> Option<Group> {
	let url = format!("https://steamcommunity.com/{owner}/{name}/memberslistxml/?xml=1");
	let response = http::get(&url, json!({"Accept": "application/xml"}), CACHE_SECONDS)
		.await
		.ok()?;
	let data = http::bytes(response).await.ok()?;

	let group: Group = quick_xml::de::from_reader(&data[..]).ok()?;
	if group.group_details.group_name.trim().is_empty() || (owner == "gid" && group.id != name) {
		return None;
	}
	Some(group)
}
