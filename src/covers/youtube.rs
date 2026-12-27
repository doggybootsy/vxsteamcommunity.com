//! Sample the clean poster and cache its color and finished JPEG together.
use crate::{
	color::Tint,
	http, thumbnail,
	thumbnail::CacheStatus,
	video::{Video, youtube_id},
};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use serde_json::json;
use worker::{Cache, Context, Response, Result, Url, url::Position};

pub(super) const PREFIX: &str = "/@/youtube-cover/";
const TTL: u32 = 3600;
const TINT_HEADER: &str = "X-VX-Poster-Tint";
// Version both the crawler URL and our edge cache when the rendered mark changes.
const VERSION: &str = "8-50";

fn sampled_key(page: &Url, id: &str) -> String {
	let origin = &page[..Position::BeforePath];
	format!("{origin}{PREFIX}{id}/sampled?v={VERSION}")
}

pub fn url(page: &Url, id: &str, tint: Tint) -> String {
	let origin = &page[..Position::BeforePath];
	format!("{origin}{PREFIX}{id}/{:06x}.jpg?v={VERSION}", tint.rgb)
}

fn parse(path: &str) -> Option<(&str, Tint)> {
	let (id, hex) = path.strip_prefix(PREFIX)?.strip_suffix(".jpg")?.split_once('/')?;
	if !youtube_id(id) {
		return None;
	}
	Some((id, Tint::from_hex(hex)?))
}

// hqdefault sometimes wraps a 480 × 270 frame in a 480 × 360 JPEG.
// Require black bars on both sides and visible content at both boundaries.
fn unpad(image: RgbImage) -> RgbImage {
	if image.dimensions() != (480, 360) {
		return image;
	}
	let rows = |start: usize, end: usize| &image.as_raw()[start * 480 * 3..end * 480 * 3];
	// Leave a few rows of tolerance at each edge for JPEG compression.
	let black = |band: &[u8]| band.iter().all(|&v| v < 16);
	let visible = |band: &[u8]| band.iter().filter(|&&v| v > 32).count() > band.len() / 20;
	if black(rows(0, 40)) && black(rows(320, 360)) && visible(rows(45, 50)) && visible(rows(310, 315)) {
		return image::imageops::crop_imm(&image, 0, 45, 480, 270).to_image();
	}
	image
}

// Signed distance to the slightly bowed sides and rounded corners of the
// 24 × 17 YouTube mark. Negative distances are inside the shape.
fn badge_distance(x: f32, y: f32) -> f32 {
	let dx = x.abs() + 0.012 * y * y - 9.0;
	let dy = y.abs() + 0.005 * x * x - 5.5;
	(dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - 3.0
}

fn overlay(image: &mut RgbImage, tint: Tint) {
	let [_, r, g, b] = tint.rgb.to_be_bytes();
	// Mix the accent equally with the emoji background (#0f0f14).
	// Keep the full accent for the play triangle.
	let colors = [(r, 15.0), (g, 15.0), (b, 20.0)].map(|(channel, base)| {
		let accent = f32::from(channel);
		(accent, (base + accent) * 0.5)
	});
	let (cx, cy) = (image.width() as f32 / 2.0, image.height() as f32 / 2.0);
	// Keep the mark at 15% of the cover width, capped for wide images.
	let scale = (cx * 0.15 / 12.0).min(cy / 45.0);
	let coverage = |distance: f32| (0.5 - distance * scale).clamp(0.0, 1.0);
	let bounds =
		|center: f32, radius: f32| (center - radius * scale) as u32..(center + radius * scale).ceil() as u32;
	for py in bounds(cy, 8.5) {
		for px in bounds(cx, 12.0) {
			let x = (px as f32 + 0.5 - cx) / scale;
			let y = (py as f32 + 0.5 - cy) / scale;
			let badge = coverage(badge_distance(x, y));
			let play = coverage((-2.45 - x).max(0.5 * (x - 3.82) + 0.866 * y.abs()));
			let pixel = image.get_pixel_mut(px, py);
			for (channel, (accent, base)) in pixel.0.iter_mut().zip(colors) {
				let logo = base * (1.0 - play) + accent * play;
				*channel = (f32::from(*channel) * (1.0 - badge) + logo * badge).round() as u8;
			}
		}
	}
}

async fn decode(response: http::Response) -> Option<RgbImage> {
	let bytes = http::bytes_limited(response, 1024 * 1024).await.ok()?;
	let image = thumbnail::decode(&bytes, Some(ImageFormat::Jpeg), (1280, 960), 4 * 1024 * 1024)?;
	Some(unpad(image.into_rgb8()))
}

async fn download(id: &str) -> Option<RgbImage> {
	// Missing high-resolution covers can also return a 120 × 90 placeholder.
	// Both requests share the caller's deadline. Avoid retrying rate limits.
	match http::get(&Video::large_poster(id), json!({}), TTL).await {
		Ok(response) => {
			let image = decode(response).await?;
			if image.dimensions() != (120, 90) {
				return Some(image);
			}
		}
		Err(http::Error::Status(404 | 410)) => {}
		Err(_) => return None,
	}
	let response = http::get(&Video::poster(id), json!({}), TTL).await.ok()?;
	decode(response).await
}

// At exactly 2×, each output pixel is a quarter step from its nearest source
// pixel toward a neighbor. Blend 3:1 on both axes, holding just one row of
// intermediate values instead of a full floating-point image.
fn double_size(image: &RgbImage) -> RgbImage {
	fn source_pair(position: u32, size: u32) -> (u32, u32) {
		let nearest = position / 2;
		let neighbor = if position.is_multiple_of(2) {
			nearest.saturating_sub(1)
		} else {
			(nearest + 1).min(size - 1)
		};
		(nearest, neighbor)
	}

	let (width, height) = image.dimensions();
	let mut output = RgbImage::new(width * 2, height * 2);
	let mut line = vec![[0u16; 3]; width as usize];
	for (y, row) in output.rows_mut().enumerate() {
		let (near, far) = source_pair(y as u32, height);
		for (x, value) in line.iter_mut().enumerate() {
			let a = image[(x as u32, near)];
			let b = image[(x as u32, far)];
			*value = std::array::from_fn(|i| 3 * u16::from(a[i]) + u16::from(b[i]));
		}
		for (x, pixel) in row.enumerate() {
			let (near, far) = source_pair(x as u32, width);
			let a = line[near as usize];
			let b = line[far as usize];
			// Both passes contribute a factor of four. Round only once.
			*pixel = Rgb(std::array::from_fn(|i| ((3 * a[i] + b[i] + 8) / 16) as u8));
		}
	}
	output
}

fn compose(mut image: RgbImage, tint: Tint) -> Option<Vec<u8>> {
	// Give the vector mark a 2× drawing surface on lower-resolution covers.
	// Resizing after drawing would blur its edges along with the photo.
	if image.width() <= 480 && image.height() <= 360 {
		image = double_size(&image);
	}
	overlay(&mut image, tint);
	let mut jpeg = Vec::new();
	JpegEncoder::new_with_quality(&mut jpeg, 92).encode_image(&image).ok()?;
	Some(jpeg)
}

// Only a sampled poster can populate this internal entry. An explicit tint
// requested through the public image route never decides a future card's color.
async fn sampled(cache: &Cache, key: &str) -> Option<(Tint, Response)> {
	let hit = cache.get(key, false).await.ok()??;
	let hex = hit.headers().get(TINT_HEADER).ok()??;
	Some((Tint::from_hex(&hex)?, hit))
}

pub async fn prepare(page: &Url, id: &str) -> Option<(Tint, CacheStatus)> {
	let key = sampled_key(page, id);
	let cache = Cache::default();
	let lookup = async {
		if let Some((tint, _)) = sampled(&cache, &key).await {
			return Some((tint, None));
		}
		let image = DynamicImage::ImageRgb8(download(id).await?);
		let tint = thumbnail::sample_tint(&image)?;
		Some((tint, Some(image.into_rgb8())))
	};
	let (tint, image) = http::within(1000, lookup).await.ok()??;
	let status = if image.is_some() {
		CacheStatus::Miss
	} else {
		CacheStatus::Hit
	};
	if let Some(image) = image
		&& let Some(jpeg) = compose(image, tint)
	{
		let store = async {
			let response = Response::builder()
				.with_header("Content-Type", "image/jpeg")?
				.with_header("Cache-Control", &format!("public, max-age={TTL}"))?
				.with_header(TINT_HEADER, &format!("{:06x}", tint.rgb))?
				.fixed(jpeg);
			cache.put(key, response).await
		};
		// Allow an immediate image request to reuse our download, but keep
		// the sampled color even if this edge is slow or cannot cache it.
		let _ = http::within(150, store).await;
	}
	Some((tint, status))
}

pub(super) async fn serve(request: &Url, context: &Context) -> Result<Response> {
	let Some((id, tint)) = parse(request.path()) else {
		return Response::error("Invalid YouTube cover", 400);
	};
	let cache = Cache::default();
	let render = async {
		if let Some((accent, hit)) = sampled(&cache, &sampled_key(request, id)).await
			&& accent == tint
		{
			return Some(hit);
		}
		// Older cards, a different edge or an evicted entry can request a
		// specific tint even when the sampled cover is unavailable.
		let key = url(request, id, tint);
		if let Ok(Some(hit)) = cache.get(key.as_str(), false).await {
			return Some(hit);
		}
		let jpeg = compose(download(id).await?, tint)?;
		super::cached_image(jpeg, "image/jpeg", cache, key, context, TTL).ok()
	};
	if let Ok(Some(response)) = http::within(1800, render).await {
		return Ok(response);
	}
	Response::redirect_with_status(Url::parse(&Video::poster(id))?, 302)
}

#[cfg(test)]
mod tests {
	use super::*;
	use image::imageops;

	#[test]
	fn double_size_matches_bilinear_interpolation_at_every_pixel() {
		for (width, height) in [(1, 1), (1, 8), (19, 1), (37, 21), (480, 270)] {
			let frame =
				RgbImage::from_fn(width, height, |x, y| Rgb([(x * 53) as u8, (y * 91) as u8, (x * y) as u8]));
			let expected = imageops::resize(&frame, 2 * width, 2 * height, imageops::FilterType::Triangle);
			assert_eq!(double_size(&frame), expected);
		}
	}

	#[test]
	fn cover_urls_and_cache_keys_ignore_page_parameters() {
		let page = Url::parse("https://example.com/sharedfiles/filedetails/?id=12&source=chat").unwrap();
		let id = "Gray_Clip-1";
		let tint = Tint::from_hex("ff7075").unwrap();
		assert_eq!(url(&page, id, tint), "https://example.com/@/youtube-cover/Gray_Clip-1/ff7075.jpg?v=8-50");
		assert_eq!(sampled_key(&page, id), "https://example.com/@/youtube-cover/Gray_Clip-1/sampled?v=8-50");
	}

	#[test]
	fn play_mark_is_centered_and_uses_the_card_color() {
		let background = Rgb([245, 240, 230]);
		for (width, height) in [(1280, 720), (480, 270), (480, 360), (161, 91)] {
			let mut image = RgbImage::from_pixel(width, height, background);
			let (x, y) = (width / 2, height / 2);
			overlay(&mut image, Tint::from_hex("add961").unwrap());
			assert_eq!(image[(x, y)], Rgb([0xad, 0xd9, 0x61]));
			assert_eq!(image[(x - width / 24, y)], Rgb([94, 116, 59]));
			assert_eq!(image[(x + width / 24, y)], Rgb([94, 116, 59]));
			assert_eq!(image[(x, 0)], background);
			assert_eq!(image[(0, y)], background);
		}
	}

	#[test]
	fn youtube_shape_uses_a_brighter_tint_without_an_outer_tile() {
		let background = Rgb([245, 240, 230]);
		// At 1280 px the silhouette is 192 × 136, with the photo visible around it.
		for (hex, base) in [("ff7075", [135, 64, 69]), ("ffad42", [135, 94, 43]), ("fc54bc", [134, 50, 104])] {
			let mut image = RgbImage::from_pixel(1280, 720, background);
			let tint = Tint::from_hex(hex).unwrap();
			let [_, r, g, b] = tint.rgb.to_be_bytes();
			overlay(&mut image, tint);
			assert_eq!(image[(640, 360)], Rgb([r, g, b]));
			assert_eq!(image[(640, 293)], Rgb(base));
			assert_eq!(image[(545, 360)], Rgb(base));
			assert_eq!(image[(544, 292)], background);
			assert_eq!(image[(640, 291)], background);
			assert_eq!(image[(640, 428)], background);
		}
	}

	#[test]
	fn encoded_cover_keeps_the_triangle_bright_and_the_edge_sharp() {
		let tint = Tint::from_hex("fc54bc").unwrap();
		for (width, height, scale) in [(1280, 720, 1), (480, 270, 2)] {
			let image = RgbImage::from_pixel(width, height, Rgb([70; 3]));
			let jpeg = compose(image, tint).unwrap();
			let cover = image::load_from_memory(&jpeg).unwrap().into_rgb8();
			assert_eq!(cover.dimensions(), (width * scale, height * scale));
			let (cx, cy) = (cover.width() / 2, cover.height() / 2);
			for (value, expected) in cover[(cx, cy)].0.into_iter().zip([0xfc, 0x54, 0xbc]) {
				assert!(value.abs_diff(expected) < 8);
			}

			// The red channel rises from 134 to 252 at the triangle's vertical edge.
			let edge = cx - (2.45 * cover.width() as f32 / 160.0).round() as u32;
			assert!(cover[(edge - 2, cy)][0].abs_diff(134) < 22);
			assert!(cover[(edge + 1, cy)][0].abs_diff(252) < 22);
		}
	}

	#[test]
	fn trims_only_matching_youtube_letterbox_bars() {
		let mut poster = RgbImage::new(480, 360);
		assert_eq!(unpad(poster.clone()).dimensions(), (480, 360));
		let frame = RgbImage::from_pixel(480, 270, Rgb([125, 72, 116]));
		image::imageops::replace(&mut poster, &frame, 0, 45);
		assert_eq!(unpad(poster.clone()), frame);
		poster[(20, 340)] = Rgb([255; 3]);
		assert_eq!(unpad(poster).dimensions(), (480, 360));
	}
}
