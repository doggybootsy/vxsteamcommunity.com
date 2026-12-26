use super::{
	BUTTON, LINK_BUTTON, MAX_COMPONENTS, MAX_EXCERPT, MEDIA_GALLERY, SECTION, THUMBNAIL, action_row,
	compact_count, component_payload, heading, link_button, open_in_steam, separator, text_display,
};
use crate::{
	color::Tint,
	emojis,
	steam::WorkshopItem,
	text::{escape_markdown, format_workshop_text, title_link, truncate, utf16_len},
	video::Video,
	workshop::{File, MAX_GALLERY_ITEMS},
};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static HORIZONTAL_RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[hr\]").unwrap());
const FULL_LENGTH: usize = 1000;

pub fn workshop_payload(file: &File, origin: &str, steam: &str, image: Option<&str>) -> Option<String> {
	let card = Card::new(file, origin, steam, image);
	let source = &file.item.file_description;
	let has_sections = HORIZONTAL_RULE.is_match(source);

	// First try a separate Discord text block for each section. If the
	// separators cost too much, preserve the breaks as blank lines.
	if has_sections {
		let sections = format_sections(source);
		let full =
			component_payload(file.tint, [FULL_LENGTH], |length, extra| card.components(&sections, length, extra));
		if full.is_some() {
			return full;
		}
	}

	// Parse BBCode once. Shorter layouts only need to truncate the result.
	let text = if has_sections {
		format_workshop_text(&HORIZONTAL_RULE.replace_all(source, "\n\n"))
	} else {
		format_workshop_text(source)
	};
	let lengths = [FULL_LENGTH, 750, 500, 250, 120, 0];
	component_payload(file.tint, lengths, |length, extra| {
		let limit = if has_sections { length } else { length.min(MAX_EXCERPT) };
		let excerpt = truncate(&text, limit);
		card.components(&[excerpt], length, extra)
	})
}

fn format_sections(source: &str) -> Vec<String> {
	let mut sections = Vec::new();
	let mut remaining = FULL_LENGTH;
	for raw in HORIZONTAL_RULE.split(source) {
		let text = format_workshop_text(raw);
		if text.is_empty() {
			continue;
		}
		sections.push(truncate(&text, remaining));
		remaining = remaining.saturating_sub(utf16_len(&text));
		if remaining == 0 || sections.len() * 2 >= MAX_COMPONENTS {
			break;
		}
	}
	sections
}

struct Card<'a> {
	file: &'a File<'a>,
	origin: &'a str,
	steam: &'a str,
	image: Option<&'a str>,
	title: String,
	byline: String,
}

impl<'a> Card<'a> {
	fn new(file: &'a File, origin: &'a str, steam: &'a str, image: Option<&'a str>) -> Self {
		let File { item, creator, id, .. } = file;
		let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}");
		let title = title_link(&item.title, &url);
		let author = title_link(&creator.personaname, &creator.profileurl);
		let kind = item.kind().unwrap_or("Workshop item");
		let mut byline = format!("{kind} by {author}");
		if let Some(app_name) = item.app_name.as_deref().filter(|name| !name.is_empty()) {
			byline += &format!(" for **{}**", escape_markdown(app_name));
		}
		Self { file, origin, steam, image, title, byline }
	}

	fn components(&self, sections: &[String], length: usize, extra: Option<Tint>) -> Vec<Value> {
		let mut parts = Vec::new();
		self.header(&mut parts, length, extra);
		for section in sections.iter().filter(|text| !text.is_empty()) {
			parts.extend([separator(), text_display(section.clone())]);
		}
		self.media(&mut parts, length);
		if let Some(footer) = footer(&self.file.item, extra) {
			parts.extend([separator(), footer]);
		}
		parts.push(self.buttons(extra.is_none()));
		parts
	}

	fn header(&self, parts: &mut Vec<Value>, length: usize, extra: Option<Tint>) {
		let item = &self.file.item;
		let icon = extra
			.map(|t| emojis::section_prefix(item.kind().unwrap_or("Workshop"), t))
			.unwrap_or_default();
		let header = [
			text_display(heading(&self.title, &(icon + &self.byline))),
			text_display(workshop_stats(item, extra)),
		];
		let game_icon;
		let accessory = if self.file.is_visual() {
			game_icon = item
				.game_id()
				.filter(|_| extra.is_some())
				.map(|id| crate::covers::icon::url(self.origin, id));
			game_icon.as_deref()
		} else {
			self.image.filter(|_| length > 0)
		};
		if let Some(icon) = accessory {
			parts.push(json!({
				"type": SECTION,
				"components": header,
				"accessory": { "type": THUMBNAIL, "media": { "url": icon } }
			}));
		} else {
			parts.extend(header);
		}
	}

	fn media(&self, components: &mut Vec<Value>, length: usize) {
		let gallery = &self.file.gallery;
		// Artwork and screenshots keep the main image below the description
		// even when the payload budget requires shortening the text.
		if self.file.is_visual() {
			let media = match &self.file.video {
				Some(Video::Direct { url, .. }) => Some(url.as_str()),
				_ => self.image,
			};
			if let Some(url) = media {
				components.push(json!({ "type": MEDIA_GALLERY, "items": [{ "media": { "url": url } }] }));
			}
		} else if !gallery.is_empty() && length >= 500 {
			let items: Vec<_> = gallery
				.iter()
				.take(if length >= 1000 { MAX_GALLERY_ITEMS } else { 1 })
				.map(|image| json!({ "media": { "url": image.url } }))
				.collect();
			components.push(json!({ "type": MEDIA_GALLERY, "items": items }));
		}
	}

	fn buttons(&self, compact: bool) -> Value {
		let File { item, video, id: item_id, tint, .. } = self.file;
		let (origin, steam, tint) = (self.origin, self.steam, *tint);
		let mut buttons = vec![open_in_steam(origin, tint, steam, compact)];
		if item.kind().is_none() {
			buttons.push(link_button(
				origin,
				tint,
				"Changelog",
				emojis::CHANGELOG,
				&format!("https://steamcommunity.com/sharedfiles/filedetails/changelog/{item_id}"),
			));
		}

		if let Some(Video::YouTube { id }) = video {
			buttons.push(
				json!({ "type": BUTTON, "style": LINK_BUTTON, "label": "YouTube", "url": Video::watch(id) }),
			);
		}
		let more = creator_items_url(item);
		buttons.push(link_button(origin, tint, "More by creator", emojis::USER, &more));

		action_row(buttons)
	}
}

fn workshop_stats(item: &WorkshopItem, extra: Option<Tint>) -> String {
	let engagement = if item.kind().is_some() {
		emojis::VIEWS.optional(extra) + &compact_count(item.views, "view")
	} else {
		emojis::SUBSCRIBERS.optional(extra) + &compact_count(item.subscriptions, "subscriber")
	};
	let favorites = emojis::FAVORITES.optional(extra) + &compact_count(item.favorited, "favorite");
	let mut stats = format!("-# {engagement} • {favorites}");

	if let Some(votes) = &item.vote_data {
		let total = votes.votes_up + votes.votes_down;
		if total > 0 {
			let positive = (votes.votes_up as f64 / total as f64 * 100.0).round();
			stats += &format!(" • {}{positive}% positive", emojis::POSITIVE.optional(extra));
		}
	}

	stats
}

fn footer(item: &WorkshopItem, extra: Option<Tint>) -> Option<Value> {
	let mut footer = Vec::new();
	let tags: Vec<_> = item
		.tags
		.iter()
		.map(|tag| tag.name().trim())
		.filter(|name| !name.is_empty())
		.map(escape_markdown)
		.collect();
	if !tags.is_empty() {
		let icon = if tags.len() == 1 { emojis::TAG } else { emojis::TAGS };
		footer.push(format!("-# {}{}", icon.optional(extra), tags.join(" • ")));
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
	(!footer.is_empty()).then(|| text_display(footer.join("\n")))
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
