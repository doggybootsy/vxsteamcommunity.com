use serde_json::{Value, json};
use worker::{
	Fetch, Response,
	js_sys::JSON,
	wasm_bindgen::{JsCast, JsValue},
	web_sys,
};

/// Sends a GET request, successful responses stay in Cloudflare's cache for `cache_seconds`.
/// Errors never contain the url, since Steam's has the api key in it
pub async fn get(url: &str, headers: Value, cache_seconds: u32) -> Result<Response, String> {
	let response = send(url, headers, cache_seconds).await?;
	match response.status_code() {
		200..=299 => Ok(response),
		status => Err(format!("Request failed with status {status}")),
	}
}

/// Return the status when a missing public document must suppress API fallbacks.
pub(crate) async fn send(url: &str, headers: Value, cache_seconds: u32) -> Result<Response, String> {
	let request = create_request(url, &headers, cache_seconds).map_err(|_| "Invalid request")?;
	Fetch::Request(request.into())
		.send()
		.await
		.map_err(|_| "Request failed".to_owned())
}

/// `worker::CfProperties` sends an empty cache key and a ttl of 0 when those aren't set, so `cf` is built by hand
fn create_request(url: &str, headers: &Value, cache_seconds: u32) -> Result<web_sys::Request, JsValue> {
	let options = json!({
		"headers": headers,
		"cf": {
			"cacheEverything": true,
			"cacheTtlByStatus": { "200-299": cache_seconds, "300-599": -1 }
		}
	});

	let init = JSON::parse(&options.to_string())?;

	web_sys::Request::new_with_str_and_init(url, init.unchecked_ref())
}

pub async fn bytes(mut response: Response) -> Result<Vec<u8>, String> {
	response
		.bytes()
		.await
		.map_err(|_| "Failed to read the response".to_owned())
}
