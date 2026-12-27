use super::{heading, illustrated_text, push_row, row};
use crate::component::Component;
use crate::{community::listing::Stats, text::escape_markdown};

// Put the exterior beside the item type so it doesn't wrap halfway through
// a title. Keep other parenthesized text and the original Open Graph title.
fn split_exterior(title: &str) -> (&str, Option<&str>) {
	if let Some((name, condition)) = title.strip_suffix(')').and_then(|s| s.rsplit_once(" ("))
		&& !name.is_empty()
		&& matches!(condition, "Factory New" | "Minimal Wear" | "Field-Tested" | "Well-Worn" | "Battle-Scarred")
	{
		return (name, Some(condition));
	}
	(title, None)
}

pub(super) fn details(section: &str, title: &str, image: Option<&str>, stats: &Stats) -> Vec<Component> {
	let (name, exterior) = split_exterior(title);
	let mut subtitle = format!("{section}{}", escape_markdown(&stats.game));
	let mut attributes = Vec::new();
	for label in exterior.into_iter().chain(stats.attributes.iter().map(String::as_str)) {
		let label = if name.starts_with('★') {
			label.trim_start_matches("★ ")
		} else {
			label
		};
		attributes.push(escape_markdown(label));
	}
	if !attributes.is_empty() {
		subtitle += &format!("\n{}", attributes.join(" • "));
	}
	if !stats.properties.is_empty() {
		subtitle += &format!("\n{}", escape_markdown(&stats.properties.join(" • ")));
	}
	let mut parts = vec![illustrated_text(heading(name, &subtitle), image)];
	// Give prices the full width below the item thumbnail.
	let prices = escape_markdown(&stats.prices.join(" • "));
	if let Some(selection) = &stats.selection {
		push_row(&mut parts, row(&escape_markdown(selection), &prices), None);
	} else if !prices.is_empty() {
		push_row(&mut parts, prices, None);
	}
	parts
}
