//! Fetch the public file first. Only then may we look up the creator and artwork.
pub mod card;

use crate::{
	color::{Tint, fallback_tint},
	covers, http,
	steam::{self, Player, WorkshopItem},
	thumbnail::{self, CacheStatus, Thumbnail, original_workshop_image, workshop_image},
	video::Video,
};
use futures_util::future::{join_all, join3};
use worker::Url;

pub const MAX_GALLERY_ITEMS: usize = 4;
const GALLERY_SIZE: (u32, u32) = (1280, 720);
const GIF_CACHE_SECONDS: u32 = 30 * 60;

pub struct File<'a> {
	pub id: &'a str,
	pub item: WorkshopItem,
	pub creator: Player,
	pub video: Option<Video>,
	pub artwork: Artwork,
	pub gallery: Vec<GalleryImage>,
}

impl File<'_> {
	/// Artwork, screenshots and videos use the primary image as the main
	/// content. Regular Workshop cards use it as a thumbnail.
	pub fn is_visual(&self) -> bool {
		is_artwork_or_screenshot(&self.item) || self.video.is_some()
	}
}

pub async fn fetch<'a>(id: &'a str, key: &str, url: &Url, json: bool) -> Result<File<'a>, steam::Error> {
	let item = steam::get_workshop_item(id, key).await?;
	let video = Video::from_item(&item);
	let creator = steam::creator(&item.creator, key);
	let artwork = preview(&item, id, url, video.as_ref());
	let (creator, artwork, gallery) = join3(creator, artwork, gallery(&item, json)).await;
	Ok(File { id, item, creator, video, artwork, gallery })
}

pub struct Artwork {
	pub primary: Option<String>,
	pub thumbnail: Option<Thumbnail>,
	pub tint: Tint,
	pub cache: CacheStatus,
}

async fn preview(item: &WorkshopItem, item_id: &str, page: &Url, video: Option<&Video>) -> Artwork {
	if let Some(Video::YouTube { id }) = video
		&& let Some((tint, cache)) = covers::youtube::prepare(page, id).await
	{
		let primary = Some(covers::youtube::url(page, id, tint));
		return Artwork { primary, thumbnail: None, tint, cache };
	}

	// Keep the original URL even if decoding fails. For YouTube the Steam
	// preview supplies only a fallback color, never the cover URL.
	let mut primary = preview_url(item);
	let thumbnail = thumbnail::fetch(primary.as_deref()).await;
	let cache = thumbnail.as_ref().map(|image| image.cache).unwrap_or_default();
	let sampled = thumbnail.as_ref().and_then(|image| image.tint);
	let tint = if let Some(Video::YouTube { id }) = video {
		let tint = sampled.unwrap_or_default();
		primary = Some(covers::youtube::url(page, id, tint));
		tint
	} else {
		sampled.unwrap_or_else(|| fallback_tint(&item.creator, item_id))
	};
	Artwork { primary, thumbnail, tint, cache }
}

pub struct GalleryImage {
	pub url: String,
	pub width: u32,
	pub height: u32,
	pub content_type: &'static str,
}

fn parse_gif_size(header: &[u8]) -> Option<(u32, u32)> {
	let size = header.strip_prefix(b"GIF8")?.get(2..6)?;
	let read = |low: u8, high: u8| u32::from(u16::from_le_bytes([low, high]));

	Some((read(size[0], size[1]), read(size[2], size[3])))
}

/// Reads the size out of the gif's header, so the whole file doesn't need to be downloaded
async fn get_gif_size(url: &str) -> Option<(u32, u32)> {
	let header = http::gif_header(url, GIF_CACHE_SECONDS).await.ok()?;
	parse_gif_size(&header)
}

fn is_artwork_or_screenshot(item: &WorkshopItem) -> bool {
	matches!(item.file_type, 3 | 5)
}

/// For artwork and screenshots the preview is the main content. Use a
/// single original image, falling back to the first trusted gallery image.
fn preview_url(item: &WorkshopItem) -> Option<String> {
	if !is_artwork_or_screenshot(item) {
		return workshop_image(&item.preview_url, None);
	}
	original_workshop_image(&item.preview_url).or_else(|| {
		item.previews
			.iter()
			.filter(|p| p.preview_type == 0)
			.filter_map(|p| Some((p.sortorder, original_workshop_image(p.url.as_deref()?)?)))
			.min_by_key(|(sort, _)| *sort)
			.map(|(_, url)| url)
	})
}

async fn gallery(item: &WorkshopItem, json: bool) -> Vec<GalleryImage> {
	if is_artwork_or_screenshot(item) {
		return Vec::new();
	}

	let mut previews: Vec<_> = item
		.previews
		.iter()
		.filter(|preview| preview.preview_type == 0)
		.collect();
	previews.sort_by_key(|preview| preview.sortorder);
	let images = previews
		.into_iter()
		.filter_map(|preview| Some((preview, workshop_image(preview.url.as_deref()?, Some(GALLERY_SIZE))?)))
		.take(MAX_GALLERY_ITEMS)
		.map(async |(preview, url)| {
			// Only Open Graph needs the GIF dimensions. Discord uses the URL alone.
			let extension = preview.filename.as_deref().and_then(|name| name.rsplit_once('.'));
			let is_gif = !json && extension.is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("gif"));

			let (size, content_type) = if is_gif {
				(get_gif_size(&url).await.unwrap_or(GALLERY_SIZE), "image/gif")
			} else {
				(GALLERY_SIZE, "image/jpeg")
			};

			let (width, height) = size;
			GalleryImage { url, width, height, content_type }
		});

	join_all(images).await
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reads_gif_sizes() {
		assert_eq!(parse_gif_size(b"GIF89a\x40\x01\xF0\x00"), Some((320, 240)));
		assert_eq!(parse_gif_size(b"GIF89a\x40"), None);
		assert_eq!(parse_gif_size(b"\x89PNG\r\n\x1a\n\0\0"), None);
	}
}
