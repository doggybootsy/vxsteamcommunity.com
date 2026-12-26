//! The Web API has no author-only feed. Read only public review cards from
//! Steam's English profile pages, never page metadata, scripts or edit controls.
use super::{Author, Details, Preview, Review, ReviewLink, app};
use crate::{
	community::html::{self, Page, first, selector},
	community::hub,
	text::{group_digits, html_text, truncate},
};
use futures_util::future::join_all;
use scraper::{ElementRef, Html};
use serde::Deserialize;

fn vote(label: ElementRef<'_>) -> Option<bool> {
	match html_text(label).to_ascii_lowercase().as_str() {
		"recommended" => Some(true),
		"not recommended" => Some(false),
		_ => None,
	}
}

fn matches_author(owner: &str, id: &str, profile: &str) -> bool {
	let owner = owner.trim_end_matches('/');
	owner == format!("https://steamcommunity.com/profiles/{id}")
		|| owner.eq_ignore_ascii_case(profile.trim_end_matches('/'))
}

struct Entry {
	appid: u32,
	voted_up: bool,
	text: String,
}

fn entry(root: ElementRef<'_>, id: &str, profile: &str) -> Option<Entry> {
	let title = first(root, ".vote_header .title a")?;
	let (owner, game) = title.attr("href")?.trim_end_matches('/').rsplit_once("/recommended/")?;
	if !matches_author(owner, id, profile) {
		return None;
	}
	let appid = game.parse::<u32>().ok().filter(|&id| id > 0)?;
	let capsule = first(root, "a.game_capsule_ctn")?.attr("href")?.trim_end_matches('/');
	if capsule != format!("https://steamcommunity.com/app/{appid}") {
		return None;
	}
	let content = first(root, ".rightcol > .content")?;
	Some(Entry { appid, voted_up: vote(title)?, text: truncate(&html_text(content), 160) })
}

fn list(document: &Html, id: &str, profile: &str) -> (Option<u64>, Vec<Entry>) {
	let total = html::count(document);
	let mut items = Vec::new();
	for row in document.select(&selector(".review_list .review_box .review_box_content")) {
		if let Some(item) = entry(row, id, profile)
			&& !items.iter().any(|previous: &Entry| previous.appid == item.appid)
		{
			items.push(item);
			if items.len() == 3 {
				break;
			}
		}
	}
	(total, items)
}

/// Only a transport failure can be replaced by a showcase or recent activity.
pub(super) async fn populate(preview: &mut Preview, id: &str, profile: &str, page: u32) -> bool {
	let path = format!("profiles/{id}/recommended/?l=english&p={page}");
	let (total, entries) = match html::fetch(&path).await {
		Page::Public(doc) => list(&doc, id, profile),
		Page::Missing => return true,
		Page::Unavailable => return false,
	};
	if entries.is_empty() {
		if total == Some(0) {
			preview.description = "No public reviews".to_owned();
			preview.description_icon = None;
		}
		return true;
	}

	let mut description = match total {
		Some(1) => "1 review".to_owned(),
		Some(n) if n >= entries.len() as u64 => format!("{} reviews", group_digits(n)),
		_ => "Public reviews".to_owned(),
	};
	if page > 1 {
		description += &format!(" • Page {page}");
	}

	let items = join_all(entries.into_iter().map(async |entry| {
		let appid = entry.appid;
		let (title, image) = match app(&appid.to_string()).await {
			Some(game) => (truncate(&game.name, 72), game.header_image.filter(|url| url.starts_with("https://"))),
			None => (format!("App {appid}"), None),
		};
		ReviewLink {
			title,
			url: format!("https://steamcommunity.com/profiles/{id}/recommended/{appid}/"),
			image,
			verdict: Some(super::super::verdict(entry.voted_up)),
			text: entry.text,
		}
	}))
	.await;
	preview.description = description;
	preview.description_icon = None;
	preview.details = Details::ReviewList(items);
	true
}

// A present but unavailable review must not be replaced with an older cached
// feed entry. Only use the game feed when the page request itself failed.
pub(super) async fn single(id: &str, profile: &str, appid: u32, key: &str) -> Option<Review> {
	let path = format!("profiles/{id}/recommended/{appid}/?l=english");
	match html::fetch(&path).await {
		Page::Public(doc) => {
			if let Some(owner) =
				first(doc.root_element(), ".profile_small_header_name a[href]").and_then(|a| a.attr("href"))
				&& !matches_author(owner, id, profile)
			{
				return None;
			}
			return parse_single(&doc, id, appid);
		}
		Page::Missing => return None,
		Page::Unavailable => {}
	}
	#[derive(Deserialize)]
	struct Feed {
		reviews: Vec<Review>,
	}
	let page: Feed = hub::review_page(&appid.to_string(), key, 100).await?;
	page.reviews.into_iter().find(|r| r.author.steamid == id)
}

fn parse_single(doc: &Html, id: &str, appid: u32) -> Option<Review> {
	let root = first(doc.root_element(), ".review_page_content")?;
	let expected = format!("https://steamcommunity.com/app/{appid}");
	if !root.select(&selector("a[href]")).any(|link| {
		link.attr("href")
			.is_some_and(|href| href.trim_end_matches('/') == expected)
	}) {
		return None;
	}
	let voted_up = vote(first(root, "#ReviewTitle .ratingSummary")?)?;
	let review = html_text(first(root, ".review_area #ReviewText")?);
	let votes_up = first(root, ".ratingBar")
		.and_then(|elem| {
			let rating = html_text(elem);
			if !rating.contains("found this review helpful") {
				return None;
			}
			rating.split_whitespace().next()?.replace(',', "").parse().ok()
		})
		.unwrap_or(0);
	Some(Review {
		author: Author { steamid: id.to_owned(), playtime_at_review: None },
		review,
		voted_up,
		votes_up,
	})
}
