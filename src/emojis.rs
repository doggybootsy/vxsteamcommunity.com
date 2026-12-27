//! Discord application emojis. Inline variants use the same name with an i_ prefix.
use crate::color::Tint;
use serde::Serialize;
use std::{collections::HashMap, sync::LazyLock};

static IDS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
	serde_json::from_str(include_str!("emoji-ids.json")).expect("valid Discord emoji name and ID map")
});

#[derive(Clone, Copy)]
pub struct Icon {
	key: &'static str,
	fallback: &'static str,
}

const fn icon(key: &'static str, fallback: &'static str) -> Icon {
	Icon { key, fallback }
}

pub const OPEN: Icon = icon("steam", "🔗");
pub const GAMES: Icon = icon("controller", "🎮");
pub const INVENTORY: Icon = icon("lootbox", "🎒");
pub const WORKSHOP: Icon = icon("tools", "🧰");
pub const GROUP: Icon = icon("group", "👥");
pub const USER: Icon = icon("user", "👤");
pub const SUBSCRIBERS: Icon = icon("userplus", "");
pub const VIEWS: Icon = icon("eye", "");
pub const FAVORITES: Icon = icon("heart", "");
pub const POSITIVE: Icon = icon("thumbsup", "");
pub const CALENDAR: Icon = icon("calendar", "");
pub const UPDATED: Icon = icon("refresh", "");
pub const FRIENDS: Icon = icon("friends", "");
pub const PRIVATE: Icon = icon("lock", "");
pub const PLAYING: Icon = icon("play", "");
pub const LIBRARY: Icon = icon("gridsquare", "");
pub const SEARCH: Icon = icon("magnifyingglass", "");
pub const PRICE: Icon = icon("bill", "");
pub const CHANGELOG: Icon = icon("file", "📝");
pub const ACTIVITY: Icon = icon("clock", "");
pub const TAG: Icon = icon("tag", "🏷️");
pub const TAGS: Icon = icon("tags", "🏷️");
pub const STAR: Icon = icon("star", "");
pub const MEDAL: Icon = icon("medal", "");
pub const TROPHY: Icon = icon("trophy", "");
pub const LINK: Icon = icon("link", "");

pub fn section_prefix(section: &str, tint: Tint) -> String {
	let symbol = match section {
		"Game hub" | "Games" => GAMES,
		"Inventory" => INVENTORY,
		"Workshop" | "Change notes" => WORKSHOP,
		"Group" => GROUP,
		"Friends" => FRIENDS,
		"Screenshot" | "Screenshots" => icon("camera", ""),
		"Artwork" => icon("paintpalette", ""),
		"Video" | "Videos" => icon("video", ""),
		"Guide" | "Guides" => icon("book", ""),
		"Review" | "Reviews" => STAR,
		"Discussion" => icon("chat", ""),
		"Discussions" => icon("forum", ""),
		"Announcement" | "Announcements" => icon("announcement", ""),
		"Achievements" => TROPHY,
		"Badges" => MEDAL,
		"Community Market" | "Market search" | "Market listing" => icon("shop", ""),
		"Collection" => icon("collection", ""),
		_ => return String::new(),
	};

	symbol.prefix(tint)
}

#[derive(Serialize)]
pub struct Emoji {
	#[serde(skip_serializing_if = "Option::is_none")]
	id: Option<&'static str>,
	name: &'static str,
}

impl Icon {
	pub fn optional(self, tint: Option<Tint>) -> String {
		tint.map(|t| self.prefix(t)).unwrap_or_default()
	}

	pub fn button(self, tint: Tint) -> Emoji {
		let name = format!("{}_{}", tint.name, self.key);
		match IDS.get_key_value(name.as_str()) {
			Some((&name, &id)) => Emoji { name, id: Some(id) },
			None => Emoji { name: self.fallback, id: None },
		}
	}

	pub fn prefix(self, tint: Tint) -> String {
		let name = format!("{}_{}", tint.name, self.key);
		let inline = format!("i_{name}");

		let emoji = IDS
			.get_key_value(inline.as_str())
			.or_else(|| IDS.get_key_value(name.as_str()));
		if let Some((key, id)) = emoji {
			return format!("<:{key}:{id}> ");
		}

		match self.key {
			"tag" | "tags" => format!("{} ", self.fallback),
			_ => String::new(),
		}
	}
}
