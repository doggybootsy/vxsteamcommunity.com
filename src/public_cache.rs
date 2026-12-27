//! Short-lived HTML for public game statistics only. A cached body contains
//! absolute links, so retain the exact origin and path, including the final slash.
use crate::{
	community::{Details, Preview},
	http,
	routes::{Route, Target},
};
use worker::{Cache, Context, Method, Request, Response, Url};

pub fn key(request: &Request, url: &Url, route: &Route<'_>, json: bool) -> Option<String> {
	let Route::Community(Target::GameHub(id) | Target::AppReviews(id) | Target::Achievements(id)) = route else {
		return None;
	};
	if json || url.query().is_some() || request.method() != Method::Get {
		return None;
	}
	// Reject noncanonical IDs to bound the number of keys for one game.
	if id.starts_with('0') || id.parse::<u32>().is_err() {
		return None;
	}
	Some(format!("{url}?vx-page=1"))
}

/// Do not keep a reduced preview if an upstream lookup failed.
pub fn complete(preview: &Preview) -> bool {
	matches!(
		preview.details,
		Details::GameHub { players: Some(_), rating: Some(_), .. }
			| Details::Reviews { .. }
			| Details::Achievements(_)
	)
}

pub async fn lookup(key: &str) -> Option<Response> {
	let cache = Cache::default();
	let hit = http::within(75, cache.get(key, false)).await.ok()?.ok()??;
	let mut hit = hit.with_headers(worker::Headers::new());
	hit.headers_mut().set("Content-Type", "text/html; charset=utf-8").ok()?;
	hit.headers_mut().set("Cache-Control", "no-store").ok()?;
	hit.headers_mut().set("X-VX-Cache", "hit").ok()?;
	Some(hit)
}

pub fn store(key: String, response: &mut Response, context: &Context) {
	let Ok(mut copy) = response.cloned() else { return };
	if copy.headers_mut().set("Cache-Control", "public, max-age=60").is_err() {
		return;
	}
	context.wait_until(async move {
		let _ = Cache::default().put(key, copy).await;
	});
}
