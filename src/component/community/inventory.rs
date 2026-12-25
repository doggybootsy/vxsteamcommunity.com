use super::{SEPARATOR, illustrated_text, title_link};
use crate::{community::inventory::Item, text::escape_markdown};
use serde_json::{Value, json};

pub(super) fn rows(parts: &mut Vec<Value>, items: &[Item], length: usize) {
	if length == 0 {
		return;
	}

	for (index, item) in items.iter().enumerate() {
		let mut text = format!("**{}**", title_link(&item.name, &item.url));
		if length >= 500 && !item.kind.is_empty() {
			text += &format!("\n-# {}", escape_markdown(&item.kind));
		}

		parts.push(json!({ "type": SEPARATOR }));
		let image = item
			.image
			.as_deref()
			.filter(|_| length >= 1000 || (index == 0 && length >= 750));
		parts.push(illustrated_text(text, image));
	}
}
