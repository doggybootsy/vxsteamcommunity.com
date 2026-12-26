//! Generated images live under /@/. Profile activity grids share Steam's
//! asset catalog with game icons. YouTube posters use a separate source.
pub mod icon;
pub mod youtube;

use crate::{http, profile::Game, steam, thumbnail::decode};
use futures_util::{StreamExt, stream};
use image::{
	ImageEncoder, RgbaImage,
	codecs::png::{CompressionType, FilterType, PngEncoder},
};
use serde::Deserialize;
use serde_json::json;
use std::fmt::Write;
use worker::{Cache, Context, Response, Result, Url, url::Position};

const PREFIX: &str = "/@/covers/";
pub(crate) const MAX_GAMES: usize = 9;
// Leave 300 ms of the route's three seconds to compose and encode the PNG.
const DOWNLOAD_MS: u64 = 2_700;
const SIZE: u32 = 204;
const GAP: u32 = 6;

pub async fn serve(url: &Url, context: &Context) -> Result<Response> {
	let path = url.path();
	if path.starts_with(icon::PREFIX) {
		return icon::serve(url, context).await;
	}
	if path.starts_with(youtube::PREFIX) {
		return youtube::serve(url, context).await;
	}
	if path.starts_with(PREFIX) {
		return match http::within(3_000, serve_grid(url, context)).await {
			Ok(response) => response,
			Err(_) => Response::error("Steam artwork unavailable", 504),
		};
	}
	Response::error("Route not found or not supported anymore", 404)
}

pub fn legacy_path(path: &str) -> Option<String> {
	if let Some(list) = path.strip_prefix("/covers/") {
		let destination = format!("{PREFIX}{list}");
		parse_ids(&destination)?;
		return Some(destination);
	}
	icon::legacy_path(path)
}

pub fn thumbnail(origin: &str, games: &[Game]) -> Option<String> {
	let mut ids = Vec::with_capacity(MAX_GAMES);
	for game in games {
		if !ids.contains(&game.appid) {
			ids.push(game.appid);
		}
		if ids.len() == MAX_GAMES {
			break;
		}
	}

	let (first, rest) = ids.split_first()?;
	let mut url = format!("{origin}{PREFIX}{first}");
	for id in rest {
		write!(url, ",{id}").unwrap();
	}
	url.push_str(".png");
	Some(url)
}

fn app_id(token: &str) -> Option<u32> {
	// Use a single spelling per app in the cache. Rust also accepts +1 and 01.
	if token.starts_with(['+', '0']) {
		return None;
	}
	token.parse().ok()
}

fn parse_ids(path: &str) -> Option<Vec<u32>> {
	let list = path.strip_prefix(PREFIX)?.strip_suffix(".png")?;
	let mut ids = Vec::with_capacity(MAX_GAMES);

	for token in list.split(',') {
		let id = app_id(token)?;
		if ids.contains(&id) || ids.len() == MAX_GAMES {
			return None;
		}

		ids.push(id);
	}

	Some(ids)
}

#[derive(Deserialize)]
struct StoreResponse {
	store_items: Vec<StoreItem>,
}

#[derive(Deserialize)]
struct StoreItem {
	id: u32,
	success: Option<u32>,
	assets: Option<Assets>,
}

#[derive(Deserialize)]
struct Assets {
	community_icon: Option<String>,
	asset_url_format: Option<String>,
	library_capsule: Option<String>,
	header: Option<String>,
}

impl Assets {
	fn cover_url(&self) -> Option<String> {
		let capsule = self.library_capsule.as_deref().filter(|name| !name.is_empty());
		let filename = capsule.or(self.header.as_deref())?;
		let path = self.asset_url_format.as_ref()?.replace("${FILENAME}", filename);

		Some(format!("https://shared.fastly.steamstatic.com/store_item_assets/{path}"))
	}
}

async fn store_items(ids: &[u32]) -> Option<Vec<StoreItem>> {
	let apps: Vec<_> = ids.iter().map(|id| json!({"appid": id})).collect();
	let input = json!({
		"ids": apps,
		"context": { "language": "english", "country_code": "US" },
		"data_request": { "include_assets": true }
	})
	.to_string();

	let data: StoreResponse = steam::request("IStoreBrowseService/GetItems/v1", &[("input_json", &input)], 3600)
		.await
		.ok()?;
	Some(data.store_items)
}

async fn cover_urls(ids: &[u32]) -> Option<Vec<String>> {
	let items = store_items(ids).await?;
	// Steam can return items out of order or omit unavailable games.
	let urls = ids.iter().filter_map(|id| {
		let item = items.iter().find(|item| item.id == *id)?;
		item.assets.as_ref()?.cover_url()
	});

	Some(urls.collect())
}

async fn load_tile(url: String) -> Option<RgbaImage> {
	let response = http::image(&url, 86400).await.ok()?;
	let bytes = http::bytes_limited(response, 1024 * 1024).await.ok()?;

	// Keep only small tiles between downloads, even for a nine-game profile.
	let image = decode(&bytes, None, (2048, 2048), 24 * 1024 * 1024)?;
	let tile = image.thumbnail(SIZE, SIZE * 3 / 2);
	Some(tile.into_rgba8())
}

// Titles tend to be high-contrast lettering near either edge of a portrait cover.
// Keep the busier edge in frame when cropping to a square.
fn crop_top(image: &RgbaImage, excess: u32) -> u32 {
	if excess < 10 {
		return excess / 2;
	}

	let band_height = excess * 2 / 3;
	let contrast = |start| {
		let mut score = 0u32;
		for y in start..start + band_height {
			for x in (2..image.width()).step_by(2) {
				let a = image.get_pixel(x - 2, y);
				let b = image.get_pixel(x, y);
				let delta = (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum::<u32>() / 3;
				score += delta * delta;
			}
		}
		score
	};

	let top = contrast(0);
	let bottom = contrast(image.height() - band_height);

	if top > bottom + bottom / 4 {
		excess / 6
	} else if bottom > top + top / 4 {
		excess - excess / 10
	} else {
		excess / 2
	}
}

fn draw_tile(grid: &mut RgbaImage, image: &RgbaImage, left: u32, top: u32, width: u32, height: u32) {
	let (w, h) = image.dimensions();
	let crop_w = w.min((h * width / height).max(1));
	let crop_h = h.min((w * height / width).max(1));
	let crop_x = (w - crop_w) / 2;
	let crop_y = crop_top(image, h - crop_h);

	let crop = image::imageops::crop_imm(image, crop_x, crop_y, crop_w, crop_h);
	let tile = image::imageops::thumbnail(&*crop, width, height);

	let radius = width / 8;
	for (x, y, pixel) in tile.enumerate_pixels() {
		let dx = radius.saturating_sub(x.min(width - x - 1));
		let dy = radius.saturating_sub(y.min(height - y - 1));
		if dx * dx + dy * dy <= radius * radius {
			grid.put_pixel(left + x, top + y, *pixel);
		}
	}
}

fn compose(tiles: &[RgbaImage]) -> Option<RgbaImage> {
	let count = tiles.len() as u32;
	let cols = match count {
		1 => 1,
		2..=4 => 2,
		5..=9 => 3,
		_ => return None,
	};

	let rows = count.div_ceil(cols);
	let width = (SIZE + GAP) / cols - GAP;
	let height = ((SIZE + GAP) / rows - GAP).min(width * 3 / 2);

	let mut grid = RgbaImage::new(SIZE, SIZE);

	for (i, image) in tiles.iter().enumerate() {
		let row = i as u32 / cols;
		let col = i as u32 % cols;
		let in_row = cols.min(count - row * cols);

		let left = (SIZE + GAP - in_row * (width + GAP)) / 2 + col * (width + GAP);
		let top = (SIZE + GAP - rows * (height + GAP)) / 2 + row * (height + GAP);

		draw_tile(&mut grid, image, left, top, width, height);
	}

	Some(grid)
}

async fn serve_grid(url: &Url, context: &Context) -> Result<Response> {
	let Some(ids) = parse_ids(url.path()) else {
		return Response::error("Invalid cover IDs", 400);
	};

	let key = &url[..Position::AfterPath];
	let cache = Cache::default();
	let mut slots = Vec::new();
	let collect = async {
		if let Ok(Some(hit)) = cache.get(key, false).await {
			return Some(Ok(hit));
		}
		let Some(urls) = cover_urls(&ids).await else {
			return Some(Response::error("Steam artwork unavailable", 502));
		};

		// Retain finished tiles in activity order even if an earlier image stalls.
		slots.resize_with(urls.len(), || None);
		let mut downloads = stream::iter(urls.into_iter().enumerate())
			.map(|(index, url)| async move { (index, load_tile(url).await) })
			.buffer_unordered(4);
		while let Some((index, tile)) = downloads.next().await {
			slots[index] = tile;
		}
		None
	};

	match http::within(DOWNLOAD_MS, collect).await {
		Ok(Some(response)) => return response,
		Err(_) if slots.iter().all(Option::is_none) => return Response::error("Steam artwork unavailable", 504),
		_ => {}
	}
	let tiles: Vec<_> = slots.into_iter().flatten().collect();

	let Some(grid) = compose(&tiles) else {
		return Response::error("No artwork available", 404);
	};

	let ttl = if tiles.len() == ids.len() { 86400 } else { 300 };
	cached_png(grid, cache, key.to_owned(), context, ttl)
}

fn cached_png(image: RgbaImage, cache: Cache, key: String, context: &Context, ttl: u32) -> Result<Response> {
	let mut bytes = Vec::new();
	// A fixed filter skips the adaptive encoder's trials on every row.
	PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::Paeth)
		.write_image(&image, image.width(), image.height(), image::ExtendedColorType::Rgba8)
		.map_err(|err| worker::Error::RustError(err.to_string()))?;
	cached_image(bytes, "image/png", cache, key, context, ttl)
}

fn cached_image(
	bytes: Vec<u8>,
	mime: &str,
	cache: Cache,
	key: String,
	context: &Context,
	ttl: u32,
) -> Result<Response> {
	let mut response = Response::builder()
		.with_header("Content-Type", mime)?
		.with_header("Cache-Control", &format!("public, max-age={ttl}"))?
		.fixed(bytes);

	if let Ok(copy) = response.cloned() {
		context.wait_until(async move {
			let _ = cache.put(key, copy).await;
		});
	}

	Ok(response)
}

#[cfg(test)]
mod tests {
	use super::*;
	use image::Rgba;

	#[test]
	fn cover_keys_require_canonical_distinct_app_ids() {
		assert_eq!(parse_ids("/@/covers/1,730.png"), Some(vec![1, 730]));
		for list in ["", "0", "+1", "1,02", "1,1", "4294967296", "1,2,3,4,5,6,7,8,9,10"] {
			assert!(parse_ids(&format!("{PREFIX}{list}.png")).is_none(), "{list}");
		}
	}

	#[test]
	fn grids_preserve_order_and_center_partial_rows() {
		let tiles: Vec<_> = (1..=9)
			.map(|id| RgbaImage::from_pixel(40, 60, Rgba([id * 20, 0, 0, 255])))
			.collect();
		assert!(compose(&[]).is_none());
		for n in 1..=9 {
			let grid = compose(&tiles[..n]).unwrap();
			assert_eq!(grid.dimensions(), (204, 204));
			assert_eq!(grid.get_pixel(0, 0)[3], 0);
			let cols = match n {
				1 => 1,
				2..=4 => 2,
				_ => 3,
			};
			let rows = n.div_ceil(cols);
			for (i, tile) in tiles.iter().enumerate().take(n) {
				let row = i / cols;
				let len = (n - row * cols).min(cols);
				let x = 102 + (2 * (i % cols) + 1) * 105 / cols - len * 105 / cols;
				let y = (2 * row + 1) * 102 / rows;
				assert_eq!(grid.get_pixel(x as u32, y as u32), tile.get_pixel(0, 0));
			}
			if cols > 1 {
				assert_eq!(grid.get_pixel(210 / cols as u32 - 3, 50)[3], 0);
			}
		}
	}

	#[test]
	fn square_crop_prefers_the_edge_with_lettering() {
		let mut cover = RgbaImage::new(100, 150);
		assert_eq!(crop_top(&cover, 50), 25);
		for x in (0..100).step_by(4) {
			for y in 10..25 {
				cover.put_pixel(x, y, Rgba([255; 4]));
			}
		}
		assert!(crop_top(&cover, 50) < 10);
		assert!(crop_top(&image::imageops::flip_vertical(&cover), 50) > 40);
	}
}
