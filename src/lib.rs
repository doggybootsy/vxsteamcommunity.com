//! Link preview pages for Steam Community, a port of
//! <https://github.com/doggybootsy/doggybootsy.com/tree/development/src/routes/api/v1/plugins/SteamWorkshopEmbedder>

mod color;
mod community;
mod component;
mod http;
mod page;
mod routes;
mod steam;
mod text;
mod thumbnail;

use futures_util::future::join;
use routes::Route;
use serde_json::json;
use worker::{Context, Env, Request, Response, Result, Url, console_error, event};

/// Fetches a workshop item and renders its link preview page
async fn render_page(
	item_id: &str,
	page_url: &str,
	steam_url: &str,
	api_key: &str,
) -> std::result::Result<String, String> {
	let item = steam::get_workshop_item(item_id, api_key).await?;

	let ((creator, thumbnail), gallery) = join(
		join(steam::get_player(&item.creator, api_key), thumbnail::try_get_thumbnail(&item.preview_url)),
		component::get_gallery(&item),
	)
	.await;

	Ok(page::render(&page::Context {
		item: &item,
		creator: &creator?,
		thumbnail: thumbnail.as_ref(),
		gallery: &gallery,
		item_id,
		page_url,
		steam_url,
	}))
}

fn error_response(message: &str, status: u16) -> Result<Response> {
	Ok(Response::from_json(&json!({ "message": message }))?.with_status(status))
}

const HTML_HOME: &[u8] = include_bytes!("www.html");

#[event(fetch)]
async fn fetch(request: Request, env: Env, _context: Context) -> Result<Response> {
	let url = request.url()?;

	// Construct the destination from a fixed origin, even for paths starting with //.
	let mut steam = Url::parse("https://steamcommunity.com/").unwrap();
	steam.set_path(url.path());
	steam.set_query(url.query());
	let route = routes::classify(&url);
	if matches!(route, Route::Profile(_) | Route::Player(_)) && !url.path().ends_with('/') {
		steam.set_path(&format!("{}/", url.path()));
	}
	let api_key = env.secret("STEAM_API_KEY").map(|key| key.to_string()).unwrap_or_default();
	match route {
		Route::Home => {
			return Ok(Response::builder()
				.with_status(200)
				.with_header("Content-Type", "text/html")?
				.fixed(HTML_HOME.to_vec()));
		}
		Route::Redirect => return Response::redirect_with_status(steam, 302),
		Route::Community(target) => {
			return match community::fetch(target, &api_key).await {
				Some(preview) => {
					Response::from_html(page::render_community(&preview, steam.as_str(), url.as_str()))
				}
				None => Response::redirect_with_status(steam, 302),
			};
		}
		_ => {}
	}

	if api_key.is_empty() {
		return error_response("Internal var STEAM_API_KEY not set!", 500);
	}

	let player = match route {
		Route::File(id) => {
			return match render_page(&id, url.as_str(), steam.as_str(), &api_key).await {
				Ok(html) => Response::from_html(html),
				Err(error) => {
					console_error!("Failed to retrieve workshop item {id}: {error}");
					error_response("Failed to retrieve workshop item", 404)
				}
			};
		}
		Route::Profile(name) => steam::get_profile(name, &api_key).await,
		Route::Player(id) => steam::get_player(id, &api_key).await,
		_ => unreachable!(),
	};

	match player {
		Ok(player) => Response::from_html(page::render_profile(&player, steam.as_str(), url.as_str())),
		Err(error) => {
			console_error!("Failed to retrieve profile: {error}");
			error_response("Failed to retrieve profile", 404)
		}
	}
}
