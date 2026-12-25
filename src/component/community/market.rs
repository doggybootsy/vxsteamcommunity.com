use super::{SEPARATOR, illustrated_text, title_link};
use crate::{
	color::Tint,
	community::market::Listing,
	emojis,
	text::{escape_markdown, group_digits},
};
use serde_json::{Value, json};

pub(super) fn rows(parts: &mut Vec<Value>, items: &[Listing], length: usize, extra: Option<Tint>) {
	if length == 0 {
		return;
	}
	// Preserve links first. Percent-encoded Market names can cost more than the images.
	let count = if length >= 500 { 3 } else { 1 };
	for (index, item) in items.iter().take(count).enumerate() {
		let mut text = format!("**{}**", title_link(&item.name, &item.url));
		let mut stats = Vec::new();
		if let Some(price) = &item.price {
			let label = if item.sold { "Sold for" } else { "From" };
			stats.push(format!("{}{label} {}", emojis::PRICE.optional(extra), escape_markdown(price)));
		}
		if let Some(count) = item.orders {
			let noun = if count == 1 { "listing" } else { "listings" };
			stats.push(format!("{} {noun}", group_digits(count)));
		}
		if !stats.is_empty() {
			text += &format!("\n-# {}", stats.join(" • "));
		}

		parts.push(json!({ "type": SEPARATOR }));
		let image = item
			.image
			.as_deref()
			.filter(|_| length >= 1000 || (index == 0 && length >= 750));
		parts.push(illustrated_text(text, image));
	}
}
