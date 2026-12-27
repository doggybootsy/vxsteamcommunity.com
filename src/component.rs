//! Fit a typed card into Discord's component and escaped JSON limits.
mod parts;
pub use parts::*;

use crate::{
	color::Tint,
	text::{compact_number, escape_markdown},
	thumbnail::MAX_MEDIA_URL_LENGTH,
};
use serde::Serialize;

// https://docs.discord.com/developers/link-previews/component-embeds#adding-the-payload
const MAX_PAYLOAD_BYTES: usize = 3000;
pub const MAX_COMPONENTS: usize = 40;
pub const MAX_EXCERPT: usize = 500;
const CONTAINER: u8 = 17;

#[derive(Serialize)]
struct Embed {
	component: Container,
}

#[derive(Serialize)]
struct Container {
	accent_color: u32,
	components: Vec<Component>,
	r#type: u8,
}

pub struct Payload {
	pub json: String,
	pub compact: bool,
	pub icons: bool,
	pub omitted_images: usize,
	pub omitted_blocks: usize,
}

#[derive(Clone, Copy, Default)]
struct Size {
	components: usize,
	images: usize,
	text_blocks: usize,
	oversized: bool,
}

impl Size {
	fn image(&mut self, url: &str) {
		self.images += 1;
		self.oversized |= url.len() > MAX_MEDIA_URL_LENGTH && url.chars().count() > MAX_MEDIA_URL_LENGTH;
	}

	fn count(&mut self, components: &[Component]) {
		self.components += components.len();
		for part in components {
			match part {
				Component::Text { .. } => self.text_blocks += 1,
				Component::Section { accessory, components, .. } => {
					self.components += 1; // The thumbnail counts as a component.
					self.image(&accessory.media.url);
					self.count(components);
				}
				Component::Gallery { items, .. } => {
					for item in items {
						self.image(&item.media.url);
					}
				}
				Component::Actions { components, .. } => self.components += components.len(),
				Component::Separator { .. } => {}
			}
		}
	}
}

/// Try each layout with and without optional icons before shortening text or dropping artwork.
pub fn component_payload<Layout: Copy>(
	tint: Tint,
	layouts: impl IntoIterator<Item = Layout>,
	render: impl Fn(Layout, Option<Tint>) -> Vec<Component>,
) -> Option<Payload> {
	let mut full = Size::default();
	for (index, layout) in layouts.into_iter().enumerate() {
		for extra in [Some(tint), None] {
			let components = render(layout, extra);
			let mut size = Size::default();
			size.count(&components);
			if index == 0 && extra.is_some() {
				full = size;
			}
			if size.components + 1 > MAX_COMPONENTS || size.oversized {
				continue;
			}

			let component = Container { r#type: CONTAINER, accent_color: tint.rgb, components };
			let mut json = serde_json::to_string(&Embed { component }).ok()?;
			if json.len() > MAX_PAYLOAD_BYTES {
				continue;
			}
			// Escape script-closing tags before measuring the final payload.
			if json.contains('<') {
				json = json.replace('<', "\\u003c");
			}
			if json.len() <= MAX_PAYLOAD_BYTES {
				return Some(Payload {
					json,
					compact: index > 0,
					icons: extra.is_some(),
					omitted_images: full.images.saturating_sub(size.images),
					omitted_blocks: full.text_blocks.saturating_sub(size.text_blocks),
				});
			}
		}
	}
	None
}

// Both arguments are already formatted Discord Markdown.
pub fn heading(title: &str, subtitle: &str) -> String {
	let mut text = format!("## {title}");
	for line in subtitle.lines().filter(|line| !line.is_empty()) {
		text += &format!("\n-# {line}");
	}
	text
}

pub fn quote(text: &str) -> String {
	let text = text.replace("\r\n", "\n").replace('\r', "\n");
	format!("> {}", escape_markdown(&text).replace('\n', "\n> "))
}

pub fn compact_count(count: u64, noun: &str) -> String {
	format!("{} {noun}{}", compact_number(count), if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::text::title_link;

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
