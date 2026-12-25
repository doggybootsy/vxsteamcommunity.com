use crate::{
	color::{Tint, image_tint},
	http,
};
use image::{ImageReader, Limits, imageops::FilterType};
use std::io::Cursor;

const CACHE_SECONDS: u32 = 30 * 60;

/// Workers only get 128 MB in total
const MAX_DOWNLOAD: usize = 4 * 1024 * 1024;
const MAX_DECODED_BYTES: u64 = 48 * 1024 * 1024;

pub const MAX_MEDIA_URL_LENGTH: usize = 2048;
pub const SMALL: (u32, u32) = (256, 256);

/// Steam can supply a padded thumbnail URL for a full-size community image.
/// The CDN path alone points to the original, with its natural aspect ratio.
pub fn original_workshop_image(url: &str) -> Option<String> {
	workshop_image(url.split(['?', '#']).next()?, None)
}

/// Return an image ready for the embed. Drop oversized media before trying a
/// smaller layout so a single invalid URL doesn't cost the description.
pub fn workshop_image(url: &str, size: Option<(u32, u32)>) -> Option<String> {
	let url = if let Some((width, height)) = size {
		let base = url.split(['?', '#']).next()?;
		format!("{base}?imw={width}&imh={height}&ima=fit&impolicy=Letterbox&imcolor=%23000000&letterbox=true")
	} else {
		url.to_owned()
	};
	(url.chars().count() <= MAX_MEDIA_URL_LENGTH && http::trusted_image(&url)).then_some(url)
}

pub struct Thumbnail {
	pub url: String,
	pub width: u32,
	pub height: u32,
	pub content_type: Option<String>,
	pub tint: Option<Tint>,
}

/// A thumbnail is optional. A download or decode failure must never block a preview.
pub async fn try_get_thumbnail(url: &str) -> Option<Thumbnail> {
	let response = http::image(url, CACHE_SECONDS).await.ok()?;
	let content_type = response.headers().get("content-type").ok().flatten().map(|header| {
		let mime = header.split_once(';').map_or(header.as_str(), |(mime, _)| mime);
		mime.trim().to_owned()
	});

	let body = http::bytes_limited(response, MAX_DOWNLOAD).await.ok()?;

	let mut reader = ImageReader::new(Cursor::new(body)).with_guessed_format().ok()?;

	let mut limits = Limits::default();
	limits.max_image_width = Some(4096);
	limits.max_image_height = Some(4096);
	limits.max_alloc = Some(MAX_DECODED_BYTES);
	reader.limits(limits);

	let image = reader.decode().ok()?;
	let pixels = image.resize_exact(100, 100, FilterType::Nearest).to_rgba8();

	Some(Thumbnail {
		url: url.to_owned(),
		width: image.width(),
		height: image.height(),
		content_type,
		tint: image_tint(&pixels),
	})
}

pub async fn community_tint(image: Option<&str>) -> Tint {
	let Some(url) = image else { return Tint::default() };
	try_get_thumbnail(url)
		.await
		.and_then(|image| image.tint)
		.unwrap_or_default()
}
