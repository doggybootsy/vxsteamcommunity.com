//! The Store's community JPEG flattens transparency. Steam's client icon
//! can contain an RGBA frame, which Discord can display as a PNG.
use crate::http;
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use serde_json::{Value, json};
use std::io::Cursor;
use worker::{Cache, Context, Response, Result, Url};

const CDN: &str = "https://shared.fastly.steamstatic.com/community_assets/images/apps";
const TTL: u32 = 86400;

fn valid_hash(hash: &str) -> bool {
	hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

pub async fn url(page: &str, id: u32) -> Option<String> {
	let items = super::store_items(&[id]).await?;
	let item = items.iter().find(|item| item.id == id && item.success == Some(1))?;
	let hash = item.assets.as_ref()?.community_icon.as_deref()?;
	let origin = Url::parse(page).ok()?.origin().ascii_serialization();
	valid_hash(hash).then(|| format!("{origin}/game-icons/{id}/{hash}.png"))
}

fn parse(path: &str) -> Option<(u32, &str)> {
	let (app, hash) = path
		.strip_prefix("/game-icons/")?
		.strip_suffix(".png")?
		.split_once('/')?;
	let id = app.parse::<u32>().ok()?;
	(id != 0 && id.to_string() == app && valid_hash(hash)).then_some((id, hash))
}

async fn client_icon(id: u32, community: &str) -> Option<RgbaImage> {
	// The public app-info mirror only receives an app ID. Bind the result to
	// Steam's community hash and construct the image URL on Steam's CDN.
	let endpoint = format!("https://api.steamcmd.net/v1/info/{id}");
	let response = http::get(&endpoint, json!({}), 3600).await.ok()?;
	let body = http::bytes_limited(response, 512 * 1024).await.ok()?;
	let info: Value = serde_json::from_slice(&body).ok()?;
	let game = &info["data"][id.to_string()];
	let common = &game["common"];
	if info["status"] != "success" || common["icon"] != community {
		return None;
	}
	let hash = common["clienticon"].as_str().filter(|hash| valid_hash(hash))?;
	let response = http::image(&format!("{CDN}/{id}/{hash}.ico"), TTL).await.ok()?;
	let bytes = http::bytes_limited(response, 1024 * 1024).await.ok()?;
	decode(&bytes)
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
	if !bytes.starts_with(&[0, 0, 1, 0]) {
		return None;
	}
	let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Ico);
	let mut limits = Limits::default();
	limits.max_image_width = Some(256);
	limits.max_image_height = Some(256);
	limits.max_alloc = Some(1024 * 1024);
	reader.limits(limits);
	let image = reader.decode().ok()?.into_rgba8();
	// Older games can ship only a 16px or 32px icon. Keep those at native
	// resolution, but skip empty frames with no visible pixels.
	(image.width() >= 16 && image.width() == image.height() && image.pixels().any(|p| p[3] > 0)).then_some(image)
}

pub async fn serve(url: &Url, context: &Context) -> Result<Response> {
	let Some((id, hash)) = parse(url.path()) else {
		return Response::error("Invalid game icon", 400);
	};
	let cache = Cache::default();
	let key = format!("{}{}", url.origin().ascii_serialization(), url.path());
	let load = async {
		if let Ok(Some(hit)) = cache.get(key.as_str(), false).await {
			return Some(hit);
		}
		let icon = client_icon(id, hash).await?;
		super::cached_png(icon, cache, key, context, TTL).ok()
	};
	// Leave time for the crawler to follow the fallback on a cold cache.
	if let Ok(Some(icon)) = http::within(2400, load).await {
		return Ok(icon);
	}
	// Steam may only publish the standard community image for older games.
	Response::redirect_with_status(Url::parse(&format!("{CDN}/{id}/{hash}.jpg"))?, 302)
}
