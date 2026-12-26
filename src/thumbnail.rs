//! Bounded image decoding and color sampling for previews and generated artwork.
use crate::{
	color::{Tint, image_tint},
	http,
};
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader, Limits};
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

async fn read_image(response: http::Response) -> Option<DynamicImage> {
	let body = http::bytes_limited(response, MAX_DOWNLOAD).await.ok()?;
	decode(&body, None, (4096, 4096), MAX_DECODED_BYTES)
}

/// Workshop cards also need image dimensions and MIME type for Open Graph.
pub async fn fetch(url: String) -> Option<Thumbnail> {
	let response = http::image(&url, CACHE_SECONDS).await.ok()?;
	let content_type = response.headers().get("content-type").ok().flatten().map(|header| {
		let mime = header.split_once(';').map_or(header.as_str(), |(mime, _)| mime);
		mime.trim().to_owned()
	});

	let image = read_image(response).await?;
	Some(Thumbnail { url, width: image.width(), height: image.height(), content_type, tint: sample_tint(&image) })
}

pub async fn community_tint(image: Option<&str>) -> Tint {
	let Some(url) = image else { return Tint::default() };
	let Ok(response) = http::image(url, CACHE_SECONDS).await else { return Tint::default() };
	let Some(image) = read_image(response).await else { return Tint::default() };
	sample_tint(&image).unwrap_or_default()
}

#[cfg(test)]
mod tests {
	use super::*;
	use image::{Rgba, RgbaImage, imageops::FilterType};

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
