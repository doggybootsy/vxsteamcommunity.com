use super::{CACHE_SECONDS, Details, Group, Preview, app, group, public_json};
use crate::{
	steam,
	text::{group_digits, to_paragraphs, to_plain_text, truncate},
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

	fn text(&self) -> &str {
		let full = self.full_text.as_deref().filter(|text| !text.trim().is_empty());
		full.or(self.textpreview.as_deref()).unwrap_or_default()
	}

	pub fn body(&self) -> String {
		to_paragraphs(self.text())
	}

	pub fn excerpt(&self) -> String {
		to_plain_text(self.text())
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
	let Ok(result) = steam::player_summaries::<Authors>(&ids.join(","), key).await else {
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
	let mut description = post.excerpt();
	if let Some(author) = &post.author {
		description = format!("by {}\n{description}", author.personaname);
	}
	let mut preview =
		Preview::new("Discussion", &post.title, description.trim_end(), group.group_details.avatar_full)
			.with_context(&group.group_details.group_name);
	preview.details = Details::Discussion(post);
	Some(preview)
}

// Only IDs come from the pagination fragment. Titles, excerpts and visibility
// come from GetTopicDetails, even for an empty page.
fn topic_ids(fragment: &str) -> Vec<String> {
	if fragment.is_empty() {
		return Vec::new();
	}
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

struct Forum {
	description: String,
	threads: Vec<Thread>,
}

async fn forum_page(steamid: &str, path: &str, forum: &str, key: &str) -> Option<Forum> {
	let account = steamid.parse::<u64>().ok()? as u32;
	let url = format!("https://steamcommunity.com/forum/{account}/General/render/{forum}/?start=0&count=3");
	let page = public_json::<ForumPage>(&url).await.filter(|page| page.success == 1)?;
	let ids = topic_ids(&page.topics_html);
	let result = topics(steamid, forum, &ids, false, key).await?;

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
	let description = format!("{name} • {} {noun}", group_digits(page.total_count));
	let threads = result
		.topics
		.into_iter()
		.map(|post| Thread {
			url: format!("https://steamcommunity.com/{path}/{forum}/{}/", post.gidforumtopic),
			post,
		})
		.collect();
	Some(Forum { description, threads })
}

pub(super) async fn index(owner: &str, name: &str, forum: &str, key: &str) -> Option<Preview> {
	// Only the Community lookup needs to finish before we can fetch topics.
	// A slow Store response can arrive while the forum and authors load.
	let store = async { if owner == "app" { app(name).await } else { None } };
	let community = async {
		let kind = if owner == "app" { "ogg" } else { owner };
		let Some(group) = group(kind, name).await else { return (None, None) };
		let path = if owner == "ogg" && name == "753" {
			"discussions/forum".to_owned()
		} else {
			format!("{owner}/{name}/discussions")
		};
		let page = forum_page(&group.id, &path, forum, key).await;
		(Some(group.group_details), page)
	};
	let (game, (group, page)) = join(store, community).await;
	let (name, fallback, image) = if let Some(game) = game {
		(game.name, game.short_description, game.header_image)
	} else {
		let group = group?;
		(group.group_name, group.headline, group.avatar_full)
	};
	let description = page.as_ref().map_or(&fallback, |page| &page.description);
	let mut preview = Preview::new("Discussions", "Discussions", description, image).with_context(&name);
	if let Some(page) = page.filter(|page| !page.threads.is_empty()) {
		preview.details = Details::Discussions(page.threads);
	}
	Some(preview)
}
