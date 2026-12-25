use super::{SEPARATOR, text_display};
use crate::{color::Tint, community::friends::Summary, emojis, text::group_digits};
use serde_json::{Value, json};

pub(super) fn rows(parts: &mut Vec<Value>, data: &Summary, length: usize, extra: Option<Tint>) {
	if length == 0 {
		return;
	}
	let mut text = format!("{}**Friendship length**", emojis::ACTIVITY.optional(extra));
	for (label, count) in [
		("Under a year", data.under_one),
		("1–4 years", data.one_to_five),
		("5+ years", data.five_plus),
		("Date unavailable", data.unknown),
	] {
		if count > 0 {
			text += &format!("\n{label} — **{}**", group_digits(count));
		}
	}
	text +=
		&format!("\n-# {}Oldest known friendship since {}", emojis::CALENDAR.optional(extra), data.oldest_year);
	parts.push(json!({ "type": SEPARATOR }));
	parts.push(text_display(text));
}
