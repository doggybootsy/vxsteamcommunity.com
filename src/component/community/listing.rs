use super::{SEPARATOR, illustrated_text, text_display};
use crate::{color::Tint, community::listing::Stats, emojis, text::escape_markdown};
use serde_json::{Value, json};

pub(super) fn details(
	section: &str,
	title: &str,
	image: Option<&str>,
	stats: &Stats,
	extra: Option<Tint>,
) -> Vec<Value> {
	let game = escape_markdown(&stats.game);
	let mut heading = format!("-# {}{game}\n## {section}{title}", emojis::PRICE.optional(extra));
	if !stats.attributes.is_empty() {
		heading += &format!("\n-# {}", escape_markdown(&stats.attributes.join(" • ")));
	}
	let mut parts = vec![illustrated_text(heading, image)];
	if !stats.prices.is_empty() {
		parts.push(json!({ "type": SEPARATOR }));
		parts.push(text_display(escape_markdown(&stats.prices.join(" • "))));
	}
	parts
}
