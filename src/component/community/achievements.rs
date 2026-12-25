use super::{SEPARATOR, illustrated_text};
use crate::{
	community::achievements::Achievement,
	text::{escape_markdown, truncate},
};
use serde_json::{Value, json};

pub(super) fn rows(parts: &mut Vec<Value>, items: &[Achievement], length: usize) {
	if length == 0 {
		return;
	}
	for item in items {
		let name = escape_markdown(&truncate(&item.localized_name, 72));
		let mut text = format!("**{name}**");
		if let Some(percent) = item.percent {
			if percent > 0.0 && percent < 0.1 {
				text += " • Under 0.1% of players";
			} else {
				text += &format!(" • {percent:.1}% of players");
			}
		}
		if let Some(time) = item.unlocked_at {
			text += &format!("\n-# Unlocked <t:{time}:d>");
		}
		if length >= 750 && !item.localized_desc.is_empty() {
			text += &format!("\n-# {}", escape_markdown(&truncate(&item.localized_desc, 120)));
		}
		parts.push(json!({ "type": SEPARATOR }));
		parts.push(illustrated_text(text, item.icon.as_deref().filter(|_| length >= 500)));
	}
}
