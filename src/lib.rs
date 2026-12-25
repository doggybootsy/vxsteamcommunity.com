//! Link preview pages for Steam workshop items, a port of
//! <https://github.com/doggybootsy/doggybootsy.com/tree/development/src/routes/api/v1/plugins/SteamWorkshopEmbedder>

mod color;
mod component;
mod http;
mod page;
mod steam;
mod text;
mod thumbnail;

use futures_util::future::join;
use serde_json::json;
use worker::{Context, Env, Request, Response, Result, console_error, event};

/// Fetches a workshop item and renders its link preview page
async fn render_page(item_id: &str, page_url: &str, api_key: &str) -> std::result::Result<String, String> {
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
	}))
}

fn error_response(message: &str, status: u16) -> Result<Response> {
	Ok(Response::from_json(&json!({ "message": message }))?.with_status(status))
}

const HTML_HOME: &[u8] = include_bytes!("www.html");

#[event(fetch)]
async fn fetch(request: Request, env: Env, _context: Context) -> Result<Response> {
	let url = request.url()?;

	if url.path() == "/sharedfiles/filedetails/" {
		let id = url.query_pairs().find(|(key, _)| key == "id").map(|(_, id)| id);

		if let Some(id) = id.filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())) {
			let api_key = env.secret("STEAM_API_KEY").map(|key| key.to_string()).unwrap_or_default();
			if api_key.is_empty() {
				return error_response("Internal var STEAM_API_KEY not set!", 500);
			}

			return match render_page(&id, url.as_str(), &api_key).await {
				Ok(html) => Response::from_html(html),
				Err(error) => {
					console_error!("Failed to retrieve workshop item {id}: {error}");
					error_response("Failed to retrieve workshop item", 404)
				}
			};
		}
	}

	Ok(
		Response::builder()
			.with_status(200)
			.with_header("Content-Type", "text/html")?
			.fixed(HTML_HOME.to_vec())
	)
}
