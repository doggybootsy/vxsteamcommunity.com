//! Link preview pages for Steam Community, a port of
//! <https://github.com/doggybootsy/doggybootsy.com/tree/development/src/routes/api/v1/plugins/SteamWorkshopEmbedder>

mod color;
mod community;
mod component;
mod covers;
mod emojis;
mod http;
mod page;
mod privacy;
mod profile;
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
		"/" => return tinted_page(include_str!("html/www.html")),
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

	let mut steam = steam_url(url.path(), url.query());
	steam.set_fragment(route.inventory_fragment().as_deref());
	let mut page = Page { url: &url, steam, json };
	let key = env
		.secret("STEAM_API_KEY")
		.map(|key| key.to_string())
		.unwrap_or_default();
	let result = http::within(PREVIEW_MS, preview(&mut page, route, &key))
		.await
		.unwrap_or_else(|error| Err(error.into()));

	preview_response(result, page)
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
			let tint = deadline
				.run(thumbnail::community_tint(preview.image.as_deref()))
				.await
				.unwrap_or_default();
			Ok(page.community(&preview, tint))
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

fn preview_response(result: std::result::Result<Output, steam::Error>, page: Page<'_>) -> Result<Response> {
	let mut response = match result {
		Ok(Output::Html(html)) => return Response::from_html(html),
		// Send the same escaped bytes used in the page's inline script.
		Ok(Output::Json(Some(payload))) => Response::ok(payload)?,
		Ok(Output::Json(None)) => error_response("No component layout fits Discord's limits", 422)?,
		Err(error) => {
			let status = preview_error_status(error);
			if !page.json {
				return Response::redirect_with_status(page.steam, 302);
			}
			error_response("Preview unavailable", status)?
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
		return error_response("Unsupported Steam destination", 404);
	};
	let fragment = route.inventory_fragment();
	steam.set_fragment(fragment.as_deref());
	let html = include_str!("html/open.html").replace("{{destination}}", &text::escape_html(steam.as_str()));
	tinted_page(&html)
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

fn error_response(message: &str, status: u16) -> Result<Response> {
	let body = json!({ "message": message });
	Ok(Response::from_json(&body)?.with_status(status))
}

fn tinted_page(template: &str) -> Result<Response> {
	let tint = color::random_tint();
	let hex = format!("#{:06x}", tint.rgb);
	let html = template.replace("{{tint}}", &hex);

	let mut response = Response::from_html(html)?;
	response.headers_mut().set("Cache-Control", "no-store")?;

	Ok(response)
}
