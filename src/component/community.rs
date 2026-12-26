mod achievements;
mod badges;
mod discussions;
mod friends;
mod inventory;
mod listing;
mod market;

use super::{
	MEDIA_GALLERY, SEPARATOR, action_row, compact_count, component_payload, heading, illustrated_text,
	open_in_steam, quote, text_display, title_link,
};
use crate::{
	color::Tint,
	community::{Context, Details, Preview, Submission},
	emojis,
	text::{escape_markdown, group_digits, truncate},
};
use serde_json::{Value, json};

pub fn community_payload(preview: &Preview, origin: &str, steam: &str, tint: Tint) -> Option<String> {
	component_payload(tint, [1000, 750, 500, 250, 0], |length, extra| {
		let mut components = details(preview, origin, tint, length, extra);
		let open = open_in_steam(origin, tint, steam, extra.is_none());
		components.push(action_row(vec![open]));
		components
	})
}

// Keep previews of individual entries shorter than the body of a detail page.
const ROW_EXCERPT: usize = 120;

// Titles, row labels and metadata are already escaped or formatted Markdown.
fn row(title: &str, metadata: &str) -> String {
	let mut text = format!("**{title}**");
	if !metadata.is_empty() {
		text += &format!("\n-# {metadata}");
	}
	text
}

fn push_row(parts: &mut Vec<Value>, text: String, image: Option<&str>) {
	parts.push(json!({ "type": SEPARATOR }));
	parts.push(illustrated_text(text, image));
}

fn submission_row(parts: &mut Vec<Value>, item: &Submission, length: usize, extra: Option<Tint>) {
	let title = title_link(&item.title, &item.url);
	let mut stats = Vec::new();
	if let Some(game) = &item.game {
		stats.push(escape_markdown(game));
	}
	if let Some(count) = item.subscribers {
		stats.push(emojis::SUBSCRIBERS.optional(extra) + &compact_count(count, "subscriber"));
	} else if let Some(count) = item.views {
		stats.push(emojis::VIEWS.optional(extra) + &compact_count(count, "view"));
	}
	if let Some(count) = item.favorites {
		stats.push(emojis::FAVORITES.optional(extra) + &compact_count(count, "favorite"));
	}
	let mut text = row(&title, &stats.join(" • "));
	if let Some(time) = item.updated.filter(|_| length >= 750) {
		text += &format!("\n-# Updated <t:{time}:R>");
	}
	push_row(parts, text, item.image.as_deref().filter(|_| length >= 500));
}

fn banner(parts: &mut Vec<Value>, image: Option<&str>) {
	if let Some(url) = image {
		parts.push(json!({ "type": MEDIA_GALLERY, "items": [{ "media": { "url": url } }] }));
	}
}

fn details(preview: &Preview, origin: &str, tint: Tint, length: usize, extra: Option<Tint>) -> Vec<Value> {
	let profile_section = matches!(preview.context, Some(Context::Owner(_)));
	let section = match preview.description_icon {
		Some(icon) if profile_section => icon.optional(extra),
		_ => emojis::section_prefix(preview.section, tint),
	};
	let title = escape_markdown(&preview.heading_title(if length == 0 { 64 } else { 200 }));
	let image = preview
		.image
		.as_deref()
		.filter(|url| length >= 500 || (length > 0 && url.len() <= 320));
	let mut parts = Vec::new();
	let excerpt_length = length.min(super::MAX_EXCERPT);

	// Profile sections already name their owner in the heading.
	let source = match &preview.context {
		Some(Context::Reviewer(name)) => {
			format!("Review by {}", escape_markdown(name))
		}
		Some(Context::Subject(name)) if preview.section == "Discussion" => {
			format!("Discussion in {}", escape_markdown(name))
		}
		Some(Context::Subject(name)) => escape_markdown(name),
		Some(Context::Owner(_)) | None => String::new(),
	};
	let header = |summary: &str| {
		let subtitle = match (source.is_empty(), summary.is_empty()) {
			(true, true) => String::new(),
			(true, false) => format!("{section}{summary}"),
			(false, true) => format!("{section}{source}"),
			(false, false) => format!("{section}{source}\n{summary}"),
		};
		heading(&title, &subtitle)
	};
	let list_heading = || {
		let count = escape_markdown(&truncate(&preview.description, length.max(96)));
		illustrated_text(header(&count), image)
	};

	match &preview.details {
		Details::Changelog(changes) => {
			parts.push(list_heading());
			for change in changes.iter().take(if length >= 500 { 3 } else { 1 }) {
				let mut text = row(&format!("<t:{}:f>", change.timestamp), &escape_markdown(&change.author));
				if length > 0 && !change.note.is_empty() {
					text +=
						&format!("\n{}", escape_markdown(&truncate(&change.note, ROW_EXCERPT.min(length / 3))));
				}
				push_row(&mut parts, text, None);
			}
		}
		Details::Group { headline, summary, stats } => {
			let mut text = header("Steam group");
			if !headline.is_empty() && headline != &preview.title {
				text += &format!("\n{}", escape_markdown(headline));
			}
			if !stats.is_empty() {
				text += &format!("\n-# {}", stats.join(" • "));
			}
			parts.push(illustrated_text(text, image));
			if length > 0 && !summary.is_empty() && summary != headline {
				push_row(&mut parts, escape_markdown(&truncate(summary, excerpt_length)), None);
			}
		}
		Details::Announcements(entries) => {
			parts.push(illustrated_text(header(""), image));
			for entry in entries.iter().take(if length >= 500 { 3 } else { 1 }) {
				let mut text = row(&title_link(&entry.title, &entry.url), &escape_markdown(&entry.date));
				if length >= 500 && !entry.excerpt.is_empty() {
					text +=
						&format!("\n{}", escape_markdown(&truncate(&entry.excerpt, ROW_EXCERPT.min(length / 5))));
				}
				push_row(&mut parts, text, None);
			}
		}
		Details::Announcement(post) => {
			let mut byline = "Announcement".to_owned();
			if let Some(source) = &post.source {
				byline += &format!(" from {}", escape_markdown(&truncate(source, 72)));
			}
			if let Some(time) = post.posted {
				byline += &format!(" • <t:{time}:D>");
			}
			parts.push(text_display(header(&byline)));
			banner(&mut parts, image);
			if length > 0 && !post.excerpt.is_empty() {
				parts.push(text_display(escape_markdown(&truncate(&post.excerpt, excerpt_length))));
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
			parts.push(text_display(header(&escape_markdown(byline))));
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
				parts.push(text_display(escape_markdown(&truncate(&preview.description, excerpt_length))));
			}
		}
		Details::Library { games, .. } | Details::RecentGames(games) => {
			parts.push(list_heading());
			if length == 0 {
				return parts;
			}

			let recent = matches!(preview.details, Details::RecentGames(_));
			let most_played = matches!(preview.details, Details::Library { most_played: true, .. });
			let heading = if recent {
				"Playtime by game"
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

			let covers = crate::covers::thumbnail(origin, games);
			push_row(&mut parts, text, covers.as_deref());
		}
		Details::Listing(stats) => return listing::details(&section, &title, image, stats),
		Details::Friends(data) => {
			parts.push(list_heading());
			friends::rows(&mut parts, data, length, extra);
		}
		Details::Badges(items) => {
			parts.push(list_heading());
			badges::rows(&mut parts, items, length, extra);
		}
		Details::Discussion(post) => discussions::topic(&mut parts, header(""), image, post, excerpt_length),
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
				let mut text = row(&link, item.verdict.unwrap_or_default());
				if length >= 750 && !item.text.is_empty() {
					text += &format!("\n{}", quote(&truncate(&item.text, ROW_EXCERPT)));
				}
				push_row(&mut parts, text, item.image.as_deref().filter(|_| length >= 500));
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
				submission_row(&mut parts, item, length, extra);
			}
		}
		Details::Reviews { rating, total, percent, recent, recent_positive } => {
			parts.push(text_display(header("")));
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
				let sample = if *recent == 1 {
					"Latest review".to_owned()
				} else {
					format!("Latest {recent} reviews")
				};
				parts.push(text_display(format!("{clock}{sample} • **{rate:.0}%** positive")));
			}
		}
		Details::Review { verdict, stats, text } => {
			let mut intro = header("");
			intro += &format!("\n{}", row(verdict, &stats.join(" • ")));
			parts.push(illustrated_text(intro, image));
			if length > 0 && !text.is_empty() {
				parts.push(text_display(quote(&truncate(text, excerpt_length))));
			}
		}
		Details::Standard if profile_section => parts.push(list_heading()),
		Details::Standard => {
			parts.push(illustrated_text(header(""), image));
			if length > 0 && !preview.description.is_empty() {
				let prefix = preview
					.description_icon
					.map(|icon| icon.optional(extra))
					.unwrap_or_default();
				let description = truncate(&preview.description, excerpt_length);
				parts.push(text_display(prefix + &escape_markdown(&description)));
			}
		}
	}

	parts
}
