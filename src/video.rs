//! Resolve media only from the verified public Steam file, never from the
//! incoming query string, description, or a user-supplied player URL.
use crate::{http, steam::WorkshopItem, thumbnail::MAX_MEDIA_URL_LENGTH};
use worker::Url;

pub enum Video {
	Direct { url: String, mime: &'static str },
	YouTube { id: String },
}

pub(crate) fn youtube_id(id: &str) -> bool {
	id.len() == 11
		&& id
			.bytes()
			.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn poster_id(url: &str) -> Option<&str> {
	let path = url
		.strip_prefix("https://img.youtube.com/vi/")
		.or_else(|| url.strip_prefix("https://i.ytimg.com/vi/"))?;
	let (id, _) = path.split_once('/')?;
	youtube_id(id).then_some(id)
}

fn direct(url: &str) -> Option<Video> {
	if url.chars().count() > MAX_MEDIA_URL_LENGTH {
		return None;
	}
	let parsed = Url::parse(url).ok()?;
	if !http::cdn(&parsed) {
		return None;
	}
	let (_, extension) = parsed.path().rsplit_once('.')?;
	let mime = if extension.eq_ignore_ascii_case("mp4") {
		"video/mp4"
	} else if extension.eq_ignore_ascii_case("webm") {
		"video/webm"
	} else if extension.eq_ignore_ascii_case("mov") {
		"video/quicktime"
	} else {
		return None;
	};
	Some(Video::Direct { url: url.to_owned(), mime })
}

impl Video {
	pub fn from_item(item: &WorkshopItem) -> Option<Self> {
		if !matches!(item.file_type, 4 | 14) {
			return None;
		}
		if let Some(video) = item.file_url.iter().chain(item.url.iter()).find_map(|url| direct(url)) {
			return Some(video);
		}
		let id = item
			.youtubevideoid
			.as_deref()
			.filter(|id| youtube_id(id))
			.or_else(|| poster_id(&item.preview_url))?;
		Some(Self::YouTube { id: id.to_owned() })
	}

	pub fn poster(id: &str) -> String {
		format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")
	}

	pub fn large_poster(id: &str) -> String {
		format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg")
	}

	pub fn watch(id: &str) -> String {
		format!("https://www.youtube.com/watch?v={id}")
	}
}
