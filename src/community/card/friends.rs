use super::{push_row, row};
use crate::component::Component;
use crate::{color::Tint, community::friends::Summary, emojis, text::group_digits};

pub(super) fn rows(parts: &mut Vec<Component>, data: &Summary, length: usize, extra: Option<Tint>) {
	if length == 0 {
		return;
	}
	let title = format!("{}Friendship length", emojis::ACTIVITY.optional(extra));
	let oldest = format!("{}Oldest known friendship since {}", emojis::CALENDAR.optional(extra), data.oldest_year);
	let mut text = row(&title, &oldest);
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
	push_row(parts, text, None);
}
