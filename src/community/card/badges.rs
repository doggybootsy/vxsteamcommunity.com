use super::{push_row, row, title_link};
use crate::component::Component;
use crate::{
	color::Tint,
	community::badges::Badge,
	emojis,
	text::{group_digits, truncate},
};

pub(super) fn rows(parts: &mut Vec<Component>, items: &[Badge], length: usize, extra: Option<Tint>) {
	if length == 0 {
		return;
	}
	for item in items {
		let link = title_link(&truncate(&item.name, 72), &item.url);
		let foil = if item.foil { "Foil • " } else { "" };
		let mut stats = format!("{foil}Level {}", group_digits(u64::from(item.level)));
		if let Some(xp) = item.xp {
			stats += &format!(" • {} XP", group_digits(xp));
		}
		let mut text = row(&link, &stats);
		if item.updated > 0 && length >= 750 {
			text += &format!("\n-# {}Earned <t:{}:D>", emojis::CALENDAR.optional(extra), item.updated);
		}
		push_row(parts, text, item.image.as_deref().filter(|_| length >= 500));
	}
}
