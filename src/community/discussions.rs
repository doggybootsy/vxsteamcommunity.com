use super::{CACHE_SECONDS, Details, Group, Preview, app, group, public_json};
use crate::{
	steam,
	text::{group_digits, to_plain_text, truncate},
};
use futures_util::future::join;
use scraper::{Html, Selector};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct ForumPage {
	success: u32,
	total_count: u64,
	#[serde(default)]
	topics_html: String,
}

#[derive(Deserialize)]
struct ForumResponse {
	forum_details: ForumDetails,
	#[serde(default)]
	topics: Vec<Post>,
}

#[derive(Deserialize)]
struct ForumDetails {
	is_public_forum: bool,
	clanidowner: Option<u32>,
	gidfeature: Option<String>,
	forumtype: Option<String>,
	#[serde(default, deserialize_with = "crate::text::steam_text")]
	name: String,
}

// https://github.com/SteamTracking/Protobufs/blob/master/webui/service_forums.proto
#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Post {
	gidforumtopic: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub title: String,
	originalpost_accountid: Option<u32>,
	pub originalpost_date: Option<u32>,
	pub lastpost_date: Option<u32>,
	pub replies: Option<u32>,
	pub sticky: bool,
	pub locked: bool,
	deleted: bool,
	moved: bool,
	merged: bool,
	expired: bool,
	#[serde(deserialize_with = "crate::text::optional_steam_text")]
	full_text: Option<String>,
	#[serde(deserialize_with = "crate::text::optional_steam_text")]
	textpreview: Option<String>,
	#[serde(skip)]
	pub author: Option<Author>,
}

impl Post {
	fn player_id(&self) -> Option<String> {
		let account = self.originalpost_accountid.filter(|&id| id != 0)?;
		Some((76561197960265728u64 + u64::from(account)).to_string())
	}

	pub fn body(&self) -> String {
		let full = self.full_text.as_deref().filter(|text| !text.trim().is_empty());
		to_plain_text(full.or(self.textpreview.as_deref()).unwrap_or_default())
	}
}

#[derive(Deserialize, Clone)]
pub(crate) struct Author {
	pub steamid: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub personaname: String,
	pub avatarfull: Option<String>,
}

#[derive(Deserialize)]
struct Authors {
	players: Vec<Author>,
}

pub(crate) struct Thread {
	pub url: String,
	pub post: Post,
}

async fn authors(posts: &mut [Post], key: &str) {
	let mut ids: Vec<_> = posts.iter().filter_map(Post::player_id).collect();
	if key.is_empty() || ids.is_empty() {
		return;
	}
	ids.sort();
	ids.dedup();
	let params = [("key", key), ("steamids", &ids.join(","))];
	let Ok(result) = steam::request::<Authors>("ISteamUser/GetPlayerSummaries/v2", &params, CACHE_SECONDS).await
	else {
		return;
	};
	for post in posts {
		if let Some(id) = post.player_id() {
			post.author = result
				.players
				.iter()
				.find(|a| a.steamid == id && !a.personaname.trim().is_empty())
				.cloned();
		}
	}
}

async fn topics(steamid: &str, forum: &str, ids: &[String], full: bool, key: &str) -> Option<ForumResponse> {
	let input = json!({
		"steamid": steamid, "forumtype": "General", "gidfeature": forum,
		"gidtopics": ids, "include_preview": true, "include_full_text": full,
	});
	// Public forum details work anonymously, including when there are no topics.
	let mut result: ForumResponse =
		steam::request("IForumsService/GetTopicDetails/v1", &[("input_json", &input.to_string())], CACHE_SECONDS)
			.await
			.ok()?;
	let details = &result.forum_details;
	let account = steamid.parse::<u64>().ok()? as u32;
	if !details.is_public_forum
		|| details.forumtype.as_deref().is_some_and(|kind| kind != "General")
		|| details.clanidowner.is_some_and(|id| id != account)
		|| details.gidfeature.as_deref().is_some_and(|id| id != forum)
	{
		return None;
	}

	// Steam can omit posts or return them in a different order. Never fetch
	// author data for removed posts or topics outside the requested page.
	result.topics.retain(|post| {
		!post.deleted
			&& !post.moved
			&& !post.merged
			&& !post.expired
			&& !post.title.trim().is_empty()
			&& ids.contains(&post.gidforumtopic)
	});
	result
		.topics
		.sort_by_key(|post| ids.iter().position(|id| *id == post.gidforumtopic));
	result.topics.dedup_by(|a, b| a.gidforumtopic == b.gidforumtopic);
	authors(&mut result.topics, key).await;
	Some(result)
}

pub(super) async fn discussion(group: Group, forum: &str, topic: &str, key: &str) -> Option<Preview> {
	let result = topics(&group.id, forum, &[topic.to_owned()], true, key).await?;
	let post = result.topics.into_iter().next()?;
	let title = format!("{} :: {}", post.title, group.group_details.group_name);
	let mut description = post.body();
	if let Some(author) = &post.author {
		description = format!("by {}\n{description}", author.personaname);
	}
	let mut preview = Preview::new("Discussion", &title, description.trim_end(), group.group_details.avatar_full);
	preview.details = Details::Discussion(post);
	Some(preview)
}

// Only IDs come from the pagination fragment. Titles, excerpts and visibility
// come from GetTopicDetails, even for an empty page.
fn topic_ids(fragment: &str) -> Vec<String> {
	let fragment = Html::parse_fragment(fragment);
	let selector = Selector::parse("[data-gidforumtopic]").expect("static forum selector");
	let mut ids = Vec::new();
	for node in fragment.select(&selector) {
		let Some(id) = node.attr("data-gidforumtopic") else { continue };
		if id.bytes().all(|b| b.is_ascii_digit())
			&& id.parse::<u64>().is_ok_and(|n| n > 0)
			&& !ids.iter().any(|value| value == id)
		{
			ids.push(id.to_owned());
			if ids.len() == 3 {
				break;
			}
		}
	}
	ids
}

async fn populate(preview: &mut Preview, steamid: &str, path: &str, forum: &str, key: &str) {
	let Ok(id) = steamid.parse::<u64>() else { return };
	let account = id as u32;
	let url = format!("https://steamcommunity.com/forum/{account}/General/render/{forum}/?start=0&count=3");
	let Some(page) = public_json::<ForumPage>(&url).await.filter(|page| page.success == 1) else {
		return;
	};
	let ids = topic_ids(&page.topics_html);
	let Some(result) = topics(steamid, forum, &ids, false, key).await else {
		return;
	};

	// A built-in forum can return a localization token instead of a label.
	let label = result.forum_details.name.trim();
	let name = if !label.is_empty() && !label.starts_with('#') {
		truncate(label, 96)
	} else if forum == "0" {
		"General Discussions".to_owned()
	} else {
		format!("Forum {forum}")
	};
	let noun = if page.total_count == 1 { "topic" } else { "topics" };
	preview.description = format!("{name} • {} {noun}", group_digits(page.total_count));
	if !result.topics.is_empty() {
		let threads = result
			.topics
			.into_iter()
			.map(|post| Thread {
				url: format!("https://steamcommunity.com/{path}/{forum}/{}/", post.gidforumtopic),
				post,
			})
			.collect();
		preview.details = Details::Discussions(threads);
	}
}

fn group_header(group: &Group) -> Preview {
	let details = &group.group_details;
	let title = format!("{} :: Discussions", details.group_name);
	Preview::new("Discussions", &title, &details.headline, details.avatar_full.clone())
}

pub(super) async fn fetch(id: &str, forum: &str, key: &str) -> Option<Preview> {
	let (game, group) = join(app(id), group("ogg", id)).await;
	let mut preview = if let Some(game) = game {
		let title = format!("{} :: Discussions", game.name);
		Preview::new("Discussions", &title, &game.short_description, game.header_image)
	} else {
		group_header(group.as_ref()?)
	};
	if let Some(group) = group {
		populate(&mut preview, &group.id, &format!("app/{id}/discussions"), forum, key).await;
	}
	Some(preview)
}

pub(super) async fn group_index(owner: &str, name: &str, forum: &str, key: &str) -> Option<Preview> {
	let group = group(owner, name).await?;
	let mut preview = group_header(&group);
	let path = if owner == "ogg" && name == "753" {
		"discussions/forum".to_owned()
	} else {
		format!("{owner}/{name}/discussions")
	};
	populate(&mut preview, &group.id, &path, forum, key).await;
	Some(preview)
}
