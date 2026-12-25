use super::{SEPARATOR, illustrated_text, title_link};
use crate::{
	color::Tint,
	community::badges::Badge,
	emojis,
	text::{group_digits, truncate},
};
use serde_json::{Value, json};

pub(super) fn rows(parts: &mut Vec<Value>, items: &[Badge], length: usize, extra: Option<Tint>) {
	if length == 0 {
		return;
	}
	for item in items {
		let link = title_link(&truncate(&item.name, 72), &item.url);
		let foil = if item.foil { "Foil • " } else { "" };
		let mut row = format!("**{link}**\n-# {foil}Level {}", group_digits(u64::from(item.level)));
		if let Some(xp) = item.xp {
			row += &format!(" • {} XP", group_digits(xp));
		}
		if item.updated > 0 && length >= 750 {
			row += &format!("\n-# {}<t:{}:D>", emojis::CALENDAR.optional(extra), item.updated);
		}
		parts.push(json!({ "type": SEPARATOR }));
		parts.push(illustrated_text(row, item.image.as_deref().filter(|_| length >= 500)));
	}
}
