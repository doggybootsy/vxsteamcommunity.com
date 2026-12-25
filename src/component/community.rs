use super::{
	ACTION_ROW, CONTAINER, MEDIA_GALLERY, SEPARATOR, illustrated_text, open_in_steam, text_display, title_link,
};
use crate::{
	color::Tint,
	community::{Details, Preview, Submission},
	emojis,
	text::{compact_number, escape_markdown, group_digits, truncate},
};
use serde_json::{Value, json};

fn submission_row(item: &Submission, length: usize, extra: Option<Tint>) -> Value {
	let title = title_link(&item.title, &item.url);
	let mut text = format!("**{title}**");
	let mut stats = Vec::new();

	if let Some(game) = &item.game {
		stats.push(escape_markdown(game));
	}

	if let Some(count) = item.subscribers {
		stats.push(format!("{}{} subscribers", emojis::SUBSCRIBERS.optional(extra), compact_number(count)));
	} else if let Some(count) = item.views {
		stats.push(format!("{}{} views", emojis::VIEWS.optional(extra), compact_number(count)));
	}

	if let Some(count) = item.favorites {
		stats.push(format!("{}{} favorites", emojis::FAVORITES.optional(extra), compact_number(count)));
	}

	if !stats.is_empty() {
		text += &format!("\n-# {}", stats.join(" • "));
	}

	if let Some(time) = item.updated.filter(|_| length >= 750) {
		text += &format!("\n-# Updated <t:{time}:R>");
	}

	// Keep every title clickable if long artwork URLs exceed the embed budget.
	let image = item.image.as_deref().filter(|_| length >= 500);
	illustrated_text(text, image)
}

fn banner(parts: &mut Vec<Value>, image: Option<&str>) {
	if let Some(url) = image {
		parts.push(json!({ "type": MEDIA_GALLERY, "items": [{ "media": { "url": url } }] }));
	}
}

fn details(preview: &Preview, tint: Tint, length: usize, extra: Option<Tint>) -> Vec<Value> {
	let section = emojis::section_prefix(preview.section, tint);
	let title = escape_markdown(&preview.title);
	let image = preview.image.as_deref();
	let mut parts = Vec::new();

	match &preview.details {
		Details::Submissions(items) => {
			let count = escape_markdown(&preview.description);
			let heading = format!("## {section}{title}\n-# {count}");
			parts.push(illustrated_text(heading, image));

			if length == 0 {
				return parts;
			}

			for item in items {
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(submission_row(item, length, extra));
			}
		}
		Details::Reviews { game, rating, total, percent, recent, recent_positive } => {
			let game = escape_markdown(game);
			let heading = format!("-# {section}Steam reviews\n## {game}");
			parts.push(text_display(heading));
			banner(&mut parts, image);

			let verdict = escape_markdown(rating);

			let votes = group_digits(*total);
			let icon = emojis::POSITIVE.optional(extra);
			let overall = format!("### {verdict}\n{icon}**{percent:.0}%** positive across **{votes}** reviews");
			parts.push(text_display(overall));

			if *recent > 0 && (*recent as u64) < *total {
				let rate = (100.0 * *recent_positive as f64 / *recent as f64).round();
				let clock = emojis::ACTIVITY.optional(extra);
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(text_display(format!("{clock}Latest {recent} reviews • **{rate:.0}%** positive")));
			}
		}
		Details::Review { verdict, stats, text } => {
			let mut heading = format!("## {title}\n{section}**{verdict}**");
			if !stats.is_empty() {
				heading += &format!("\n-# {}", stats.join(" • "));
			}
			parts.push(illustrated_text(heading, image));

			if length > 0 && !text.is_empty() {
				let quote = escape_markdown(&truncate(text, length)).replace('\n', "\n> ");
				parts.push(text_display(format!("> {quote}")));
			}
		}
		Details::Standard => {
			let steam = emojis::OPEN.optional(extra);
			let heading = format!("-# {steam}Steam • {section}{}\n## {title}", preview.section);
			parts.push(illustrated_text(heading, image));

			if length > 0 && !preview.description.is_empty() {
				let prefix = preview
					.description_icon
					.map(|icon| icon.optional(extra))
					.unwrap_or_default();
				let description = truncate(&preview.description, length);
				parts.push(text_display(prefix + &escape_markdown(&description)));
			}
		}
	}

	parts
}

pub fn community_container(
	preview: &Preview,
	page_url: &str,
	url: &str,
	tint: Tint,
	length: usize,
	extra: Option<Tint>,
) -> Value {
	let mut components = details(preview, tint, length, extra);
	components.push(json!({
		"type": ACTION_ROW,
		"components": [open_in_steam(page_url, tint, url, extra.is_none())]
	}));

	json!({ "type": CONTAINER, "accent_color": tint.rgb, "components": components })
}
