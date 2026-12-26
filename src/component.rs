//! Discord component primitives and the shared payload limits.
mod community;
mod profile;
mod workshop;

pub use community::community_payload;
pub use profile::profile_payload;
pub use workshop::workshop_payload;

use crate::{
	color::Tint,
	emojis::{self, Icon},
	text::{compact_number, escape_markdown, title_link, utf16_len},
	thumbnail::MAX_MEDIA_URL_LENGTH,
};
use serde::Serialize;
use serde_json::{Value, json};

// https://docs.discord.com/developers/link-previews/component-embeds#adding-the-payload
const MAX_PAYLOAD_BYTES: usize = 3000;
const MAX_COMPONENTS: usize = 40;
const MAX_EXCERPT: usize = 500;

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

// Each section accessory counts as a component. Gallery items do not.
fn component_count(component: &Value) -> usize {
	let mut count = 1;
	if let Some(children) = component["components"].as_array() {
		count += children.iter().map(component_count).sum::<usize>();
	}
	if let Some(accessory) = component.get("accessory") {
		count += component_count(accessory);
	}
	count
}

fn media_fits(component: &Value) -> bool {
	if let Some(url) = component["media"]["url"].as_str() {
		return url.chars().count() <= MAX_MEDIA_URL_LENGTH;
	}
	["components", "items"].iter().all(|key| {
		component[*key]
			.as_array()
			.is_none_or(|children| children.iter().all(media_fits))
	}) && component.get("accessory").is_none_or(media_fits)
}

// Serialize the parts directly. Building a nested json! value here would
// clone every component and string for each layout attempt.
#[derive(Serialize)]
struct Embed {
	component: Container,
}

#[derive(Serialize)]
struct Container {
	accent_color: u32,
	components: Vec<Value>,
	#[serde(rename = "type")]
	kind: u8,
}

/// Try each layout with and without optional icons before shortening text or dropping artwork.
fn component_payload<Layout: Copy>(
	tint: Tint,
	layouts: impl IntoIterator<Item = Layout>,
	render: impl Fn(Layout, Option<Tint>) -> Vec<Value>,
) -> Option<String> {
	for layout in layouts {
		for extra in [Some(tint), None] {
			let components = render(layout, extra);
			let count = 1 + components.iter().map(component_count).sum::<usize>();
			if count > MAX_COMPONENTS || !components.iter().all(media_fits) {
				continue;
			}

			// Prevent user text containing "</script>" from closing the tag.
			let component = Container { kind: CONTAINER, accent_color: tint.rgb, components };
			let mut payload = serde_json::to_string(&Embed { component }).ok()?;
			if payload.len() > MAX_PAYLOAD_BYTES {
				continue;
			}
			if payload.contains('<') {
				payload = payload.replace('<', "\\u003c");
			}
			if payload.len() <= MAX_PAYLOAD_BYTES {
				return Some(payload);
			}
		}
	}

	// Let Open Graph supply the preview when even the smallest layout exceeds the limit.
	None
}

fn text_display(content: String) -> Value {
	let mut display = json!({ "type": TEXT_DISPLAY });
	display["content"] = Value::String(content);
	display
}

// Both arguments are already formatted Discord Markdown.
fn heading(title: &str, subtitle: &str) -> String {
	let mut text = format!("## {title}");
	for line in subtitle.lines().filter(|line| !line.is_empty()) {
		text += &format!("\n-# {line}");
	}
	text
}

fn quote(text: &str) -> String {
	let text = text.replace("\r\n", "\n").replace('\r', "\n");
	format!("> {}", escape_markdown(&text).replace('\n', "\n> "))
}

fn compact_count(count: u64, noun: &str) -> String {
	format!("{} {noun}{}", compact_number(count), if count == 1 { "" } else { "s" })
}

fn separator() -> Value {
	json!({ "type": SEPARATOR, "divider": true, "spacing": LARGE_SPACING })
}

// Discord link buttons need a supported URL scheme. The same-origin launch page
// hands the destination to Steam and offers an HTTPS fallback.
fn link_button(origin: &str, tint: Tint, label: &str, icon: Icon, destination: &str) -> Value {
	let path = destination
		.strip_prefix("https://steamcommunity.com/")
		.expect("Steam Community destination");
	let url = format!("{origin}/open/{path}");

	json!({ "type": BUTTON, "style": LINK_BUTTON, "label": label, "emoji": icon.button(tint), "url": url })
}

fn open_in_steam(origin: &str, tint: Tint, destination: &str, compact: bool) -> Value {
	let shortened;
	let url = if (compact || utf16_len(destination) > MAX_BUTTON_URL_LENGTH) && destination.contains('?') {
		shortened = crate::routes::compact_destination(destination);
		&shortened
	} else {
		destination
	};

	link_button(origin, tint, "Open in Steam", emojis::OPEN, url)
}

// Link buttons are limited to 512 characters. Preserve a longer destination
// as a Markdown link, e.g. a percent-encoded Community Market listing.
fn action_row(buttons: Vec<Value>) -> Value {
	if buttons
		.iter()
		.all(|button| utf16_len(button["url"].as_str().unwrap()) <= MAX_BUTTON_URL_LENGTH)
	{
		let mut row = json!({ "type": ACTION_ROW });
		row["components"] = Value::Array(buttons);
		return row;
	}
	let links = buttons.iter().map(|button| {
		let label = button["label"].as_str().unwrap();
		let url = button["url"].as_str().unwrap().replace('(', "%28").replace(')', "%29");
		title_link(label, &url)
	});
	text_display(links.collect::<Vec<_>>().join(" • "))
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

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn separates_metadata_from_titles() {
		assert_eq!(heading("[Portal](url)", ""), "## [Portal](url)");
		assert_eq!(heading("Ven", "Profile\n\n2 games"), "## Ven\n-# Profile\n-# 2 games");
	}

	#[test]
	fn escapes_and_quotes_every_line_of_plain_text() {
		assert_eq!(quote("first\r\n**second**\n\nthird"), "> first\n> \\*\\*second\\*\\*\n> \n> third");
	}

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
}
