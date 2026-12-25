use super::{SEPARATOR, illustrated_text, text_display, title_link};
use crate::{
	community::discussions::{Post, Thread},
	text::{escape_markdown, group_digits, truncate},
};
use serde_json::{Value, json};

fn avatar(post: &Post) -> Option<&str> {
	let image = post.author.as_ref()?.avatarfull.as_deref()?;
	let url = worker::Url::parse(image).ok()?;
	let host = url.host_str()?;
	(url.scheme() == "https" && (host.ends_with(".steamstatic.com") || host.ends_with(".steamusercontent.com")))
		.then_some(image)
}

fn byline(post: &Post, linked: bool) -> String {
	let mut stats = Vec::new();
	if let Some(author) = &post.author {
		let name = truncate(&author.personaname, 42);
		let label = if linked {
			title_link(&name, &format!("https://steamcommunity.com/profiles/{}/", author.steamid))
		} else {
			escape_markdown(&name)
		};
		stats.push(format!("by {label}"));
	}
	if let Some(posted) = post.originalpost_date.filter(|&time| time > 0) {
		stats.push(format!("<t:{posted}:d>"));
	}
	if let Some(replies) = post.replies {
		let noun = if replies == 1 { "reply" } else { "replies" };
		stats.push(format!("{} {noun}", group_digits(u64::from(replies))));
	}
	if post.sticky {
		stats.push("Pinned".to_owned());
	}
	if post.locked {
		stats.push("Locked".to_owned());
	}
	stats.join(" • ")
}

pub(super) fn topic(
	parts: &mut Vec<Value>,
	title: &str,
	section: &str,
	image: Option<&str>,
	post: &Post,
	length: usize,
) {
	let mut heading = format!("-# {section}Discussion\n## {title}");
	let author = byline(post, true);
	if !author.is_empty() {
		heading += &format!("\n-# {author}");
	}
	parts.push(illustrated_text(heading, avatar(post).or(image)));
	if length == 0 {
		return;
	}
	let body = post.body();
	if !body.is_empty() {
		let quote = escape_markdown(&truncate(&body, length));
		parts.push(text_display(format!("> {quote}")));
	}
	if let Some(last) = post
		.lastpost_date
		.filter(|&time| time > post.originalpost_date.unwrap_or(0) && post.replies != Some(0))
	{
		parts.push(text_display(format!("-# Latest reply <t:{last}:R>")));
	}
}

pub(super) fn rows(parts: &mut Vec<Value>, items: &[Thread], length: usize) {
	if length == 0 {
		return;
	}
	for item in items {
		let post = &item.post;
		let mut text = format!("**{}**", title_link(&truncate(&post.title, 96), &item.url));
		let author = byline(post, false);
		if !author.is_empty() {
			text += &format!("\n-# {author}");
		}
		if length >= 500 {
			let excerpt = post.body();
			if !excerpt.is_empty() {
				text += &format!("\n-# {}", escape_markdown(&truncate(&excerpt, length / 5)));
			}
		}
		parts.push(json!({ "type": SEPARATOR }));
		parts.push(illustrated_text(text, avatar(post).filter(|_| length >= 750)));
	}
}
