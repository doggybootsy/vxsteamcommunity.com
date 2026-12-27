use super::{push_row, row};
use crate::component::Component;
use crate::{
	community::achievements::Achievement,
	text::{escape_markdown, truncate},
};

pub(super) fn rows(parts: &mut Vec<Component>, items: &[Achievement], length: usize) {
	if length == 0 {
		return;
	}
	for item in items {
		let name = escape_markdown(&truncate(&item.localized_name, 72));
		let mut stats = Vec::new();
		if let Some(time) = item.unlocked_at {
			stats.push(format!("Unlocked <t:{time}:d>"));
		}
		if let Some(percent) = item.percent {
			if percent > 0.0 && percent < 0.1 {
				stats.push("Under 0.1% of players".to_owned());
			} else {
				stats.push(format!("{percent:.1}% of players"));
			}
		}
		let mut text = row(&name, &stats.join(" • "));
		if length >= 750 && !item.localized_desc.is_empty() {
			text += &format!("\n{}", escape_markdown(&truncate(&item.localized_desc, super::ROW_EXCERPT)));
		}
		push_row(parts, text, item.icon.as_deref().filter(|_| length >= 500));
	}
}
