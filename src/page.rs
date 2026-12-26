//! HTML metadata and redirects. JSON requests stop after rendering the Discord payload.
use crate::{
	color::Tint,
	community::{Details, Preview},
	component,
	profile::Profile,
	text::{escape_html, group_digits, iso_date, push_escaped_html, to_plain_text, truncate},
	video::Video,
	workshop::{self, File},
};
use std::{borrow::Cow, fmt::Write};
use worker::Url;

const MAX_OG_DESCRIPTION_LENGTH: usize = 300;
/// Images narrower than this get cropped too much by the large Twitter card.
const MIN_LARGE_CARD_RATIO: f64 = 1.5;

pub struct Page<'a> {
	pub url: &'a Url,
	pub steam: Url,
	pub json: bool,
}

pub enum Output {
	Html(String),
	Json(Option<String>),
}

impl Page<'_> {
	pub fn workshop(&self, file: &File) -> Output {
		let primary = match (&file.video, &file.thumbnail) {
			(Some(Video::YouTube { id }), _) => {
				Some(Cow::Owned(crate::covers::youtube::url(self.url, id, file.tint)))
			}
			(_, Some(image)) => Some(Cow::Borrowed(image.url.as_str())),
			_ => workshop::preview_url(&file.item).map(Cow::Owned),
		};
		let primary = primary.as_deref();
		// A failed color sample should not hide the main artwork.
		let visual = file.is_visual();
		let image = primary.filter(|_| visual || file.thumbnail.is_some());
		let payload = component::workshop_payload(
			file,
			&self.url.origin().ascii_serialization(),
			self.steam.as_str(),
			image,
		);
		if self.json {
			return Output::Json(payload);
		}
		let meta = workshop_metadata(file, self.url.as_str(), primary);
		html(&file.item.title, self.steam.as_str(), meta, payload)
	}

	pub fn profile(&self, profile: &Profile) -> Output {
		let payload =
			component::profile_payload(profile, &self.url.origin().ascii_serialization(), self.steam.as_str());
		if self.json {
			return Output::Json(payload);
		}
		let preview = Preview {
			section: "Profile",
			context: None,
			title: profile.player.personaname.clone(),
			description: profile.description(),
			description_icon: None,
			details: Details::Standard,
			image: profile.player.avatarfull.clone().filter(|url| !url.is_empty()),
		};
		community_page(&preview, self.url.as_str(), payload, profile.tint, self.steam.as_str())
	}

	pub fn community(&self, preview: &Preview, tint: Tint) -> Output {
		let payload = component::community_payload(
			preview,
			&self.url.origin().ascii_serialization(),
			self.steam.as_str(),
			tint,
		);
		if self.json {
			return Output::Json(payload);
		}
		community_page(preview, self.url.as_str(), payload, tint, self.steam.as_str())
	}
}

#[derive(Default)]
struct PreviewImage<'a> {
	url: &'a str,
	size: Option<(u32, u32)>,
	content_type: Option<&'a str>,
}

#[derive(Default)]
struct Meta(String);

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

		if !self.0.is_empty() {
			self.0.push_str("\n\t");
		}
		write!(self.0, r#"<meta {attribute}="{key}" content=""#).unwrap();
		push_escaped_html(&mut self.0, content);
		self.0.push_str("\">");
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

fn workshop_metadata(file: &File, page_url: &str, primary: Option<&str>) -> Meta {
	let File { item, creator, gallery, tint, .. } = file;
	let thumbnail = file.thumbnail.as_ref();
	let description = truncate(&to_plain_text(&item.file_description), MAX_OG_DESCRIPTION_LENGTH);
	let tags: Vec<_> = item.tags.iter().map(|tag| tag.name()).collect();

	// Most sites only use the first image, so the item's own preview goes before the gallery
	let preview = primary.map(|url| match file.video.as_ref() {
		Some(Video::YouTube { .. }) => PreviewImage { url, size: None, content_type: Some("image/jpeg") },
		_ => PreviewImage {
			url,
			size: thumbnail.map(|image| (image.width, image.height)),
			content_type: thumbnail.and_then(|image| image.content_type.as_deref()),
		},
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
	if let Some(Video::Direct { url, mime }) = file.video.as_ref() {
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
		if is_wide || (file.is_visual() && cover.is_some()) {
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

	meta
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

fn community_page(preview: &Preview, page_url: &str, payload: Option<String>, tint: Tint, steam: &str) -> Output {
	let mut meta = Meta::default();
	let kind = match preview.section {
		"Profile" => "profile",
		"Review" | "Discussion" | "Announcement" => "article",
		_ => "website",
	};

	let title = preview.metadata_title();
	let (description, image) = community_metadata(preview);

	meta.add("theme-color", &format!("#{:06x}", tint.rgb));
	meta.add("description", &description);

	meta.add("og:site_name", "Steam Community");
	meta.add("og:type", kind);
	meta.add("og:url", page_url);
	meta.add("og:title", &title);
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
	meta.add("twitter:title", &title);
	meta.add("twitter:description", &description);

	if let Some(url) = image {
		meta.add_image(&PreviewImage { url, ..Default::default() }, &title);
		meta.add("twitter:image", url);
		meta.add("twitter:image:alt", &title);
	}

	html(&title, steam, meta, payload)
}

fn html(title: &str, steam_url: &str, meta: Meta, payload: Option<String>) -> Output {
	let payload = payload
		.map(|json| format!(r#"<script id="discord:component-embed" type="application/json">{json}</script>"#))
		.unwrap_or_default();

	Output::Html(format!(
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
		meta = meta.0,
	))
}
