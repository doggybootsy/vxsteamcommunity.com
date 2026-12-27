//! The subset of Discord components used in a card. Keep numeric wire types here.
use crate::{
	color::Tint,
	emojis::{self, Emoji, Icon},
	text::{title_link, utf16_len},
};
use serde::Serialize;

// https://docs.discord.com/developers/components/reference#component-object-component-types
const ACTION_ROW: u8 = 1;
const BUTTON: u8 = 2;
const SECTION: u8 = 9;
const TEXT_DISPLAY: u8 = 10;
const THUMBNAIL: u8 = 11;
const MEDIA_GALLERY: u8 = 12;
const SEPARATOR: u8 = 14;

const LINK_BUTTON: u8 = 5;
const MAX_BUTTON_URL_LENGTH: usize = 512;
const LARGE_SPACING: u8 = 2;

#[derive(Serialize)]
#[serde(untagged)]
pub enum Component {
	Text {
		content: String,
		r#type: u8,
	},
	Section {
		accessory: Thumbnail,
		components: Vec<Component>,
		r#type: u8,
	},
	Gallery {
		items: Vec<GalleryItem>,
		r#type: u8,
	},
	Separator {
		#[serde(skip_serializing_if = "Option::is_none")]
		divider: Option<bool>,
		#[serde(skip_serializing_if = "Option::is_none")]
		spacing: Option<u8>,
		r#type: u8,
	},
	Actions {
		components: Vec<Button>,
		r#type: u8,
	},
}

#[derive(Serialize)]
pub struct Thumbnail {
	pub(super) media: Media,
	r#type: u8,
}

#[derive(Serialize)]
pub struct GalleryItem {
	#[serde(skip_serializing_if = "Option::is_none")]
	description: Option<&'static str>,
	pub(super) media: Media,
}

#[derive(Serialize)]
pub struct Media {
	pub(super) url: String,
}

pub fn text_display(content: String) -> Component {
	Component::Text { content, r#type: TEXT_DISPLAY }
}

pub fn section(components: Vec<Component>, url: &str) -> Component {
	let accessory = Thumbnail { media: Media { url: url.into() }, r#type: THUMBNAIL };
	Component::Section { accessory, components, r#type: SECTION }
}

pub fn illustrated_text(content: String, image: Option<&str>) -> Component {
	let text = text_display(content);
	match image.filter(|url| !url.is_empty()) {
		Some(url) => section(vec![text], url),
		None => text,
	}
}

pub fn gallery<'a>(urls: impl IntoIterator<Item = &'a str>, description: Option<&'static str>) -> Component {
	let items = urls
		.into_iter()
		.map(|url| GalleryItem { media: Media { url: url.into() }, description })
		.collect();
	Component::Gallery { items, r#type: MEDIA_GALLERY }
}

pub fn separator() -> Component {
	Component::Separator { divider: None, spacing: None, r#type: SEPARATOR }
}

pub fn large_separator() -> Component {
	Component::Separator { divider: Some(true), spacing: Some(LARGE_SPACING), r#type: SEPARATOR }
}

#[derive(Serialize)]
pub struct Button {
	#[serde(skip_serializing_if = "Option::is_none")]
	emoji: Option<Emoji>,
	label: &'static str,
	style: u8,
	r#type: u8,
	url: String,
}

impl Button {
	pub fn new(label: &'static str, url: String, emoji: Option<Emoji>) -> Self {
		Self { emoji, label, style: LINK_BUTTON, r#type: BUTTON, url }
	}
}

// The same-origin launch page hands the destination to Steam and offers an HTTPS fallback.
pub fn link_button(origin: &str, tint: Tint, label: &'static str, icon: Icon, destination: &str) -> Button {
	let path = destination
		.strip_prefix("https://steamcommunity.com/")
		.expect("Steam Community destination");
	Button::new(label, format!("{origin}/open/{path}"), Some(icon.button(tint)))
}

pub fn open_in_steam(origin: &str, tint: Tint, destination: &str, compact: bool) -> Button {
	let shortened;
	let url = if (compact || utf16_len(destination) > MAX_BUTTON_URL_LENGTH) && destination.contains('?') {
		shortened = crate::routes::compact_destination(destination);
		&shortened
	} else {
		destination
	};
	link_button(origin, tint, "Open in Steam", emojis::OPEN, url)
}

// Preserve long Market links as Markdown if they exceed Discord's button limit.
pub fn action_row(buttons: Vec<Button>) -> Component {
	if buttons
		.iter()
		.all(|button| utf16_len(&button.url) <= MAX_BUTTON_URL_LENGTH)
	{
		return Component::Actions { components: buttons, r#type: ACTION_ROW };
	}
	let links = buttons.iter().map(|button| {
		let url = button.url.replace('(', "%28").replace(')', "%29");
		title_link(button.label, &url)
	});
	text_display(links.collect::<Vec<_>>().join(" • "))
}
