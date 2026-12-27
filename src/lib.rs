//! Link preview pages for Steam Community, a port of
//! <https://github.com/doggybootsy/doggybootsy.com/tree/development/src/routes/api/v1/plugins/SteamWorkshopEmbedder>

mod color;
mod community;
mod component;
mod covers;
mod emojis;
mod html;
mod http;
mod page;
mod privacy;
mod profile;
mod public_cache;
mod routes;
mod steam;
mod text;
mod thumbnail;
mod video;
mod workshop;

use page::{Output, Page};
use routes::Route;
use serde_json::json;
use worker::{Context, Env, Request, Response, Result, Url, console_warn, event};

// Discord's ten seconds includes subsequent image downloads. Leave time to
// render already-verified content when optional lookups stall.
const PREVIEW_MS: u64 = 6_000;
const OPTIONAL_MS: u64 = PREVIEW_MS - 250;

#[event(fetch)]
async fn fetch(request: Request, env: Env, context: Context) -> Result<Response> {
	let original = request.url()?;
	let mut url = routes::normalize(original.clone());

	match url.path() {
		"/" => return html::home(),
		path if path == "/privacy" || path.starts_with("/privacy/") => return privacy::serve(&env, &url).await,
		path if path == "/@" || path.starts_with("/@/") => return covers::serve(&url, &context).await,
		_ => {}
	}

	if let Some(path) = url.path().strip_prefix("/open/") {
		return open_in_steam(steam_url(path, url.query()));
	}
	if let Some(path) = covers::legacy_path(url.path()) {
		return legacy_image_redirect(url, &path);
	}

	let json = routes::take_json_format(&mut url)
		|| request.headers().get("accepts")?.as_deref() == Some("application/json");
	let Some(route) = routes::classify(&url) else {
		// Unknown links go straight to Steam, including the original query.
		return Response::redirect_with_status(steam_url(original.path(), original.query()), 302);
	};

	let deadline = http::Deadline::after(PREVIEW_MS);
	let cache_key = public_cache::key(&request, &url, &route, json);
	if let Some(key) = &cache_key
		&& let Some(hit) = public_cache::lookup(key).await
	{
		return Ok(hit);
	}

	let mut steam = steam_url(url.path(), url.query());
	steam.set_fragment(route.inventory_fragment().as_deref());
	let mut page = Page { url: &url, steam, json, cache_key };
	let key = env
		.secret("STEAM_API_KEY")
		.map(|key| key.to_string())
		.unwrap_or_default();
	let result = deadline
		.run(preview(&mut page, route, &key))
		.await
		.unwrap_or_else(|error| Err(error.into()));

	preview_response(result, page, &context)
}

async fn preview(page: &mut Page<'_>, route: Route<'_>, key: &str) -> std::result::Result<Output, steam::Error> {
	match route {
		Route::File(id) => {
			let file = workshop::fetch(&id, key, page.url, page.json).await?;
			Ok(page.workshop(&file))
		}
		Route::Community(target) => {
			let deadline = http::Deadline::after(OPTIONAL_MS);
			let preview = community::fetch(target, key, deadline)
				.await
				.ok_or(steam::Error::Missing)?;
			let (tint, cache) = deadline
				.run(thumbnail::community_tint(preview.image.as_deref()))
				.await
				.unwrap_or_default();
			if page.cache_key.is_some() && (tint.is_none() || !public_cache::complete(&preview)) {
				page.cache_key = None;
			}
			Ok(page.community(&preview, tint.unwrap_or_default(), cache))
		}
		Route::Player(id) => profile_page(page, id, key).await,
		Route::Profile(name) => {
			let id = steam::resolve_vanity(name, 1, key).await?;
			profile_page(page, &id, key).await
		}
	}
}

async fn profile_page(page: &mut Page<'_>, id: &str, key: &str) -> std::result::Result<Output, steam::Error> {
	let profile = profile::fetch(id, key).await?;
	// Only successful profiles append section names to this path.
	if !page.url.path().ends_with('/') {
		page.steam.set_path(&format!("{}/", page.url.path()));
	}
	Ok(page.profile(&profile))
}

fn preview_response(
	result: std::result::Result<Output, steam::Error>,
	page: Page<'_>,
	context: &Context,
) -> Result<Response> {
	let mut response = match result {
		Ok(Output::Html(html)) => {
			let mut response = Response::from_html(html)?;
			if let Some(key) = page.cache_key {
				public_cache::store(key, &mut response, context);
				response.headers_mut().set("Cache-Control", "no-store")?;
				response.headers_mut().set("X-VX-Cache", "miss")?;
			}
			return Ok(response);
		}
		Ok(Output::Json { body, diagnostics }) => {
			let mut response = Response::ok(body)?;
			if let Some(report) = diagnostics {
				response.headers_mut().set("X-VX-Preview", &report)?;
			}
			response
		}
		Ok(Output::TooLarge) => json_error("No component layout fits Discord's limits", 422)?,
		Err(error) => {
			let status = preview_error_status(error);
			if !page.json {
				return Response::redirect_with_status(page.steam, 302);
			}
			json_error("Preview unavailable", status)?
		}
	};

	let headers = response.headers_mut();
	headers.set("Content-Type", "application/json; charset=utf-8")?;
	headers.set("Cache-Control", "no-store")?;
	headers.set("X-Content-Type-Options", "nosniff")?;
	Ok(response)
}

fn preview_error_status(error: steam::Error) -> u16 {
	match error {
		steam::Error::Missing | steam::Error::Restricted => 404,
		steam::Error::Http(error) => {
			console_warn!("Steam preview unavailable: {error}");
			match error {
				http::Error::Status(401 | 403 | 404 | 410) => 404,
				http::Error::Timeout => 504,
				_ => 502,
			}
		}
		error => {
			console_warn!("Steam preview unavailable: {error:?}");
			502
		}
	}
}

// Set the path on a fixed origin so even a path starting with // stays on Steam.
fn steam_url(path: &str, query: Option<&str>) -> Url {
	let mut steam = Url::parse("https://steamcommunity.com/").unwrap();
	steam.set_path(path);
	steam.set_query(query);
	steam
}

fn open_in_steam(mut steam: Url) -> Result<Response> {
	let Some(route) = routes::classify(&steam) else {
		return html::error("Unsupported Steam destination", 404);
	};
	let fragment = route.inventory_fragment();
	steam.set_fragment(fragment.as_deref());
	html::open(&steam)
}

fn legacy_image_redirect(mut url: Url, path: &str) -> Result<Response> {
	// Two weeks from 2026-12-26 21:30 UTC. Redeploying must not restart the window.
	const EXPIRES_MS: u64 = 1_799_530_200_000;
	if worker::Date::now().as_millis() >= EXPIRES_MS {
		return Response::error("This image URL has expired", 410);
	}
	url.set_path(path);
	Ok(Response::builder()
		.with_status(307)
		.with_header("Location", url.as_str())?
		.with_header("Cache-Control", "no-store")?
		.empty())
}

fn json_error(message: &str, status: u16) -> Result<Response> {
	let body = json!({ "message": message });
	Ok(Response::from_json(&body)?.with_status(status))
}
