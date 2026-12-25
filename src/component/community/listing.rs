use super::illustrated_text;
use crate::{community::listing::Stats, text::escape_markdown};
use serde_json::Value;

// Put the exterior beside the item type so it doesn't wrap halfway through
// a title. Keep other parenthesized text and the original Open Graph title.
fn split_exterior(title: &str) -> (&str, Option<&str>) {
	if let Some((name, condition)) = title.strip_suffix(')').and_then(|s| s.rsplit_once(" ("))
		&& !name.is_empty()
		&& matches!(condition, "Factory New" | "Minimal Wear" | "Field-Tested" | "Well-Worn" | "Battle-Scarred")
	{
		return (name, Some(condition));
	}
	(title, None)
}

pub(super) fn details(section: &str, title: &str, image: Option<&str>, stats: &Stats) -> Vec<Value> {
	let (name, exterior) = split_exterior(title);
	let mut text = format!("### {name}\n-# {section}{}", escape_markdown(&stats.game));
	for label in exterior.into_iter().chain(stats.attributes.iter().map(String::as_str)) {
		let label = if name.starts_with('★') {
			label.trim_start_matches("★ ")
		} else {
			label
		};
		text += &format!(" • {}", escape_markdown(label));
	}
	if !stats.properties.is_empty() {
		text += &format!("\n-# {}", escape_markdown(&stats.properties.join(" • ")));
	}
	if let Some(selection) = &stats.selection {
		text += &format!("\n**{}**", escape_markdown(selection));
	}
	if !stats.prices.is_empty() {
		let prefix = if stats.selection.is_some() { "-# " } else { "" };
		text += &format!("\n{prefix}{}", escape_markdown(&stats.prices.join(" • ")));
	}
	vec![illustrated_text(text, image)]
}
