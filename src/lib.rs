//! Link preview pages for Steam Community, a port of
//! <https://github.com/doggybootsy/doggybootsy.com/tree/development/src/routes/api/v1/plugins/SteamWorkshopEmbedder>

mod color;
mod community;
mod component;
mod covers;
mod emojis;
mod http;
mod page;
mod profile;
mod routes;
mod steam;
mod text;
mod thumbnail;
mod video;

use futures_util::future::join4;
use routes::Route;
use serde::Deserialize;
use serde_json::json;
use worker::{Context, Env, Request, RequestInit, Response, Result, Url, console_warn, event};

// Discord's ten seconds includes subsequent image downloads. Keep a little
// time to render already-verified content when optional lookups stall.
const PREVIEW_MS: u64 = 6_000;
const OPTIONAL_MS: u64 = PREVIEW_MS - 250;

/// Fetches a workshop item and renders its link preview page
async fn render_workshop(
	item_id: &str,
	page_url: &str,
	steam_url: &str,
	api_key: &str,
) -> std::result::Result<String, steam::Error> {
	let item = steam::get_workshop_item(item_id, api_key).await?;

	let video = video::Video::from_item(&item);
	let creator = steam::creator(&item.creator, api_key);
	let preview_url = component::preview_url(&item).unwrap_or_default();
	let thumbnail = thumbnail::try_get_thumbnail(&preview_url);
	let gallery = component::get_gallery(&item);
	let game_icon = async {
		if component::is_artwork_or_screenshot(&item) || video.is_some() {
			covers::icon::url(page_url, item.game_id()?).await
		} else {
			None
		}
	};

	let (creator, thumbnail, gallery, game_icon) = join4(creator, thumbnail, gallery, game_icon).await;

	let context = page::Context {
		item: &item,
		video: video.as_ref(),
		creator: &creator,
		thumbnail: thumbnail.as_ref(),
		game_icon: game_icon.as_deref(),
		gallery: &gallery,
		item_id,
		page_url,
		steam_url,
	};

	Ok(page::render(&context))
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

/// Turns a `YYYY-DD-MM` policy date into e.g. `December 24, 2026`
fn format_policy_date(date: &str) -> Option<String> {
	const MONTHS: [&str; 12] = [
		"January",
		"February",
		"March",
		"April",
		"May",
		"June",
		"July",
		"August",
		"September",
		"October",
		"November",
		"December",
	];

	let mut parts = date.split('-').map(|part| part.parse::<usize>().ok());
	let (year, day, month) = (parts.next()??, parts.next()??, parts.next()??);
	if parts.next().is_some() || !(1..=31).contains(&day) {
		return None;
	}

	let month = MONTHS.get(month.checked_sub(1)?)?;
	Some(format!("{month} {day}, {year}"))
}

#[derive(Deserialize)]
struct PrivacyPolicy {
	latest: String,
	policies: Vec<String>,
}

async fn latest_privacy_policy(env: &Env, url: &Url) -> Result<Option<(String, String)>> {
	let assets = env.assets("ASSETS")?;
	let latest_path = url.join("/privacy/info")?;
	let mut manifest = assets.fetch(latest_path.as_str(), None).await?;
	if manifest.status_code() != 200 {
		return Ok(None);
	}

	let Ok(privacy_policy) = serde_json::from_str::<PrivacyPolicy>(&manifest.text().await?) else {
		return Ok(None);
	};
	let Some(updated) = format_policy_date(&privacy_policy.latest) else {
		return Ok(None);
	};

	let policy_path = url.join(&format!("/privacy/{}.md", privacy_policy.latest))?;
	let mut policy = assets.fetch(policy_path.as_str(), None).await?;
	if policy.status_code() != 200 {
		return Ok(None);
	}

	let markdown = policy.text().await?;
	if markdown.trim().is_empty() {
		return Ok(None);
	}

	let mut older_policies = String::new();

	for date in &privacy_policy.policies {
		if *date == privacy_policy.latest {
			continue;
		}
		let Some(formatted) = format_policy_date(date) else {
			continue;
		};

		older_policies.push_str(&format!("- [{formatted}](/public/privacy/{date}.md)\n"));
	}

	let mut page = format!("# Privacy Policy\n\n**Last updated {updated}**\n\n{markdown}\n");
	if !older_policies.is_empty() {
		page.push_str(&format!("\n**Older policies**\n\n{older_policies}"));
	}

	Ok(Some((privacy_policy.latest, page)))
}

async fn privacy_page(env: &Env, url: &Url) -> Result<Response> {
	let Some((policy_date, markdown)) = latest_privacy_policy(env, url).await? else {
		return error_response("Privacy policy unavailable", 503);
	};

	let mut content = String::new();
	pulldown_cmark::html::push_html(&mut content, pulldown_cmark::Parser::new(&markdown));

	let html = include_str!("html/privacy.html")
		.replace("{{date}}", &policy_date)
		.replace("{{content}}", &content);

	let mut response = tinted_page(&html)?;
	let headers = response.headers_mut();

	headers.set(
		"Content-Security-Policy",
		"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'",
	)?;

	Ok(response)
}

fn open_in_steam(mut steam: Url, path: &str) -> Result<Response> {
	steam.set_path(path);

	if path.starts_with('/') || !routes::can_open(&steam) {
		return error_response("Unsupported Steam destination", 404);
	}

	routes::select_inventory(&mut steam);
	let destination = text::escape_html(steam.as_str());
	let html = include_str!("html/open.html").replace("{{destination}}", &destination);
	tinted_page(&html)
}

fn preview_error(steam: Url, error: steam::Error) -> Result<Response> {
	match error {
		// These are expected for links people can open when signed in to Steam.
		steam::Error::Missing | steam::Error::Restricted => {}
		steam::Error::Http(error) => console_warn!("Steam preview unavailable: {error}"),
		error => console_warn!("Steam preview unavailable: {error:?}"),
	}
	Response::redirect_with_status(steam, 302)
}

async fn profile_page(id: &str, key: &str, mut steam: Url, url: &Url) -> Result<Response> {
	let profile = match profile::fetch(id, key).await {
		Ok(profile) => profile,
		Err(error) => return preview_error(steam, error),
	};

	// Profile button URLs append section names to this path.
	if !url.path().ends_with('/') {
		steam.set_path(&format!("{}/", url.path()));
	}

	let html = page::render_profile(&profile, steam.as_str(), url.as_str());
	Response::from_html(html)
}

async fn community_page(target: routes::Target<'_>, key: &str, steam: Url, page: &Url) -> Result<Response> {
	let deadline = http::Deadline::after(OPTIONAL_MS);
	let Some(preview) = community::fetch(target, key, deadline).await else {
		return Response::redirect_with_status(steam, 302);
	};

	let tint = deadline
		.run(thumbnail::community_tint(preview.image.as_deref()))
		.await
		.unwrap_or_default();
	let html = page::render_community(&preview, steam.as_str(), page.as_str(), tint);
	Response::from_html(html)
}

#[event(fetch)]
async fn fetch(request: Request, env: Env, context: Context) -> Result<Response> {
	let original = request.url()?;
	let url = routes::normalize(original.clone());

	// Cloudflare mounts public/ at the asset root. Keep the prefixed URL as an alias.
	if url.path() == "/public" || url.path().starts_with("/public/") {
		let mut asset = url.clone();
		asset.set_path(&url.path()["/public".len()..]);

		let mut init = RequestInit::new();
		init.with_method(request.method())
			.with_headers(request.headers().clone());
		return env.assets("ASSETS")?.fetch(asset.as_str(), Some(init)).await;
	}

	if url.path().starts_with("/game-icons/") {
		return covers::icon::serve(&url, &context).await;
	}

	if url.path().starts_with("/covers/") {
		return match http::within(3_000, covers::serve(&url, &context)).await {
			Ok(response) => response,
			Err(_) => Response::error("Steam artwork unavailable", 504),
		};
	}

	// Keep Steam as the destination even for paths starting with //.
	let mut steam = Url::parse("https://steamcommunity.com/").unwrap();
	steam.set_query(url.query());

	if let Some(path) = url.path().strip_prefix("/open/") {
		return open_in_steam(steam, path);
	}

	steam.set_path(url.path());
	let route = routes::classify(&url);
	match route {
		Route::Home => return tinted_page(include_str!("html/www.html")),
		Route::Privacy => return privacy_page(&env, &url).await,
		Route::Redirect => {
			steam.set_path(original.path());
			steam.set_query(original.query());
			return Response::redirect_with_status(steam, 302);
		}
		_ => {}
	}

	routes::select_inventory(&mut steam);
	let key = env
		.secret("STEAM_API_KEY")
		.map(|key| key.to_string())
		.unwrap_or_default();
	let render = async {
		match route {
			Route::Community(target) => community_page(target, &key, steam.clone(), &url).await,
			Route::File(id) => match render_workshop(&id, url.as_str(), steam.as_str(), &key).await {
				Ok(html) => Response::from_html(html),
				Err(error) => preview_error(steam.clone(), error),
			},
			Route::Player(id) => profile_page(id, &key, steam.clone(), &url).await,
			Route::Profile(name) => match steam::resolve_vanity(name, 1, &key).await {
				Ok(id) => profile_page(&id, &key, steam.clone(), &url).await,
				Err(error) => preview_error(steam.clone(), error),
			},
			_ => unreachable!("local pages and redirects handled above"),
		}
	};

	match http::within(PREVIEW_MS, render).await {
		Ok(response) => response,
		Err(error) => preview_error(steam, error.into()),
	}
}
