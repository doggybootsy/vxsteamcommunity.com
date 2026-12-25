use crate::{
	color::{Tint, fallback_tint},
	community::{Details, Preview},
	component::{
		GalleryImage, community_container, create_container, is_artwork_or_screenshot, preview_url,
		profile_container,
	},
	profile::Profile,
	steam::{Player, WorkshopItem},
	text::{escape_html, group_digits, iso_date, to_plain_text, truncate},
	thumbnail::{MAX_MEDIA_URL_LENGTH, Thumbnail},
	video::Video,
};
use serde_json::{Value, json};

// https://docs.discord.com/developers/link-previews/component-embeds#adding-the-payload
const MAX_PAYLOAD_BYTES: usize = 3000;
pub(crate) const MAX_COMPONENTS: usize = 40;
const DESCRIPTION_LENGTHS: [usize; 5] = [1000, 750, 500, 250, 0];
const MAX_OG_DESCRIPTION_LENGTH: usize = 300;
/// Images narrower than this get cropped too much by the large twitter card
const MIN_LARGE_CARD_RATIO: f64 = 1.5;

pub struct Context<'a> {
	pub item: &'a WorkshopItem,
	pub video: Option<&'a Video>,
	pub creator: &'a Player,
	pub thumbnail: Option<&'a Thumbnail>,
	pub game_icon: Option<&'a str>,
	pub gallery: &'a [GalleryImage],
	pub item_id: &'a str,
	pub page_url: &'a str,
	pub steam_url: &'a str,
}

// Count the container itself, every nested row and its buttons, and section
// accessories. Gallery items are media, not components.
fn component_count(component: &Value) -> usize {
	let mut count = 1;
	if let Some(children) = component["components"].as_array() {
		count += children.iter().map(component_count).sum::<usize>();
	}
	if let Some(accessory) = component.get("accessory") {
		count += component_count(accessory);
	}
	count
}

fn media_fits(component: &Value) -> bool {
	if let Some(url) = component["media"]["url"].as_str() {
		return url.chars().count() <= MAX_MEDIA_URL_LENGTH;
	}
	["components", "items"].iter().all(|key| {
		component[*key]
			.as_array()
			.is_none_or(|children| children.iter().all(media_fits))
	}) && component.get("accessory").is_none_or(media_fits)
}

/// Try each layout with and without optional icons before shortening text or dropping artwork.
fn component_script<Layout: Copy>(
	tint: Tint,
	layouts: impl IntoIterator<Item = Layout>,
	render: impl Fn(Layout, Option<Tint>) -> serde_json::Value,
) -> String {
	for layout in layouts {
		for extra in [Some(tint), None] {
			let component = render(layout, extra);
			if component_count(&component) > MAX_COMPONENTS || !media_fits(&component) {
				continue;
			}

			// Prevent user text containing "</script>" from closing the tag.
			let payload = json!({ "component": component }).to_string().replace('<', "\\u003c");
			if payload.len() > MAX_PAYLOAD_BYTES {
				continue;
			}

			return format!(r#"<script id="discord:component-embed" type="application/json">{payload}</script>"#);
		}
	}

	// Let Open Graph supply the preview when even the smallest layout exceeds the limit.
	String::new()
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

		let attribute = if key.starts_with("og:") || key.starts_with("article:") {
			"property"
		} else {
			"name"
		};

		let content = escape_html(content);
		self.0
			.push(format!(r#"<meta {attribute}="{key}" content="{content}">"#));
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
	let Context { item, creator, thumbnail, gallery, item_id, page_url, steam_url, .. } = *context;

	let tint = thumbnail
		.and_then(|image| image.tint)
		.unwrap_or_else(|| fallback_tint(&item.creator, item_id));
	let primary = thumbnail
		.map(|image| image.url.clone())
		.or_else(|| preview_url(item))
		.or_else(|| match context.video {
			Some(Video::YouTube { id }) => Some(Video::poster(id)),
			_ => None,
		});
	// A failed color sample need not leave a screenshot or artwork without an image.
	let visual = is_artwork_or_screenshot(item) || context.video.is_some();
	let image = primary.as_deref().filter(|_| visual || thumbnail.is_some());
	let layouts = [(1000, false), (1000, true), (750, true), (500, true), (250, true), (120, true), (0, true)];
	let payload = component_script(tint, layouts, |(length, compact), extra| {
		create_container(context, tint, image, length, compact, extra)
	});

	let description = truncate(&to_plain_text(&item.file_description), MAX_OG_DESCRIPTION_LENGTH);
	let tags: Vec<_> = item.tags.iter().map(|tag| tag.name()).collect();

	// Most sites only use the first image, so the item's own preview goes before the gallery
	let preview = primary.as_deref().map(|url| PreviewImage {
		url,
		size: thumbnail.map(|image| (image.width, image.height)),
		content_type: thumbnail.and_then(|image| image.content_type.as_deref()),
	});

	let gallery_images = gallery.iter().map(|image| PreviewImage {
		url: &image.url,
		size: Some((image.width, image.height)),
		content_type: Some(image.content_type),
	});
	let images: Vec<_> = preview.into_iter().chain(gallery_images).collect();

	let cover = images.first();
	let is_wide = cover
		.and_then(|image| image.size)
		.is_some_and(|(width, height)| height > 0 && f64::from(width) / f64::from(height) >= MIN_LARGE_CARD_RATIO);

	let mut meta = Meta::default();
	meta.add("description", &description);
	meta.add("author", &creator.personaname);
	meta.add("keywords", &tags.join(", "));
	meta.add("theme-color", &format!("#{:06x}", tint.rgb));

	meta.add(
		"og:site_name",
		if item.kind().is_some() {
			"Steam Community"
		} else {
			"Steam Workshop"
		},
	);
	if let Some(Video::Direct { url, mime }) = context.video {
		meta.add("og:type", "video.other");
		meta.add("og:video", url);
		meta.add("og:video:type", mime);
	} else {
		meta.add("og:type", "article");
	}
	meta.add("og:locale", "en_US");
	meta.add("og:url", page_url);
	meta.add("og:title", &item.title);
	meta.add("og:description", &description);
	for image in &images {
		meta.add_image(image, &item.title);
	}

	if item.time_created > 0 {
		meta.add("article:published_time", &iso_date(item.time_created));
	}
	if item.time_updated > item.time_created {
		meta.add("article:modified_time", &iso_date(item.time_updated));
	}
	meta.add("article:author", &creator.profileurl);
	meta.add("article:section", item.app_name.as_deref().unwrap_or_default());
	for tag in &tags {
		meta.add("article:tag", tag);
	}

	meta.add(
		"twitter:card",
		if is_wide || (visual && cover.is_some()) {
			"summary_large_image"
		} else {
			"summary"
		},
	);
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

	let (metric, count) = if item.kind().is_some() {
		("Views", item.views)
	} else {
		("Subscribers", item.subscriptions)
	};
	meta.add("twitter:label2", metric);
	meta.add("twitter:data2", &group_digits(count));

	html_page(&item.title, steam_url, meta, &payload)
}

pub fn render_profile(profile: &Profile, steam_url: &str, page_url: &str) -> String {
	// Keep tracking parameters out of the masked link and section buttons.
	let url = steam_url.split('?').next().unwrap_or(steam_url);

	// Shorten long profiles before omitting the background or activity section.
	let layouts = [(3, 240, true), (2, 240, true), (2, 90, true), (3, 180, false), (2, 80, false), (0, 0, false)];
	let payload = component_script(profile.tint, layouts, |(game_limit, bio_limit, artwork), extra| {
		profile_container(profile, page_url, url, game_limit, bio_limit, artwork, extra)
	});

	let preview = Preview {
		section: "Profile",
		title: profile.player.personaname.clone(),
		description: profile.description(),
		description_icon: None,
		details: Details::Standard,
		image: profile.player.avatarfull.clone().filter(|url| !url.is_empty()),
	};

	community_page(&preview, steam_url, page_url, &payload, profile.tint)
}

pub fn render_community(preview: &Preview, steam_url: &str, page_url: &str, tint: Tint) -> String {
	let payload = component_script(tint, DESCRIPTION_LENGTHS, |length, extra| {
		community_container(preview, page_url, steam_url, tint, length, extra)
	});

	community_page(preview, steam_url, page_url, &payload, tint)
}

// Open Graph clients cannot read Discord's rows. Include the first public item
// and use its artwork when the page has no image of its own.
fn community_metadata(preview: &Preview) -> (String, Option<&str>) {
	let first = match &preview.details {
		Details::Submissions(rows) => rows.first().map(|r| (&r.title, r.image.as_deref())),
		Details::Market(rows) => rows.first().map(|r| (&r.name, r.image.as_deref())),
		Details::Inventory(rows) => rows.first().map(|r| (&r.name, r.image.as_deref())),
		Details::ReviewList(rows) => rows.first().map(|r| (&r.title, r.image.as_deref())),
		Details::Badges(rows) => rows.first().map(|r| (&r.name, r.image.as_deref())),
		Details::Achievements(rows) => rows.first().map(|r| (&r.localized_name, r.icon.as_deref())),
		Details::Discussions(rows) => rows.first().map(|r| (&r.post.title, None)),
		Details::Changelog(rows) => rows.first().map(|r| (&r.note, None)),
		_ => None,
	};
	let mut description = preview.description.clone();
	let mut image = preview.image.as_deref();
	if let Some((title, artwork)) = first {
		if !title.is_empty() {
			if !description.is_empty() {
				description += " • ";
			}
			description += title;
		}
		image = image.or(artwork);
	}
	if description.is_empty() {
		description = preview.section.to_owned();
	}
	(truncate(&description, MAX_OG_DESCRIPTION_LENGTH), image)
}

fn community_page(preview: &Preview, steam_url: &str, page_url: &str, payload: &str, tint: Tint) -> String {
	let mut meta = Meta::default();
	let kind = match preview.section {
		"Profile" => "profile",
		"Review" | "Discussion" | "Announcement" => "article",
		_ => "website",
	};

	let (description, image) = community_metadata(preview);

	meta.add("theme-color", &format!("#{:06x}", tint.rgb));
	meta.add("description", &description);

	meta.add("og:site_name", "Steam Community");
	meta.add("og:type", kind);
	meta.add("og:url", page_url);
	meta.add("og:title", &preview.title);
	meta.add("og:description", &description);

	let (published, modified) = match &preview.details {
		Details::Announcement(post) => (post.posted, post.updated),
		Details::Discussion(post) => (post.originalpost_date, None),
		_ => (None, None),
	};
	if let Some(time) = published.filter(|&time| time > 0) {
		meta.add("article:published_time", &iso_date(time));
	}
	if let Some(time) = modified {
		meta.add("article:modified_time", &iso_date(time));
	}
	let banner = image.is_some()
		&& matches!(preview.details, Details::Announcement(_) | Details::GameHub { .. } | Details::Reviews { .. });
	meta.add("twitter:card", if banner { "summary_large_image" } else { "summary" });
	meta.add("twitter:title", &preview.title);
	meta.add("twitter:description", &description);

	if let Some(url) = image {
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
