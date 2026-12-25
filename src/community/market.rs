//! Public grouped listings from the Community Market search action.
use super::{CACHE_SECONDS, Details, Preview, app};
use crate::{
	emojis, http,
	text::{group_digits, truncate},
};
use futures_util::future::join;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use worker::Url;

pub struct Listing {
	pub name: String,
	pub url: String,
	pub image: Option<String>,
	pub price: Option<String>,
	pub orders: Option<u64>,
}

#[derive(Deserialize)]
struct Action<T> {
	data: T,
}

#[derive(Deserialize)]
struct Results {
	total_count: u64,
	#[serde(default)]
	results: Vec<Item>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
	#[serde(rename = "strHash")]
	hash: String,
	#[serde(rename = "cSellOrders")]
	orders: Option<u64>,
	#[serde(rename = "strMinSellSubtotal", deserialize_with = "crate::text::optional_steam_text")]
	price: Option<String>,
	asset_description: Option<Asset>,
	app: Option<Game>,
}

#[derive(Deserialize)]
struct Game {
	#[serde(default)]
	appid: u32,
	#[serde(default, rename = "strName", deserialize_with = "display_text")]
	name: String,
}

// Optional economy fields may be omitted, null, or empty strings.
pub(super) fn display_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
	crate::text::optional_steam_text(input).map(Option::unwrap_or_default)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Asset {
	appid: u32,
	#[serde(deserialize_with = "display_text")]
	market_bucket_group_name: String,
	#[serde(deserialize_with = "display_text")]
	market_name: String,
	#[serde(deserialize_with = "display_text")]
	name: String,
	icon_url: Option<String>,
	icon_url_large: Option<String>,
}

pub(super) fn economy_image(icon: Option<&str>, size: u16) -> Option<String> {
	let icon = icon?;
	((1..=1024).contains(&icon.len())
		&& icon
			.bytes()
			.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
	.then(|| format!("https://community.fastly.steamstatic.com/economy/image/{icon}/{size}fx{size}f"))
}

impl Item {
	fn listing(self, appid: Option<u32>) -> Option<Listing> {
		let asset = self.asset_description?;
		if asset.appid == 0 || appid.is_some_and(|id| id != asset.appid) {
			return None;
		}

		// A grouped result can have an opaque hash and a human-readable group name.
		let name = [asset.market_bucket_group_name, asset.market_name, asset.name]
			.into_iter()
			.find(|name| !name.trim().is_empty())?;
		if matches!(self.hash.trim(), "" | "." | "..") || self.hash.contains(char::is_control) {
			return None;
		}

		const HASH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.');
		let hash = utf8_percent_encode(&self.hash, HASH);
		let url = format!("https://steamcommunity.com/market/listings/{}/{hash}", asset.appid);
		let image = economy_image(asset.icon_url.as_deref(), 128)
			.or_else(|| economy_image(asset.icon_url_large.as_deref(), 128));
		let price = self
			.price
			.filter(|s| !s.trim().is_empty() && self.orders != Some(0))
			.map(|s| truncate(&s, 32));

		Some(Listing { name: truncate(&name, 72), url, image, price, orders: self.orders })
	}
}

// https://github.com/Revadike/InternalSteamWebAPI/wiki/Search-Market-Items
async fn search(appid: Option<u32>, query: &str) -> Option<Results> {
	let mut input = json!({"start": 0, "count": 3, "sort": 0, "direction": 0});
	if let Some(id) = appid {
		input["appid"] = json!(id);
	}
	if !query.is_empty() {
		input["strQuery"] = json!(query);
	}

	action("Search", json!([input])).await
}

pub(super) async fn action<T: DeserializeOwned>(name: &str, params: Value) -> Option<T> {
	let mut url = Url::parse("https://steamcommunity.com/market/actions").ok()?;
	url.query_pairs_mut()
		.append_pair("q", name)
		.append_pair("qp", &params.to_string());
	let headers = json!({"Accept": "application/json", "x-valve-request-type": "queryAction"});
	let response = http::get(url.as_str(), headers, CACHE_SECONDS).await.ok()?;
	let body = http::bytes(response).await.ok()?;
	Some(serde_json::from_slice::<Action<T>>(&body).ok()?.data)
}

pub(super) async fn fetch(appid: Option<&str>, query: Option<&str>) -> Option<Preview> {
	let id = match appid {
		Some(value) => Some(value.parse::<u32>().ok().filter(|id| *id > 0)?),
		None => None,
	};
	let search_text = query
		.unwrap_or_default()
		.split_whitespace()
		.collect::<Vec<_>>()
		.join(" ");
	let game = async {
		match appid {
			Some(id) => app(id).await,
			None => None,
		}
	};
	let (game, results) = join(game, search(id, &search_text)).await;
	let name = game.as_ref().map(|g| g.name.as_str()).or_else(|| {
		let id = id?;
		results
			.as_ref()?
			.results
			.iter()
			.filter_map(|item| item.app.as_ref())
			.find(|app| app.appid == id && !app.name.trim().is_empty())
			.map(|app| app.name.as_str())
	});
	let title = match (name, id) {
		(Some(name), _) => format!("{} :: Community Market", truncate(name, 120)),
		(None, Some(id)) => format!("Steam App {id} :: Community Market"),
		_ => "Steam Community Market".to_owned(),
	};
	let (section, icon) = if query.is_some() {
		("Market search", emojis::SEARCH)
	} else {
		("Community Market", emojis::LINK)
	};
	let description = if !search_text.is_empty() {
		format!("Search results for {search_text}")
	} else if query.is_none()
		&& let Some(game) = &game
	{
		game.short_description.clone()
	} else {
		"Browse market listings".to_owned()
	};
	let mut preview =
		Preview::new(section, &title, &description, game.and_then(|g| g.header_image)).with_icon(icon);
	let Some(results) = results else {
		return Some(preview);
	};

	let listings: Vec<_> = results
		.results
		.into_iter()
		.filter_map(|item| item.listing(id))
		.take(3)
		.collect();
	let total = results.total_count;
	if total == 0 && listings.is_empty() {
		preview.description = "No items found".to_owned();
	} else if !listings.is_empty() {
		let noun = if total == 1 { "item" } else { "items" };
		preview.description = format!("{} {noun}", group_digits(total));
		preview.details = Details::Market(listings);
	} else {
		return Some(preview);
	}

	if !search_text.is_empty() {
		preview.description += &format!(" for “{}”", truncate(&search_text, 100));
	}
	Some(preview)
}
