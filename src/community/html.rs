//! Public Community lists with no equivalent author or file history Web API.
use super::CACHE_SECONDS;
use crate::{http, text::html_text};
use scraper::{ElementRef, Html, Selector};
use serde_json::json;

const MAX_DOCUMENT: usize = 1024 * 1024;

pub(super) fn selector(css: &str) -> Selector {
	Selector::parse(css).expect("static Steam selector")
}

pub(super) fn first<'a>(root: ElementRef<'a>, css: &str) -> Option<ElementRef<'a>> {
	root.select(&selector(css)).next()
}

pub(super) fn count(document: &Html) -> Option<u64> {
	let info = first(document.root_element(), ".workshopBrowsePagingInfo")?;
	html_text(info)
		.split_once(" of ")?
		.1
		.split_whitespace()
		.next()?
		.replace(',', "")
		.parse()
		.ok()
}

pub(super) enum Page {
	Public(Html),
	Missing,
	Unavailable,
}

pub(super) async fn fetch(path: &str) -> Page {
	let url = format!("https://steamcommunity.com/{path}");
	let Ok(response) = http::send(&url, json!({"Accept": "text/html"}), CACHE_SECONDS).await else {
		return Page::Unavailable;
	};
	match response.status_code() {
		401 | 403 | 404 | 410 => return Page::Missing,
		200 => {}
		_ => return Page::Unavailable,
	}
	let size = response
		.headers()
		.get("content-length")
		.ok()
		.flatten()
		.and_then(|s| s.parse::<usize>().ok());
	if size.is_some_and(|bytes| bytes > MAX_DOCUMENT) {
		return Page::Unavailable;
	}
	let Ok(bytes) = http::bytes(response).await else { return Page::Unavailable };
	if bytes.len() > MAX_DOCUMENT {
		return Page::Unavailable;
	}
	match std::str::from_utf8(&bytes) {
		Ok(text) => Page::Public(Html::parse_document(text)),
		Err(_) => Page::Unavailable,
	}
}
