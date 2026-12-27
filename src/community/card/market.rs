use super::{push_row, row, title_link};
use crate::component::Component;
use crate::{color::Tint, community::market::Listing, emojis, profile::count_label, text::escape_markdown};

pub(super) fn rows(parts: &mut Vec<Component>, items: &[Listing], length: usize, extra: Option<Tint>) {
	if length == 0 {
		return;
	}
	// Preserve links first. Percent-encoded Market names can cost more than the images.
	let count = if length >= 500 { 3 } else { 1 };
	for (index, item) in items.iter().take(count).enumerate() {
		let link = title_link(&item.name, &item.url);
		let mut stats = Vec::new();
		if let Some(price) = &item.price {
			let label = if item.sold { "Sold for" } else { "From" };
			stats.push(format!("{}{label} {}", emojis::PRICE.optional(extra), escape_markdown(price)));
		}
		if let Some(count) = item.orders {
			stats.push(count_label(count, "listing"));
		}

		let image = item
			.image
			.as_deref()
			.filter(|_| length >= 1000 || (index == 0 && length >= 750));
		push_row(parts, row(&link, &stats.join(" • ")), image);
	}
}
