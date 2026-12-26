//! The Store's community JPEG flattens transparency. Steam's client icon
//! can contain an RGBA frame, which Discord can display as a PNG.
use crate::{http, thumbnail};
use futures_util::future::try_join;
use image::{ImageFormat, RgbaImage};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use worker::{Cache, Context, Response, Result, Url, url::Position};

pub(super) const PREFIX: &str = "/@/game-icons/";
const CDN: &str = "https://shared.fastly.steamstatic.com/community_assets/images/apps";
const TTL: u32 = 86400;

fn valid_hash(hash: &str) -> bool {
	hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn url(origin: &str, id: u32) -> String {
	format!("{origin}{PREFIX}{id}.png")
}

fn parse(path: &str) -> Option<u32> {
	super::app_id(path.strip_prefix(PREFIX)?.strip_suffix(".png")?)
}

pub(super) fn legacy_path(path: &str) -> Option<String> {
	let app = path.strip_prefix("/game-icons/")?.strip_suffix(".png")?;
	let id = match app.split_once('/') {
		Some((id, hash)) if valid_hash(hash) => id,
		Some(_) => return None,
		None => app,
	};
	let id = super::app_id(id)?;
	Some(format!("{PREFIX}{id}.png"))
}

async fn store_hash(id: u32, deadline: http::Deadline) -> std::result::Result<String, u16> {
	let items = deadline
		.run(super::store_items(&[id]))
		.await
		.map_err(|_| 504u16)?
		.ok_or(502u16)?;
	items
		.into_iter()
		.find(|item| item.id == id && item.success == Some(1))
		.and_then(|item| item.assets?.community_icon)
		.filter(|hash| valid_hash(hash))
		.ok_or(404)
}

// SteamCMD responses can include hundreds of KiB of launch and depot data.
// Deserialize only the hashes needed to verify and fetch the icon.
#[derive(Deserialize)]
struct SteamCmd {
	status: String,
	data: HashMap<String, App>,
}

#[derive(Deserialize)]
struct App {
	common: IconHashes,
}

#[derive(Deserialize)]
struct IconHashes {
	icon: String,
	clienticon: String,
}

async fn client_hashes(id: u32) -> Option<IconHashes> {
	let endpoint = format!("https://api.steamcmd.net/v1/info/{id}");
	let response = http::get(&endpoint, json!({}), 3600).await.ok()?;
	let body = http::bytes_limited(response, 512 * 1024).await.ok()?;
	let mut info: SteamCmd = serde_json::from_slice(&body).ok()?;
	if info.status != "success" {
		return None;
	}
	let hashes = info.data.remove(&id.to_string())?.common;
	(valid_hash(&hashes.icon) && valid_hash(&hashes.clienticon)).then_some(hashes)
}

async fn client_icon(id: u32, hash: &str) -> Option<RgbaImage> {
	let response = http::image(&format!("{CDN}/{id}/{hash}.ico"), TTL).await.ok()?;
	let mut bytes = http::bytes_limited(response, 1024 * 1024).await.ok()?;
	decode(&mut bytes)
}

fn decode(bytes: &mut [u8]) -> Option<RgbaImage> {
	if !bytes.starts_with(&[0, 0, 1, 0]) {
		return None;
	}
	let count = usize::from(u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?));
	if !(1..=64).contains(&count) {
		return None;
	}
	let entries = bytes.get(6..6 + count * 16)?.as_chunks::<16>().0;
	if let Some(icon) = decode_frame(bytes) {
		return Some(icon);
	}

	// Some games (e.g. CS2) include unsupported PNGs in the 256px slots
	// (zero width in ICO). Retry once with the largest smaller RGBA frame.
	if !entries.iter().any(|entry| entry[0] == 0) {
		return None;
	}
	let frame = *entries
		.iter()
		.filter(|entry| entry[0] >= 16 && entry[0] == entry[1] && entry[6..8] == [32, 0])
		.max_by_key(|entry| entry[0])?;
	// Offsets are absolute, so only the directory needs to change.
	bytes[4..6].copy_from_slice(&1u16.to_le_bytes());
	bytes[6..22].copy_from_slice(&frame);
	decode_frame(bytes)
}

fn decode_frame(bytes: &[u8]) -> Option<RgbaImage> {
	let image = thumbnail::decode(bytes, Some(ImageFormat::Ico), (256, 256), 1024 * 1024)?.into_rgba8();
	// Older games can ship only a 16px or 32px icon. Keep those at native
	// resolution, but skip empty frames with no visible pixels.
	(image.width() >= 16 && image.width() == image.height() && image.pixels().any(|p| p[3] > 0)).then_some(image)
}

pub(super) async fn serve(url: &Url, context: &Context) -> Result<Response> {
	let Some(id) = parse(url.path()) else {
		return Response::error("Invalid game icon", 400);
	};
	let deadline = http::Deadline::after(2400);
	let cache = Cache::default();
	let key = &url[..Position::AfterPath];
	if let Ok(Ok(Some(hit))) = deadline.run(cache.get(key, false)).await {
		return Ok(hit);
	}

	// Start both lookups together. Cancel the optional lookup immediately if
	// Steam can't verify an icon. Only trust an ICO when both hashes agree.
	let client = async { Ok(deadline.run(client_hashes(id)).await.ok().flatten()) };
	let (hash, hashes) = match try_join(store_hash(id, deadline), client).await {
		Ok(pair) => pair,
		Err(404) => return Response::error("No game icon available", 404),
		Err(status) => return Response::error("Steam Store unavailable", status),
	};
	if let Some(hashes) = hashes
		&& hashes.icon == hash
		&& let Ok(Some(icon)) = deadline.run(client_icon(id, &hashes.clienticon)).await
		&& let Ok(png) = super::cached_png(icon, cache, key.to_owned(), context, TTL)
	{
		return Ok(png);
	}
	// Steam may only publish the standard community image for older games.
	Response::redirect_with_status(Url::parse(&format!("{CDN}/{id}/{hash}.jpg"))?, 302)
}
