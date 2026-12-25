//! The public RSS feed uses the vanity URL in each entry, including for /gid and /ogg.
use crate::{
	community::{CACHE_SECONDS, Details, Preview, group},
	http,
	text::{html_text, truncate},
};
use futures_util::future::join;
use scraper::Html;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Feed {
	channel: Channel,
}

#[derive(Deserialize)]
struct Channel {
	title: String,
	image: Option<FeedImage>,
	#[serde(default)]
	item: Vec<Item>,
}

#[derive(Deserialize)]
struct FeedImage {
	url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
	title: String,
	link: String,
	description: String,
	#[serde(rename = "pubDate")]
	date: String,
}

pub struct Entry {
	pub title: String,
	pub url: String,
	pub date: String,
	pub excerpt: String,
}

async fn channel(owner: &str, name: &str) -> Option<Channel> {
	let url = format!("https://steamcommunity.com/{owner}/{name}/rss/?l=english");
	let response = http::get(&url, json!({"Accept": "application/rss+xml"}), CACHE_SECONDS)
		.await
		.ok()?;
	let data = http::bytes(response).await.ok()?;
	Some(quick_xml::de::from_reader::<_, Feed>(&data[..]).ok()?.channel)
}

pub(crate) async fn list(owner: &str, name: &str) -> Option<Preview> {
	// Steam only accepts a numeric app ID under /ogg for RSS.
	let owner = if owner == "games" && name.bytes().all(|b| b.is_ascii_digit()) {
		"ogg"
	} else {
		owner
	};
	let numeric = matches!(owner, "ogg" | "gid");
	let identity = async { if numeric { group(owner, name).await } else { None } };
	let (feed, group) = join(channel(owner, name), identity).await;
	let feed = feed?;
	let (kind, slug) = if numeric {
		let slug = group.as_ref()?.group_details.group_url.as_deref()?;
		(if owner == "ogg" { "games" } else { "groups" }, slug)
	} else {
		(owner, name)
	};
	if !crate::routes::vanity(slug) {
		return None;
	}
	let base = format!("https://steamcommunity.com/{kind}/{slug}/announcements/detail");
	let mut entries = Vec::new();
	for item in feed.item {
		let Some((prefix, post)) = item.link.trim_end_matches('/').rsplit_once('/') else { continue };
		if !prefix.eq_ignore_ascii_case(&base)
			|| item.title.trim().is_empty()
			|| !post.bytes().all(|b| b.is_ascii_digit())
			|| !post.parse::<u64>().is_ok_and(|n| n > 0)
		{
			continue;
		}
		let url = format!("{base}/{post}");
		if entries.iter().any(|entry: &Entry| entry.url == url) {
			continue;
		}
		let text = html_text(Html::parse_fragment(&item.description).root_element());
		let date = item
			.date
			.split_whitespace()
			.skip(1)
			.take(3)
			.collect::<Vec<_>>()
			.join(" ");
		entries.push(Entry {
			title: truncate(&item.title, 96),
			url,
			date: truncate(&date, 24),
			excerpt: truncate(&text.replace(r"\[", "["), 180),
		});
		if entries.len() == 3 {
			break;
		}
	}
	let first = entries.first()?;
	let name = feed.title.trim().trim_end_matches(" RSS Feed");
	if name.trim().is_empty() {
		return None;
	}
	let image = feed
		.image
		.map(|img| img.url)
		.or_else(|| group?.group_details.avatar_full);
	let title = format!("{name} :: Announcements");
	let mut preview = Preview::new("Announcements", &title, &format!("Latest • {}", first.title), image);
	preview.details = Details::Announcements(entries);
	Some(preview)
}
