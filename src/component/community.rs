mod achievements;
mod badges;
mod discussions;
mod friends;
mod inventory;
mod listing;
mod market;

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

fn details(preview: &Preview, page_url: &str, tint: Tint, length: usize, extra: Option<Tint>) -> Vec<Value> {
	let section = emojis::section_prefix(preview.section, tint);
	let title = escape_markdown(&truncate(&preview.title, if length == 0 { 64 } else { 200 }));
	let image = preview
		.image
		.as_deref()
		.filter(|url| length >= 500 || (length > 0 && url.len() <= 320));
	let mut parts = Vec::new();
	let list_heading = || {
		let count = escape_markdown(&truncate(&preview.description, length.max(96)));
		illustrated_text(format!("## {section}{title}\n-# {count}"), image)
	};

	match &preview.details {
		Details::Changelog(changes) => {
			parts.push(list_heading());
			for change in changes.iter().take(if length >= 500 { 3 } else { 1 }) {
				let mut row = format!("**<t:{}:f>**", change.timestamp);
				if !change.author.is_empty() {
					row += &format!(" • {}", escape_markdown(&change.author));
				}
				if length > 0 && !change.note.is_empty() {
					row += &format!("\n{}", escape_markdown(&truncate(&change.note, length / 3)));
				}
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(text_display(row));
			}
		}
		Details::Group { headline, summary, stats } => {
			let mut heading = format!("-# {section}Steam group\n## {title}");
			if !headline.is_empty() {
				heading += &format!("\n{}", escape_markdown(headline));
			}
			parts.push(illustrated_text(heading, image));
			if !stats.is_empty() {
				parts.push(text_display(format!("{}{}", emojis::GROUP.optional(extra), stats.join(" • "))));
			}
			if length > 0 && !summary.is_empty() && summary != headline {
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(text_display(escape_markdown(&truncate(summary, length))));
			}
		}
		Details::Announcements(entries) => {
			parts.push(illustrated_text(format!("## {section}{title}"), image));
			for entry in entries.iter().take(if length >= 500 { 3 } else { 1 }) {
				let mut row = format!("**{}**", title_link(&entry.title, &entry.url));
				if !entry.date.is_empty() {
					row += &format!("\n-# {}", escape_markdown(&entry.date));
				}
				if length >= 500 && !entry.excerpt.is_empty() {
					row += &format!("\n{}", escape_markdown(&truncate(&entry.excerpt, length / 5)));
				}
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(text_display(row));
			}
		}
		Details::Announcement(post) => {
			let mut heading = format!("-# {section}Announcement");
			if let Some(source) = &post.source {
				heading += &format!(" • {}", escape_markdown(&truncate(source, 72)));
			}
			if let Some(time) = post.posted {
				heading += &format!(" • <t:{time}:D>");
			}
			parts.push(text_display(format!("{heading}\n## {title}")));
			banner(&mut parts, image);
			if length > 0 && !post.excerpt.is_empty() {
				parts.push(text_display(escape_markdown(&truncate(&post.excerpt, length))));
			}
			let mut stats = Vec::new();
			if let Some(count) = post.upvotes {
				stats.push(emojis::POSITIVE.optional(extra) + &crate::profile::count_label(count, "upvote"));
			}
			if let Some(count) = post.comments {
				stats.push(crate::profile::count_label(count, "comment"));
			}
			if let Some(time) = post.updated {
				stats.push(format!("Updated <t:{time}:R>"));
			}
			if !stats.is_empty() {
				parts.push(text_display(format!("-# {}", stats.join(" • "))));
			}
		}
		Details::GameHub { byline, players, achievements, rating } => {
			let mut heading = format!("## {section}{title}");
			if !byline.is_empty() {
				heading += &format!("\n-# {}", escape_markdown(byline));
			}
			parts.push(text_display(heading));
			banner(&mut parts, image);
			let mut stats = Vec::new();
			if let Some(count) = players {
				stats.push(format!("{}{} playing now", emojis::PLAYING.optional(extra), group_digits(*count)));
			}
			if let Some(count) = achievements {
				let label = crate::profile::count_label(*count, "achievement");
				stats.push(emojis::TROPHY.optional(extra) + &label);
			}
			let mut lines = Vec::new();
			if !stats.is_empty() {
				lines.push(stats.join(" • "));
			}
			if let Some(rating) = rating {
				lines.push(emojis::STAR.optional(extra) + &escape_markdown(rating));
			}
			if !lines.is_empty() {
				parts.push(text_display(lines.join("\n")));
			}
			if length > 0 && !preview.description.is_empty() {
				parts.push(text_display(escape_markdown(&truncate(&preview.description, length))));
			}
		}
		Details::Library { games, .. } | Details::RecentGames(games) => {
			let stats = escape_markdown(&preview.description);
			parts.push(illustrated_text(format!("## {section}{title}\n{stats}"), image));
			if length == 0 {
				return parts;
			}

			let recent = matches!(preview.details, Details::RecentGames(_));
			let most_played = matches!(preview.details, Details::Library { most_played: true, .. });
			let heading = if recent {
				"Recently played"
			} else if most_played {
				"Most played"
			} else {
				"In this library"
			};
			let mut text = format!("**{heading}**");
			for game in games.iter().take(if length >= 500 { 3 } else { 1 }) {
				let url = format!("https://store.steampowered.com/app/{}/", game.appid);
				let link = title_link(&truncate(&game.name, 42), &url);
				text += &format!("\n{link}");
				let time = if recent {
					Some(game.playtime_2weeks)
				} else {
					game.playtime_forever.filter(|_| most_played)
				};
				if let Some(minutes) = time {
					text += &format!(" — {}", crate::profile::duration(u64::from(minutes)));
				}
			}

			let page = worker::Url::parse(page_url).expect("parsed request URL");
			let covers = crate::covers::thumbnail(&page.origin().ascii_serialization(), games);
			parts.push(json!({ "type": SEPARATOR }));
			parts.push(illustrated_text(text, covers.as_deref()));
		}
		Details::Listing(stats) => return listing::details(&section, &title, image, stats, extra),
		Details::Friends(data) => {
			parts.push(list_heading());
			friends::rows(&mut parts, data, length, extra);
		}
		Details::Badges(items) => {
			parts.push(list_heading());
			badges::rows(&mut parts, items, length, extra);
		}
		Details::Discussion(post) => discussions::topic(&mut parts, &title, &section, image, post, length),
		Details::Discussions(items) => {
			parts.push(list_heading());
			discussions::rows(&mut parts, items, length);
		}
		Details::ReviewList(items) => {
			parts.push(list_heading());
			if length == 0 {
				return parts;
			}
			for item in items {
				let link = title_link(&truncate(&item.title, 72), &item.url);
				let mut row = format!("**{link}**");
				if let Some(verdict) = item.verdict {
					row += &format!(" • {verdict}");
				}
				if length >= 750 && !item.text.is_empty() {
					let excerpt = escape_markdown(&truncate(&item.text, 120)).replace('\n', "\n> ");
					row += &format!("\n> {excerpt}");
				}
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(illustrated_text(row, item.image.as_deref().filter(|_| length >= 500)));
			}
		}
		Details::Inventory(items) => {
			parts.push(list_heading());
			inventory::rows(&mut parts, items, length);
		}
		Details::Market(items) => {
			parts.push(list_heading());
			market::rows(&mut parts, items, length, extra);
		}
		Details::Achievements(items) => {
			parts.push(list_heading());
			achievements::rows(&mut parts, items, length);
		}
		Details::Submissions(items) => {
			parts.push(list_heading());
			if length == 0 {
				return parts;
			}

			for item in items {
				parts.push(json!({ "type": SEPARATOR }));
				parts.push(submission_row(item, length, extra));
			}
		}
		Details::Reviews { game, rating, total, percent, recent, recent_positive } => {
			let game = escape_markdown(&truncate(game, length.max(64)));
			let heading = format!("-# {section}Steam reviews\n## {game}");
			parts.push(text_display(heading));
			banner(&mut parts, image);

			let verdict = escape_markdown(rating);

			let votes = group_digits(*total);
			let icon = emojis::POSITIVE.optional(extra);
			let noun = if *total == 1 { "review" } else { "reviews" };
			let overall = format!("### {verdict}\n{icon}**{percent:.0}%** positive across **{votes}** {noun}");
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
	let mut components = details(preview, page_url, tint, length, extra);
	components.push(json!({
		"type": ACTION_ROW,
		"components": [open_in_steam(page_url, tint, url, extra.is_none())]
	}));

	json!({ "type": CONTAINER, "accent_color": tint.rgb, "components": components })
}
