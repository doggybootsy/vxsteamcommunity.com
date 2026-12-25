//! Shared Market responses. Keep URLs, identifiers, query text and response bodies out of logs.
use super::CACHE_SECONDS;
use crate::http;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use worker::{Url, console_warn};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Failure {
	Limited,
	Unavailable,
	Missing,
	Malformed,
	NoData,
	Mismatch,
}

impl Failure {
	pub(crate) fn report(self, operation: &'static str) -> Self {
		console_warn!("Steam Market {operation}: {self:?}");
		self
	}

	pub(crate) fn transient(self) -> bool {
		matches!(self, Self::Limited | Self::Unavailable)
	}

	pub(crate) fn message(self) -> &'static str {
		match self {
			Self::Limited => "Steam is rate limiting Market requests. Try again later.",
			Self::Unavailable => "Steam Market is temporarily unavailable.",
			Self::Missing => "This Market page is unavailable.",
			Self::Malformed | Self::Mismatch => "Steam returned an unexpected Market response.",
			Self::NoData => "Steam returned no Market data.",
		}
	}
}

pub(crate) async fn read(operation: &'static str, url: &str, headers: Value) -> Result<Vec<u8>, Failure> {
	let classify = |error: http::Error| {
		console_warn!("Steam Market {operation}: {error}");
		match error {
			http::Error::Status(429) => Failure::Limited,
			http::Error::Status(400 | 401 | 403 | 404 | 410) => Failure::Missing,
			_ => Failure::Unavailable,
		}
	};
	let response = http::get(url, headers, CACHE_SECONDS).await.map_err(classify)?;
	http::bytes(response).await.map_err(classify)
}

/// Only extract Valve's structured page data. Never trust page titles, search
/// markup, or scripts supplied by a seller.
pub(crate) async fn page<T: DeserializeOwned>(name: &'static str, url: &str) -> Result<T, Failure> {
	let bytes = read(name, url, json!({"Accept": "text/html"})).await?;
	std::str::from_utf8(&bytes)
		.ok()
		.and_then(|s| s.split_once(r#"<script type="application/json" id="valve-ssr-data""#))
		.and_then(|(_, s)| s.split_once('>'))
		.and_then(|(_, s)| s.split_once("</script>"))
		.and_then(|(data, _)| serde_json::from_str(data).ok())
		.ok_or_else(|| Failure::Malformed.report(name))
}

pub(crate) async fn action<T: DeserializeOwned>(name: &'static str, params: Value) -> Result<T, Failure> {
	let mut url = Url::parse("https://steamcommunity.com/market/actions").expect("Market endpoint");
	url.query_pairs_mut()
		.append_pair("q", name)
		.append_pair("qp", &params.to_string());
	let headers = json!({"Accept": "application/json", "x-valve-request-type": "queryAction"});
	let body = read(name, url.as_str(), headers).await?;
	let mut response: Value = serde_json::from_slice(&body).map_err(|_| Failure::Malformed.report(name))?;
	let data = response
		.get_mut("data")
		.ok_or_else(|| Failure::Malformed.report(name))?
		.take();
	if data.is_null() {
		return Err(Failure::NoData.report(name));
	}
	if let Some(code) = data.get("eResult") {
		match code.as_u64() {
			Some(1) => {}
			Some(84 | 25) => return Err(Failure::Limited.report(name)),
			Some(8 | 9 | 15 | 42) => return Err(Failure::Missing.report(name)),
			Some(_) => return Err(Failure::Unavailable.report(name)),
			None => return Err(Failure::Malformed.report(name)),
		}
	}
	serde_json::from_value(data).map_err(|_| Failure::Malformed.report(name))
}
