use crate::{
	color::{Tint, image_tint},
	http,
};
use image::{ImageReader, Limits, imageops::FilterType};
use serde_json::json;
use std::io::Cursor;

const CACHE_SECONDS: u32 = 30 * 60;

/// Workers only get 128 MB in total
const MAX_DECODED_BYTES: u64 = 64 * 1024 * 1024;

pub struct Thumbnail {
	pub url: String,
	pub width: u32,
	pub height: u32,
	pub content_type: Option<String>,
	pub tint: Option<Tint>,
}

async fn get_thumbnail(url: &str) -> Result<Thumbnail, String> {
	let response = http::get(url, json!({}), CACHE_SECONDS).await?;
	let content_type = response.headers().get("content-type").ok().flatten().map(|header| {
		let mime = header.split_once(';').map_or(header.as_str(), |(mime, _)| mime);
		mime.trim().to_owned()
	});

	let body = http::bytes(response).await?;

	let mut reader = ImageReader::new(Cursor::new(body))
		.with_guessed_format()
		.map_err(|error| error.to_string())?;

	let mut limits = Limits::default();
	limits.max_alloc = Some(MAX_DECODED_BYTES);
	reader.limits(limits);

	let image = reader.decode().map_err(|error| error.to_string())?;
	let pixels = image.resize_exact(100, 100, FilterType::Nearest).to_rgba8();

	Ok(Thumbnail {
		url: url.to_owned(),
		width: image.width(),
		height: image.height(),
		content_type,
		tint: image_tint(&pixels),
	})
}

/// Thumbnails are optional on workshop items, and a broken one shouldn't stop the rest from being embedded
pub async fn try_get_thumbnail(url: &str) -> Option<Thumbnail> {
	if url.is_empty() {
		return None;
	}

	get_thumbnail(url)
		.await
		.inspect_err(|error| worker::console_error!("Failed to load thumbnail {url}: {error}"))
		.ok()
}

/// Only sample Steam CDN artwork, never arbitrary URLs supplied in community content.
pub async fn community_tint(image: Option<&str>) -> Tint {
	let Some(url) = image.and_then(|src| worker::Url::parse(src).ok()) else {
		return Tint::default();
	};

	let host = url.host_str().unwrap_or_default();
	let steam_cdn = host.ends_with(".steamstatic.com") || host.ends_with(".steamusercontent.com");
	if url.scheme() != "https" || !steam_cdn {
		return Tint::default();
	}

	let thumbnail = try_get_thumbnail(url.as_str()).await;
	thumbnail.and_then(|image| image.tint).unwrap_or_default()
}
