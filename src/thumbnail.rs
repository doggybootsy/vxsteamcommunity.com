//! Bounded image decoding and color sampling for previews and generated artwork.
use crate::{
	color::{Tint, image_tint},
	http,
};
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader, Limits};
use std::{cell::RefCell, collections::VecDeque, io::Cursor};
use worker::Date;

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

#[derive(Clone, Copy, Default)]
pub enum CacheStatus {
	Hit,
	Miss,
	#[default]
	Bypass,
}

impl CacheStatus {
	pub fn label(self) -> &'static str {
		match self {
			Self::Hit => "hit",
			Self::Miss => "miss",
			Self::Bypass => "bypass",
		}
	}
}

#[derive(Clone)]
pub struct Thumbnail {
	pub width: u32,
	pub height: u32,
	pub content_type: Option<String>,
	pub tint: Option<Tint>,
	pub cache: CacheStatus,
}

// A warm isolate can reuse the result of a decode. Store only metadata for
// public CDN images. The page's normal visibility checks still run every time.
const MAX_ENTRIES: usize = 64;
const MAX_AGE_SECONDS: u64 = 300;

struct CachedImage {
	url: String,
	expires: u64,
	thumbnail: Thumbnail,
}

thread_local! {
	static IMAGES: RefCell<VecDeque<CachedImage>> = const { RefCell::new(VecDeque::new()) };
}

fn cached(url: &str, now: u64) -> Option<Thumbnail> {
	IMAGES.with_borrow_mut(|images| {
		images.retain(|entry| entry.expires > now);
		let hit = images.iter().find(|entry| entry.url == url)?;
		Some(Thumbnail { cache: CacheStatus::Hit, ..hit.thumbnail.clone() })
	})
}

fn remember(url: &str, thumbnail: &Thumbnail, expires: u64) {
	IMAGES.with_borrow_mut(|images| {
		// Another request may have populated this key during the download.
		images.retain(|entry| entry.url != url);
		if images.len() == MAX_ENTRIES {
			images.pop_front();
		}
		images.push_back(CachedImage { url: url.to_owned(), expires, thumbnail: thumbnail.clone() });
	});
}

fn cache_expiry(response: &http::Response) -> Option<u64> {
	let headers = response.headers();
	let policy = headers.get("cache-control").ok()??.to_ascii_lowercase();
	let mut public = false;
	let mut ttl = None;
	for part in policy.split(',').map(str::trim) {
		let (name, value) = part.split_once('=').unwrap_or((part, ""));
		match name.trim() {
			"private" | "no-cache" | "no-store" => return None,
			"public" | "immutable" => public = true,
			"max-age" | "s-maxage" => {
				let seconds = value.trim().parse::<u64>().ok()?;
				ttl = Some(seconds.min(ttl.unwrap_or(u64::MAX)));
			}
			_ => {}
		}
	}
	if !public || response.status_code() != 200 || headers.has("set-cookie").ok()? {
		return None;
	}
	if let Some(vary) = headers.get("vary").ok()?
		&& !vary.trim().eq_ignore_ascii_case("accept-encoding")
	{
		return None;
	}
	let age = headers.get("age").ok()?.as_deref().unwrap_or("0").parse().ok()?;
	let remaining = ttl?.saturating_sub(age);
	(remaining > 0).then(|| Date::now().as_millis() + remaining.min(MAX_AGE_SECONDS) * 1000)
}

/// Decode all media from borrowed bytes so Wasm only needs one set of codecs.
/// Callers that expect a particular format (ICO or JPEG) must reject others.
pub fn decode(
	bytes: &[u8],
	format: Option<ImageFormat>,
	max_size: (u32, u32),
	max_bytes: u64,
) -> Option<DynamicImage> {
	let format = format.or_else(|| image::guess_format(bytes).ok())?;
	let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
	let mut limits = Limits::default();
	limits.max_image_width = Some(max_size.0);
	limits.max_image_height = Some(max_size.1);
	limits.max_alloc = Some(max_bytes);
	reader.limits(limits);
	reader.decode().ok()
}

// Read the centers of a 100 × 100 grid directly. A nearest-neighbor resize
// otherwise allocates a full-width floating-point buffer for these same pixels.
fn sample_positions(size: u32) -> [u32; 100] {
	let step = size as f32 / 100.0;
	std::array::from_fn(|i| ((i as f32 + 0.5) * step) as u32)
}

pub fn sample_tint(image: &DynamicImage) -> Option<Tint> {
	if image.width() == 0 || image.height() == 0 {
		return None;
	}
	let xs = sample_positions(image.width());
	let ys = sample_positions(image.height());
	let pixels = ys
		.into_iter()
		.flat_map(|y| xs.iter().map(move |&x| image.get_pixel(x, y).0));
	image_tint(pixels)
}

pub async fn fetch(url: Option<&str>) -> Option<Thumbnail> {
	let url = url?;
	// Exact keys only. Never retain signed queries, fragments or oversized URLs.
	let allow_cache = url.len() <= 512 && !url.contains(['?', '#']);
	if allow_cache && let Some(hit) = cached(url, Date::now().as_millis()) {
		return Some(hit);
	}

	// http::image validates the initial Steam CDN URL and every redirect.
	let response = http::image(url, CACHE_SECONDS).await.ok()?;
	let expires = if allow_cache { cache_expiry(&response) } else { None };
	let content_type = response.headers().get("content-type").ok().flatten().map(|header| {
		let mime = header.split_once(';').map_or(header.as_str(), |(mime, _)| mime);
		mime.trim().to_owned()
	});

	let body = http::bytes_limited(response, MAX_DOWNLOAD).await.ok()?;
	let image = decode(&body, None, (4096, 4096), MAX_DECODED_BYTES)?;
	let mut thumbnail = Thumbnail {
		width: image.width(),
		height: image.height(),
		content_type,
		tint: sample_tint(&image),
		cache: CacheStatus::Bypass,
	};
	if let Some(expires) = expires
		&& thumbnail.tint.is_some()
		&& thumbnail
			.content_type
			.as_deref()
			.is_some_and(|mime| mime.starts_with("image/") && mime.len() <= 64)
	{
		thumbnail.cache = CacheStatus::Miss;
		remember(url, &thumbnail, expires);
	}
	Some(thumbnail)
}

pub async fn community_tint(image: Option<&str>) -> (Option<Tint>, CacheStatus) {
	let Some(image) = fetch(image).await else { return Default::default() };
	(image.tint, image.cache)
}

#[cfg(test)]
mod tests {
	use super::*;
	use image::{Rgba, RgbaImage, imageops::FilterType};

	#[test]
	fn metadata_cache_evicts_the_oldest_entry_and_expires_hits() {
		let thumbnail = Thumbnail {
			width: 3,
			height: 2,
			content_type: Some("image/png".to_owned()),
			tint: Some(Tint::default()),
			cache: CacheStatus::Miss,
		};
		for id in 0..=MAX_ENTRIES {
			remember(&id.to_string(), &thumbnail, 100);
		}
		assert!(cached("0", 99).is_none());
		assert!(cached("1", 99).is_some());
		assert!(cached("1", 100).is_none());
	}

	#[test]
	fn decoding_enforces_the_expected_format_and_size() {
		let mut bytes = Cursor::new(Vec::new());
		RgbaImage::new(3, 2).write_to(&mut bytes, ImageFormat::Png).unwrap();
		let png = bytes.into_inner();
		assert!(decode(&png, None, (3, 2), MAX_DECODED_BYTES).is_some());
		assert!(decode(&png, None, (2, 2), MAX_DECODED_BYTES).is_none());
		assert!(decode(&png, Some(ImageFormat::Jpeg), (3, 2), MAX_DECODED_BYTES).is_none());
	}

	#[test]
	fn tint_samples_match_nearest_neighbor_resizing() {
		for (width, height) in [(1, 1), (32, 67), (100, 100), (1280, 720), (4096, 13)] {
			let pixels = RgbaImage::from_fn(width, height, |x, y| Rgba([x as u8, y as u8, (x + y) as u8, 255]));
			let image = DynamicImage::ImageRgba8(pixels);
			let resized = image.resize_exact(100, 100, FilterType::Nearest).into_rgba8();
			let expected = image_tint(resized.pixels().map(|pixel| pixel.0));
			assert_eq!(sample_tint(&image), expected, "{width} × {height}");
		}
	}
}
