use crate::{
	color::fallback_color,
	community::Preview,
	component::{GalleryImage, community_container, create_container, profile_container},
	steam::{Player, WorkshopItem},
	text::{escape_html, group_digits, iso_date, to_plain_text, truncate},
	thumbnail::Thumbnail,
};
use serde_json::json;

// https://docs.discord.com/developers/link-previews/component-embeds#adding-the-payload
const MAX_PAYLOAD_BYTES: usize = 3000;
const DESCRIPTION_LENGTHS: [usize; 5] = [1000, 750, 500, 250, 0];
const MAX_OG_DESCRIPTION_LENGTH: usize = 300;
/// Images narrower than this get cropped too much by the large twitter card
const MIN_LARGE_CARD_RATIO: f64 = 1.5;

pub struct Context<'a> {
	pub item: &'a WorkshopItem,
	pub creator: &'a Player,
	pub thumbnail: Option<&'a Thumbnail>,
	pub gallery: &'a [GalleryImage],
	pub item_id: &'a str,
	pub page_url: &'a str,
	pub steam_url: &'a str,
}

/// Uses the longest description that still fits in Discord's limit, or nothing so the open graph tags get used
fn create_payload(context: &Context, color: u32) -> Option<String> {
	let Context { item, creator, thumbnail, gallery, item_id, .. } = *context;

	DESCRIPTION_LENGTHS.into_iter().find_map(|length| {
		let container = create_container(item, creator, thumbnail, gallery, color, item_id, length);
		component_script(container)
	})
}

fn component_script(container: serde_json::Value) -> Option<String> {
	// Stops a "</script>" in the text from closing the tag
	let payload = json!({ "component": container }).to_string().replace('<', "\\u003c");
	(payload.len() <= MAX_PAYLOAD_BYTES)
		.then(|| format!(r#"<script id="discord:component-embed" type="application/json">{payload}</script>"#))
}

#[derive(Default)]
struct PreviewImage<'a> {
	url: &'a str,
	size: Option<(u32, u32)>,
	content_type: Option<&'a str>,
}

#[derive(Default)]
struct Meta(Vec<String>);

impl Meta {
	/// Open graph tags use "property", everything else uses "name". Tags without any content are left out
	fn add(&mut self, key: &str, content: &str) {
		if content.is_empty() {
			return;
		}

		let attribute = if key.starts_with("og:") || key.starts_with("article:") { "property" } else { "name" };
		self.0.push(format!(r#"<meta {attribute}="{key}" content="{}">"#, escape_html(content)));
	}

	/// The og:image:* tags describe the og:image before them, so the order matters
	fn add_image(&mut self, image: &PreviewImage, alt: &str) {
		self.add("og:image", image.url);
		if image.url.starts_with("https:") {
			self.add("og:image:secure_url", image.url);
		}
		self.add("og:image:type", image.content_type.unwrap_or_default());
		if let Some((width, height)) = image.size {
			self.add("og:image:width", &width.to_string());
			self.add("og:image:height", &height.to_string());
		}
		self.add("og:image:alt", alt);
	}
}

/// A page with link preview tags, people that open it get sent to the workshop item
pub fn render(context: &Context) -> String {
	let Context { item, creator, thumbnail, gallery, item_id, page_url, steam_url } = *context;

	let color = thumbnail.map_or_else(|| fallback_color(&item.creator, item_id), |thumbnail| thumbnail.color);
	let payload = create_payload(context, color).unwrap_or_default();

	let description = truncate(&to_plain_text(&item.file_description), MAX_OG_DESCRIPTION_LENGTH);
	let tags: Vec<_> = item.tags.iter().map(|tag| tag.name()).collect();

	// Most sites only use the first image, so the item's own preview goes before the gallery
	let preview = match thumbnail {
		Some(thumbnail) => Some(PreviewImage {
			url: &thumbnail.url,
			size: Some((thumbnail.width, thumbnail.height)),
			content_type: thumbnail.content_type.as_deref(),
		}),
		None if !item.preview_url.is_empty() => {
			Some(PreviewImage { url: &item.preview_url, ..Default::default() })
		}
		None => None,
	};
	let images: Vec<_> = preview
		.into_iter()
		.chain(gallery.iter().map(|image| PreviewImage {
			url: &image.url,
			size: Some((image.width, image.height)),
			content_type: Some(image.content_type),
		}))
		.collect();

	let cover = images.first();
	let is_wide = cover
		.and_then(|image| image.size)
		.is_some_and(|(width, height)| height > 0 && f64::from(width) / f64::from(height) >= MIN_LARGE_CARD_RATIO);

	let mut meta = Meta::default();
	meta.add("description", &description);
	meta.add("author", &creator.personaname);
	meta.add("keywords", &tags.join(", "));
	meta.add("theme-color", &format!("#{color:06x}"));

	meta.add("og:site_name", if item.kind().is_some() { "Steam Community" } else { "Steam Workshop" });
	meta.add("og:type", "article");
	meta.add("og:locale", "en_US");
	meta.add("og:url", page_url);
	meta.add("og:title", &item.title);
	meta.add("og:description", &description);
	for image in &images {
		meta.add_image(image, &item.title);
	}

	meta.add("article:published_time", &iso_date(item.time_created));
	meta.add("article:modified_time", &iso_date(item.time_updated));
	meta.add("article:author", &creator.profileurl);
	meta.add("article:section", item.app_name.as_deref().unwrap_or_default());
	for tag in &tags {
		meta.add("article:tag", tag);
	}

	meta.add("twitter:card", if is_wide { "summary_large_image" } else { "summary" });
	meta.add("twitter:url", page_url);
	meta.add("twitter:title", &item.title);
	meta.add("twitter:description", &description);
	if let Some(cover) = cover {
		meta.add("twitter:image", cover.url);
		meta.add("twitter:image:alt", &item.title);
	}
	// Slack shows these as fields
	meta.add("twitter:label1", "Created by");
	meta.add("twitter:data1", &creator.personaname);
	let (metric, count) =
		if item.kind().is_some() { ("Views", item.views) } else { ("Subscribers", item.subscriptions) };
	meta.add("twitter:label2", metric);
	meta.add("twitter:data2", &group_digits(count));

	html_page(&item.title, steam_url, meta, &payload)
}

const COMMUNITY_COLOR: u32 = 0x1b2838;

pub fn render_profile(player: &Player, steam_url: &str, page_url: &str) -> String {
	let payload = component_script(profile_container(player, steam_url, COMMUNITY_COLOR)).unwrap_or_default();
	let mut details = Vec::new();
	if let Some(game) = player.gameextrainfo.as_deref().filter(|game| !game.is_empty()) {
		details.push(format!("Playing {game}"));
	}
	if let Some(created) = player.timecreated.filter(|&time| time > 0) {
		details.push(format!("Member since {}", &iso_date(created)[..10]));
	}
	if details.is_empty() {
		details.push("Steam Community profile".to_owned());
	}
	let preview = Preview {
		section: "Profile",
		title: player.personaname.clone(),
		description: details.join(" • "),
		image: player.avatarfull.clone().filter(|url| !url.is_empty()),
	};
	community_page(&preview, steam_url, page_url, &payload)
}

pub fn render_community(preview: &Preview, steam_url: &str, page_url: &str) -> String {
	let payload = DESCRIPTION_LENGTHS
		.into_iter()
		.find_map(|len| component_script(community_container(preview, steam_url, COMMUNITY_COLOR, len)))
		.unwrap_or_default();
	community_page(preview, steam_url, page_url, &payload)
}

fn community_page(preview: &Preview, steam_url: &str, page_url: &str, payload: &str) -> String {
	let mut meta = Meta::default();
	let kind = match preview.section {
		"Profile" => "profile",
		"Review" | "Discussion" | "Announcement" => "article",
		_ => "website",
	};
	let description = if preview.description.is_empty() { preview.section } else { &preview.description };
	meta.add("theme-color", &format!("#{COMMUNITY_COLOR:06x}"));
	meta.add("description", description);
	meta.add("og:site_name", "Steam Community");
	meta.add("og:type", kind);
	meta.add("og:url", page_url);
	meta.add("og:title", &preview.title);
	meta.add("og:description", description);
	meta.add("twitter:card", "summary");
	meta.add("twitter:title", &preview.title);
	meta.add("twitter:description", description);
	if let Some(url) = &preview.image {
		meta.add_image(&PreviewImage { url, ..Default::default() }, &preview.title);
		meta.add("twitter:image", url);
		meta.add("twitter:image:alt", &preview.title);
	}
	html_page(&preview.title, steam_url, meta, payload)
}

fn html_page(title: &str, steam_url: &str, meta: Meta, payload: &str) -> String {
	format!(
		r#"<!DOCTYPE html>
<html lang="en" prefix="og: https://ogp.me/ns# article: https://ogp.me/ns/article#">
<head>
	<meta charset="UTF-8">
	<meta name="viewport" content="width=device-width, initial-scale=1.0">
	<title>{title}</title>
	<meta http-equiv="refresh" content="0; url={steam_url}">
	{meta}
	{payload}
</head>
<body>
	You should be automatically redirected. If you are not redirected, <a href="{steam_url}">click here</a>.
</body>
</html>"#,
		title = escape_html(title),
		steam_url = escape_html(steam_url),
		meta = meta.0.join("\n\t"),
	)
}
