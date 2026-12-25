use crate::{
	community::Preview,
	http,
	steam::{Player, WorkshopItem},
	text::{compact_number, escape_markdown, format_workshop_text, masked_link, truncate, utf16_len},
	thumbnail::Thumbnail,
};
use futures_util::future::join_all;
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

const MAX_GALLERY_ITEMS: usize = 4;
const GALLERY_SIZE: (u32, u32) = (1280, 720);
const GIF_CACHE_SECONDS: u32 = 30 * 60;

// https://docs.discord.com/developers/components/reference#component-object-component-types
const ACTION_ROW: u8 = 1;
const BUTTON: u8 = 2;
const SECTION: u8 = 9;
const TEXT_DISPLAY: u8 = 10;
const THUMBNAIL: u8 = 11;
const MEDIA_GALLERY: u8 = 12;
const SEPARATOR: u8 = 14;
const CONTAINER: u8 = 17;

const LINK_BUTTON: u8 = 5;
const LARGE_SPACING: u8 = 2;

pub struct GalleryImage {
	pub url: String,
	pub width: u32,
	pub height: u32,
	pub content_type: &'static str,
}

fn parse_gif_size(header: &[u8]) -> Option<(u32, u32)> {
	let size = header.strip_prefix(b"GIF8")?.get(2..6)?;
	let read = |low: u8, high: u8| u32::from(u16::from_le_bytes([low, high]));

	Some((read(size[0], size[1]), read(size[2], size[3])))
}

/// Reads the size out of the gif's header, so the whole file doesn't need to be downloaded
async fn get_gif_size(url: &str) -> Option<(u32, u32)> {
	let response = http::get(url, json!({ "Range": "bytes=0-9" }), GIF_CACHE_SECONDS).await.ok()?;

	parse_gif_size(&http::bytes(response).await.ok()?)
}

pub async fn get_gallery(item: &WorkshopItem) -> Vec<GalleryImage> {
	let mut previews: Vec<_> = item
		.previews
		.iter()
		.filter(|preview| preview.preview_type == 0)
		.filter_map(|preview| Some((preview, preview.url.as_deref().filter(|url| !url.is_empty())?)))
		.collect();
	previews.sort_by_key(|(preview, _)| preview.sortorder);
	previews.truncate(MAX_GALLERY_ITEMS);

	join_all(previews.into_iter().map(async |(preview, url)| {
		let base = url.split(['?', '#']).next().unwrap_or(url);
		let (width, height) = GALLERY_SIZE;
		let url =
			format!("{base}?imw={width}&imh={height}&ima=fit&impolicy=Letterbox&imcolor=%23000000&letterbox=true");

		// Steam doesn't letterbox gifs, so they keep their own aspect ratio
		let is_gif = preview.filename.as_ref().is_some_and(|name| name.to_lowercase().ends_with(".gif"));
		let (width, height) = if is_gif { get_gif_size(&url).await.unwrap_or(GALLERY_SIZE) } else { GALLERY_SIZE };

		GalleryImage { url, width, height, content_type: if is_gif { "image/gif" } else { "image/jpeg" } }
	}))
	.await
}

fn text_display(content: String) -> Value {
	json!({ "type": TEXT_DISPLAY, "content": content })
}

fn title_link(title: &str, url: &str) -> String {
	// Discord displays bracket escapes literally inside a link label.
	// Keep escaping unmatched brackets and potential link destinations.
	static LABEL: LazyLock<Regex> =
		LazyLock::new(|| Regex::new(r"^(?:[^\[\]]|\[[^\[\]]*\])*$").expect("regex should be valid"));
	let mut label = escape_markdown(title);
	if title.contains('[') && !title.contains("](") && LABEL.is_match(title) {
		label = label.replace(r"\[", "[").replace(r"\]", "]");
	}
	masked_link(&label, url)
}

fn separator() -> Value {
	json!({ "type": SEPARATOR, "divider": true, "spacing": LARGE_SPACING })
}

fn link_button(label: &str, emoji: &str, url: &str) -> Value {
	json!({ "type": BUTTON, "style": LINK_BUTTON, "label": label, "emoji": { "name": emoji }, "url": url })
}

/// Every section of the description, each with a separator before it
fn description_components(description: &str, max_length: usize) -> Vec<Value> {
	static HORIZONTAL_RULE: LazyLock<Regex> =
		LazyLock::new(|| Regex::new(r"(?i)\[hr\]").expect("regex should be valid"));

	let mut components = Vec::new();
	let mut remaining = max_length;

	for section in HORIZONTAL_RULE.split(description) {
		if remaining == 0 {
			break;
		}

		let text = format_workshop_text(section);
		if text.is_empty() {
			continue;
		}

		components.push(separator());
		components.push(text_display(truncate(&text, remaining)));
		remaining = remaining.saturating_sub(utf16_len(&text));
	}

	components
}

/// Builds the container for a component embed. Discord fills in ids and the rest of the media by itself,
/// and has a tight size limit, so those and any defaults are left out
pub fn create_container(
	item: &WorkshopItem,
	creator: &Player,
	thumbnail: Option<&Thumbnail>,
	gallery: &[GalleryImage],
	color: u32,
	item_id: &str,
	max_description_length: usize,
) -> Value {
	let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item_id}");

	let mut byline = format!("by {}", masked_link(&escape_markdown(&creator.personaname), &creator.profileurl));
	if let Some(app_name) = item.app_name.as_deref().filter(|name| !name.is_empty()) {
		byline += &format!(" for **{}**", escape_markdown(app_name));
	}

	let mut stats = match item.kind() {
		Some(kind) => format!("-# {kind} • {} views", compact_number(item.views)),
		None => format!("-# {} subscribers", compact_number(item.subscriptions)),
	};
	stats += &format!(" • {} favorites", compact_number(item.favorited));
	if let Some(votes) = &item.vote_data {
		let total = votes.votes_up + votes.votes_down;
		if total > 0 {
			stats += &format!(" • {}% positive", (votes.votes_up as f64 / total as f64 * 100.0).round());
		}
	}

	let header =
		vec![text_display(format!("## {}\n{byline}", title_link(&item.title, &url))), text_display(stats)];

	// Sections require an accessory, so without a thumbnail the text goes straight into the container
	let mut components = match thumbnail {
		Some(thumbnail) => vec![json!({
			"type": SECTION,
			"components": header,
			"accessory": { "type": THUMBNAIL, "media": { "url": thumbnail.url }, "description": item.title }
		})],
		None => header,
	};

	components.extend(description_components(&item.file_description, max_description_length));

	if !gallery.is_empty() {
		let items: Vec<_> = gallery
			.iter()
			.map(|image| json!({ "media": { "url": image.url }, "description": item.title }))
			.collect();
		components.push(json!({ "type": MEDIA_GALLERY, "items": items }));
	}

	let mut footer = format!("-# Updated <t:{}:R> • Posted <t:{}:D>", item.time_updated, item.time_created);
	if !item.tags.is_empty() {
		let tags: Vec<_> = item.tags.iter().map(|tag| escape_markdown(tag.name())).collect();
		footer = format!("-# 🏷️ {}\n{footer}", tags.join(" • "));
	}

	let app_filter = item
		.consumer_appid
		.or(item.consumer_app_id)
		.filter(|&id| id != 0)
		.map_or(String::new(), |id| format!("?appid={id}"));

	let mut buttons = vec![link_button("View on Steam", "🔗", &url)];
	if item.kind().is_none() {
		buttons.push(link_button(
			"Changelog",
			"📝",
			&format!("https://steamcommunity.com/sharedfiles/filedetails/changelog/{item_id}"),
		));
	}
	let section = match item.file_type {
		3 => "images",
		4 | 14 => "videos",
		5 => "screenshots",
		9 | 10 => "myworkshopfiles/?section=guides",
		_ => "myworkshopfiles",
	};
	let more = if section.contains('?') {
		format!("https://steamcommunity.com/profiles/{}/{section}", item.creator)
	} else {
		format!("https://steamcommunity.com/profiles/{}/{section}/{app_filter}", item.creator)
	};
	buttons.push(link_button("More by creator", "🧰", &more));
	components.extend([separator(), text_display(footer), json!({ "type": ACTION_ROW, "components": buttons })]);

	json!({ "type": CONTAINER, "accent_color": color, "components": components })
}

pub fn community_container(preview: &Preview, url: &str, color: u32, length: usize) -> Value {
	let heading = format!("-# Steam • {}\n## {}", preview.section, escape_markdown(&preview.title));
	let mut components = vec![match &preview.image {
		Some(image) => json!({
			"type": SECTION,
			"components": [text_display(heading)],
			"accessory": { "type": THUMBNAIL, "media": { "url": image }, "description": preview.title }
		}),
		None => text_display(heading),
	}];
	if length > 0 && !preview.description.is_empty() {
		components.push(text_display(escape_markdown(&truncate(&preview.description, length))));
	}
	components.push(json!({
		"type": ACTION_ROW,
		"components": [link_button("View on Steam", "🔗", url)]
	}));
	json!({ "type": CONTAINER, "accent_color": color, "components": components })
}

pub fn profile_container(player: &Player, url: &str, color: u32) -> Value {
	let mut text = format!("## {}", title_link(&player.personaname, url));
	if let Some(game) = player.gameextrainfo.as_deref().filter(|game| !game.is_empty()) {
		text += &format!("\nPlaying **{}**", escape_markdown(game));
	}
	if let Some(created) = player.timecreated.filter(|&time| time > 0) {
		text += &format!("\n-# Member since <t:{created}:D>");
	}

	let header = match player.avatarfull.as_deref().filter(|url| !url.is_empty()) {
		Some(avatar) => json!({
			"type": SECTION,
			"components": [text_display(text)],
			"accessory": { "type": THUMBNAIL, "media": { "url": avatar }, "description": player.personaname }
		}),
		None => text_display(text),
	};

	json!({
		"type": CONTAINER,
		"accent_color": color,
		"components": [
			header,
			{ "type": ACTION_ROW, "components": [link_button("View profile on Steam", "🔗", url)] }
		]
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn preserves_bracketed_title_tags() {
		assert_eq!(title_link("[Mod] Cool *Pack* [v2]", "u"), r"[[Mod] Cool \*Pack\* [v2]](u)");
		assert_eq!(title_link("[Mod](other)", "u"), r"[\[Mod\](other)](u)");
	}

	#[test]
	fn reads_gif_sizes() {
		assert_eq!(parse_gif_size(b"GIF89a\x40\x01\xF0\x00"), Some((320, 240)));
		assert_eq!(parse_gif_size(b"GIF89a\x40"), None);
		assert_eq!(parse_gif_size(b"\x89PNG\r\n\x1a\n\0\0"), None);
	}
}
