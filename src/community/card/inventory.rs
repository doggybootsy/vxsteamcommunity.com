use super::{push_row, row, title_link};
use crate::component::Component;
use crate::{community::inventory::Item, text::escape_markdown};

pub(super) fn rows(parts: &mut Vec<Component>, items: &[Item], length: usize) {
	if length == 0 {
		return;
	}

	for (index, item) in items.iter().enumerate() {
		let link = title_link(&item.name, &item.url);
		let kind = if length >= 500 && item.kind != item.name {
			escape_markdown(&item.kind)
		} else {
			String::new()
		};
		let image = item
			.image
			.as_deref()
			.filter(|_| length >= 1000 || (index == 0 && length >= 750));
		push_row(parts, row(&link, &kind), image);
	}
}
