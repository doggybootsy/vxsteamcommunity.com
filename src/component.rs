mod community;
pub use community::community_container;

use crate::{
	color::Tint,
	emojis::{self, Icon},
	http,
	page::{Context, MAX_COMPONENTS},
	profile::{Game, Profile, activity_heading, duration, lifetime},
	steam::WorkshopItem,
	text::{compact_number, escape_markdown, format_workshop_text, title_link, truncate, utf16_len},
	thumbnail::{original_workshop_image, workshop_image},
	video::Video,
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
const MAX_BUTTON_URL_LENGTH: usize = 512;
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
	let header = http::gif_header(url, GIF_CACHE_SECONDS).await.ok()?;
	parse_gif_size(&header)
}

pub fn is_artwork_or_screenshot(item: &WorkshopItem) -> bool {
	matches!(item.file_type, 3 | 5)
}

/// For artwork and screenshots the preview is the main content. Use a
/// single original image, falling back to the first trusted gallery image.
pub fn preview_url(item: &WorkshopItem) -> Option<String> {
	if !is_artwork_or_screenshot(item) {
		return workshop_image(&item.preview_url, None);
	}
	original_workshop_image(&item.preview_url).or_else(|| {
		item.previews
			.iter()
			.filter(|p| p.preview_type == 0)
			.filter_map(|p| Some((p.sortorder, original_workshop_image(p.url.as_deref()?)?)))
			.min_by_key(|(sort, _)| *sort)
			.map(|(_, url)| url)
	})
}

pub async fn get_gallery(item: &WorkshopItem) -> Vec<GalleryImage> {
	if is_artwork_or_screenshot(item) {
		return Vec::new();
	}

	let mut previews: Vec<_> = item
		.previews
		.iter()
		.filter(|preview| preview.preview_type == 0)
		.filter_map(|preview| Some((preview, workshop_image(preview.url.as_deref()?, Some(GALLERY_SIZE))?)))
		.collect();

	previews.sort_by_key(|(preview, _)| preview.sortorder);
	previews.truncate(MAX_GALLERY_ITEMS);

	let images = previews.into_iter().map(async |(preview, url)| {
		// Steam doesn't letterbox gifs, so they keep their own aspect ratio
		let is_gif = preview
			.filename
			.as_ref()
			.is_some_and(|name| name.to_lowercase().ends_with(".gif"));

		let (size, content_type) = if is_gif {
			(get_gif_size(&url).await.unwrap_or(GALLERY_SIZE), "image/gif")
		} else {
			(GALLERY_SIZE, "image/jpeg")
		};

		let (width, height) = size;
		GalleryImage { url, width, height, content_type }
	});

	join_all(images).await
}

fn text_display(content: String) -> Value {
	json!({ "type": TEXT_DISPLAY, "content": content })
}

fn separator() -> Value {
	json!({ "type": SEPARATOR, "divider": true, "spacing": LARGE_SPACING })
}

// Discord link buttons need a supported URL scheme. The same-origin launch page
// hands the destination to Steam and offers an HTTPS fallback.
fn link_button(page_url: &str, tint: Tint, label: &str, icon: Icon, destination: &str) -> Value {
	let page = worker::Url::parse(page_url).expect("parsed request URL");
	let origin = page.origin().ascii_serialization();
	let path = destination
		.strip_prefix("https://steamcommunity.com/")
		.expect("Steam Community destination");
	let url = format!("{origin}/open/{path}");

	json!({ "type": BUTTON, "style": LINK_BUTTON, "label": label, "emoji": icon.button(tint), "url": url })
}

fn open_in_steam(page_url: &str, tint: Tint, destination: &str, compact: bool) -> Value {
	let shortened;
	let url = if (compact || utf16_len(destination) > MAX_BUTTON_URL_LENGTH) && destination.contains('?') {
		shortened = crate::routes::compact_destination(destination);
		&shortened
	} else {
		destination
	};

	link_button(page_url, tint, "Open in Steam", emojis::OPEN, url)
}

// Link buttons are limited to 512 characters. Preserve a longer destination
// as a Markdown link, e.g. a percent-encoded Community Market listing.
fn action_row(buttons: Vec<Value>) -> Value {
	if buttons
		.iter()
		.all(|button| utf16_len(button["url"].as_str().unwrap()) <= MAX_BUTTON_URL_LENGTH)
	{
		return json!({ "type": ACTION_ROW, "components": buttons });
	}
	let links = buttons.iter().map(|button| {
		let label = button["label"].as_str().unwrap();
		let url = button["url"].as_str().unwrap().replace('(', "%28").replace(')', "%29");
		title_link(label, &url)
	});
	text_display(links.collect::<Vec<_>>().join(" • "))
}

/// Every section of the description, each with a separator before it
fn description_components(description: &str, max_length: usize, compact: bool) -> Vec<Value> {
	static HORIZONTAL_RULE: LazyLock<Regex> =
		LazyLock::new(|| Regex::new(r"(?i)\[hr\]").expect("regex should be valid"));

	let mut components = Vec::new();
	let mut remaining = max_length;

	// A long series of one-line sections can exceed the component budget
	// before it approaches the text limit. Keep the paragraphs on retry.
	if compact && max_length > 0 {
		let paragraphs = HORIZONTAL_RULE.replace_all(description, "\n\n");
		let text = format_workshop_text(&paragraphs);
		if !text.is_empty() {
			components.extend([separator(), text_display(truncate(&text, max_length))]);
		}
		return components;
	}

	for section in HORIZONTAL_RULE.split(description) {
		if remaining == 0 || components.len() >= MAX_COMPONENTS {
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

fn workshop_stats(item: &WorkshopItem, tint: Tint, extra: Option<Tint>) -> String {
	let mut stats = match item.kind() {
		Some(kind) => {
			let views = if item.views == 1 { "view" } else { "views" };
			format!(
				"-# {}{kind} • {}{} {views}",
				emojis::section_prefix(kind, tint),
				emojis::VIEWS.optional(extra),
				compact_number(item.views)
			)
		}
		None => {
			format!("-# {}{} subscribers", emojis::SUBSCRIBERS.prefix(tint), compact_number(item.subscriptions))
		}
	};

	let favorites = if item.favorited == 1 { "favorite" } else { "favorites" };
	stats += &format!(" • {}{} {favorites}", emojis::FAVORITES.prefix(tint), compact_number(item.favorited));

	if let Some(votes) = &item.vote_data {
		let total = votes.votes_up + votes.votes_down;
		if total > 0 {
			let positive = (votes.votes_up as f64 / total as f64 * 100.0).round();
			stats += &format!(" • {}{positive}% positive", emojis::POSITIVE.optional(extra));
		}
	}

	stats
}

fn creator_items_url(item: &WorkshopItem) -> String {
	let profile = format!("https://steamcommunity.com/profiles/{}", item.creator);
	let section = match item.file_type {
		3 => "images",
		4 | 14 => "videos",
		5 => "screenshots",
		9 | 10 => return format!("{profile}/myworkshopfiles/?section=guides"),
		_ => "myworkshopfiles",
	};

	let app_filter = item.game_id().map_or(String::new(), |id| format!("?appid={id}"));

	format!("{profile}/{section}/{app_filter}")
}

/// Builds the container for a component embed. Discord fills in ids and the rest of the media by itself,
/// and has a tight size limit, so those and any defaults are left out
pub fn create_container(
	context: &Context,
	tint: Tint,
	image: Option<&str>,
	max_description_length: usize,
	compact: bool,
	extra: Option<Tint>,
) -> Value {
	let Context { item, creator, gallery, item_id, page_url, .. } = *context;
	let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item_id}");

	let author = title_link(&creator.personaname, &creator.profileurl);
	let mut byline = format!("by {author}");
	if let Some(app_name) = item.app_name.as_deref().filter(|name| !name.is_empty()) {
		byline += &format!(" for **{}**", escape_markdown(app_name));
	}

	let visual = is_artwork_or_screenshot(item) || context.video.is_some();
	let title = title_link(&item.title, &url);
	let stats = workshop_stats(item, tint, extra);
	let header = [text_display(format!("## {title}\n{byline}")), text_display(stats)];
	let mut components = Vec::new();

	let accessory = if visual {
		context.game_icon.filter(|_| extra.is_some())
	} else {
		image.filter(|_| max_description_length > 0)
	};
	if let Some(icon) = accessory {
		components.push(json!({
			"type": SECTION,
			"components": header,
			"accessory": { "type": THUMBNAIL, "media": { "url": icon } }
		}));
	} else {
		components.extend(header);
	}
	components.extend(description_components(&item.file_description, max_description_length, compact));

	// Artwork and screenshots keep the main image below the description
	// even when the payload budget requires shortening the text.
	if visual {
		let media = match context.video {
			Some(Video::Direct { url, .. }) => Some(url.as_str()),
			_ => image,
		};
		if let Some(url) = media {
			components.push(json!({ "type": MEDIA_GALLERY, "items": [{ "media": { "url": url } }] }));
		}
	} else if !gallery.is_empty() && max_description_length >= 500 {
		let items: Vec<_> = gallery
			.iter()
			.take(if max_description_length >= 1000 {
				MAX_GALLERY_ITEMS
			} else {
				1
			})
			.map(|image| json!({ "media": { "url": image.url } }))
			.collect();
		components.push(json!({ "type": MEDIA_GALLERY, "items": items }));
	}

	let mut footer = Vec::new();
	if !item.tags.is_empty() {
		let tags: Vec<_> = item.tags.iter().map(|tag| escape_markdown(tag.name())).collect();
		let icon = if tags.len() == 1 { emojis::TAG } else { emojis::TAGS };
		footer.push(format!("-# {}{}", icon.prefix(tint), tags.join(" • ")));
	}
	let mut dates = Vec::new();
	if item.time_updated > item.time_created {
		dates.push(format!("{}Updated <t:{}:R>", emojis::UPDATED.optional(extra), item.time_updated));
	}
	if item.time_created > 0 {
		dates.push(format!("{}Posted <t:{}:D>", emojis::CALENDAR.optional(extra), item.time_created));
	}
	if !dates.is_empty() {
		footer.push(format!("-# {}", dates.join(" • ")));
	}
	if !footer.is_empty() {
		components.push(separator());
		components.push(text_display(footer.join("\n")));
	}

	let mut buttons = vec![open_in_steam(page_url, tint, context.steam_url, extra.is_none())];
	if item.kind().is_none() {
		buttons.push(link_button(
			page_url,
			tint,
			"Changelog",
			emojis::CHANGELOG,
			&format!("https://steamcommunity.com/sharedfiles/filedetails/changelog/{item_id}"),
		));
	}

	if let Some(Video::YouTube { id }) = context.video {
		buttons.push(json!({ "type": BUTTON, "style": LINK_BUTTON, "label": "YouTube", "url": Video::watch(id) }));
	}
	let more = creator_items_url(item);
	buttons.push(link_button(page_url, tint, "More by creator", emojis::USER, &more));

	components.push(action_row(buttons));

	json!({ "type": CONTAINER, "accent_color": tint.rgb, "components": components })
}

fn illustrated_text(content: String, image: Option<&str>) -> Value {
	match image.filter(|url| !url.is_empty()) {
		Some(url) => json!({
			"type": SECTION,
			"components": [text_display(content)],
			"accessory": { "type": THUMBNAIL, "media": { "url": url } }
		}),
		None => text_display(content),
	}
}

fn compact_activity(games: &[Game], limit: usize, thumbnail: Option<&str>, tint: Tint) -> Value {
	let mut text = emojis::ACTIVITY.prefix(tint) + &activity_heading(games);

	for game in games.iter().take(limit) {
		let url = format!("https://store.steampowered.com/app/{}/", game.appid);
		let link = title_link(&truncate(&game.name, 42), &url);
		let played = duration(u64::from(game.playtime_2weeks));
		text += &format!("\n{link} — {played}");

		if let Some(total) = game.playtime_forever.filter(|&total| total >= game.playtime_2weeks) {
			text += &format!(" · {} total", lifetime(u64::from(total)));
		}
	}

	illustrated_text(text, thumbnail)
}

pub fn profile_container(
	profile: &Profile,
	page_url: &str,
	url: &str,
	game_limit: usize,
	bio_limit: usize,
	artwork: bool,
	extra: Option<Tint>,
) -> Value {
	let tint = profile.tint;
	let player = &profile.player;
	let flag = profile.flag().map_or(String::new(), |flag| format!("{flag} "));
	let mut heading = format!("## {flag}{}", title_link(&player.personaname, url));

	if let Some(name) = profile.vanity() {
		heading += &format!("\n-# {}", escape_markdown(name));
	}

	if let Some(message) = player.restriction() {
		heading += &format!("\n{}{message}", emojis::PRIVATE.optional(extra));
	} else if let Some(game) = profile.playing() {
		let name = escape_markdown(&truncate(game, 80));
		heading += &format!("\n{}Playing **{name}**", emojis::PLAYING.optional(extra));
	}

	let stats = profile.stats(&emojis::MEDAL.prefix(tint), extra);
	if !stats.is_empty() {
		heading += &format!("\n{}", stats.join(" • "));
	}

	let library = profile.library_stats(extra);
	if !library.is_empty() {
		heading += &format!("\n-# {}", library.join(" • "));
	}

	let mut components = vec![illustrated_text(heading, player.avatarfull.as_deref())];
	if let Some(bio) = profile.bio.as_ref().filter(|_| bio_limit > 0) {
		let summary = escape_markdown(&truncate(bio, bio_limit));
		components.push(text_display(format!("> {summary}")));
	}

	if !profile.games.is_empty() && game_limit > 0 {
		components.push(json!({ "type": SEPARATOR }));

		let page = worker::Url::parse(page_url).expect("parsed request URL");
		let thumbnail = crate::covers::thumbnail(&page.origin().ascii_serialization(), &profile.games);

		components.push(compact_activity(&profile.games, game_limit, thumbnail.as_deref(), tint));
	}

	if let Some(created) = profile.joined() {
		components.push(json!({ "type": SEPARATOR }));
		let calendar = emojis::CALENDAR.optional(extra);
		components.push(text_display(format!("-# {calendar}Member since <t:{created}:R>")));
	}

	if let Some(background) = profile.background.as_ref().filter(|_| artwork) {
		components.push(json!({
			"type": MEDIA_GALLERY,
			"items": [{ "media": { "url": background }, "description": "Steam profile background" }]
		}));
	}

	let mut buttons = vec![open_in_steam(page_url, tint, url, false)];
	if player.restriction().is_none() {
		buttons.push(link_button(page_url, tint, "Games", emojis::GAMES, &format!("{url}games/")));
		buttons.push(link_button(page_url, tint, "Inventory", emojis::INVENTORY, &format!("{url}inventory/")));
		buttons.push(link_button(page_url, tint, "Workshop", emojis::WORKSHOP, &format!("{url}myworkshopfiles/")));
	}

	components.push(action_row(buttons));

	json!({ "type": CONTAINER, "accent_color": tint.rgb, "components": components })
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
	fn title_separators_are_literal_but_spoilers_stay_escaped() {
		assert_eq!(title_link("A | B | C [Edit]", "u"), "[A | B | C [Edit]](u)");
		assert_eq!(title_link("||hidden||", "u"), r"[\|\|hidden\|\|](u)");
	}

	#[test]
	fn reads_gif_sizes() {
		assert_eq!(parse_gif_size(b"GIF89a\x40\x01\xF0\x00"), Some((320, 240)));
		assert_eq!(parse_gif_size(b"GIF89a\x40"), None);
		assert_eq!(parse_gif_size(b"\x89PNG\r\n\x1a\n\0\0"), None);
	}
}
