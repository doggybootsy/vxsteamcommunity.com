//! Exact Market item metadata and independent USD price overview.
use super::{Details, Preview, app, market, public_json};
use crate::text::{group_digits, truncate};
use futures_util::future::join3;
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::json;
use worker::Url;

pub struct Stats {
	pub game: String,
	pub attributes: Vec<String>,
	pub prices: Vec<String>,
}

#[derive(Deserialize)]
struct Prices {
	success: bool,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	lowest_price: Option<String>,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	median_price: Option<String>,
	#[serde(default)]
	volume: serde_json::Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Description {
	appid: u32,
	market_hash_name: Option<String>,
	market_bucket_group_id: Option<String>,
	market_bucket_id: Option<String>,
	#[serde(deserialize_with = "market::display_text")]
	market_bucket_group_name: String,
	#[serde(deserialize_with = "market::display_text")]
	market_name: String,
	#[serde(deserialize_with = "market::display_text")]
	name: String,
	#[serde(rename = "type", deserialize_with = "market::display_text")]
	kind: String,
	icon_url: Option<String>,
	icon_url_large: Option<String>,
	tags: Option<Vec<Tag>>,
}

#[derive(Deserialize)]
struct Tag {
	#[serde(default)]
	category: String,
	#[serde(default, deserialize_with = "market::display_text")]
	localized_tag_name: String,
}

impl Description {
	fn title<'a>(&'a self, hash: &'a str) -> &'a str {
		if self.market_bucket_group_id.as_deref() == Some(hash) && !self.market_bucket_group_name.trim().is_empty()
		{
			return &self.market_bucket_group_name;
		}

		[self.market_name.as_str(), &self.name]
			.into_iter()
			.find(|name| !name.trim().is_empty())
			.unwrap_or(hash)
	}
}

// https://github.com/Revadike/InternalSteamWebAPI/wiki/Get-Market-Item-Description
async fn description(appid: u32, hash: &str) -> Option<Description> {
	let item: Description = market::action("QueryDescription", json!([appid, hash, null])).await?;
	if item.appid != appid
		|| ![&item.market_hash_name, &item.market_bucket_group_id, &item.market_bucket_id]
			.into_iter()
			.any(|id| id.as_deref() == Some(hash))
	{
		return None;
	}
	Some(item)
}

pub(super) async fn fetch(appid: &str, hash: &str) -> Option<Preview> {
	let id = appid.parse::<u32>().ok().filter(|id| *id != 0)?;
	let hash = percent_decode_str(hash).decode_utf8().ok()?;
	if hash.trim().is_empty() || hash.contains(char::is_control) {
		return None;
	}

	let mut url = Url::parse("https://steamcommunity.com/market/priceoverview/").ok()?;
	url.query_pairs_mut()
		.append_pair("appid", appid)
		.append_pair("currency", "1")
		.append_pair("market_hash_name", &hash);

	let (prices, game, item) =
		join3(public_json::<Prices>(url.as_str()), app(appid), description(id, &hash)).await;
	let prices = prices.filter(|p| p.success);
	if prices.is_none() && item.is_none() {
		return None;
	}

	let game = game.map_or_else(|| format!("App {id}"), |game| truncate(&game.name, 72));
	let mut stats = Stats { game, attributes: Vec::new(), prices: Vec::new() };
	let mut title = hash.as_ref();
	let mut image = None;
	if let Some(item) = &item {
		title = item.title(&hash);
		image = market::economy_image(item.icon_url_large.as_deref(), 512)
			.or_else(|| market::economy_image(item.icon_url.as_deref(), 128));
		if !item.kind.trim().is_empty() {
			stats.attributes.push(truncate(&item.kind, 72));
		}
		let tags = item.tags.as_deref().unwrap_or_default();
		for category in ["Rarity", "Quality"] {
			if let Some(tag) = tags
				.iter()
				.find(|t| t.category == category && !t.localized_tag_name.is_empty())
				&& !item.kind.contains(&tag.localized_tag_name)
				&& !stats.attributes.contains(&tag.localized_tag_name)
			{
				stats.attributes.push(truncate(&tag.localized_tag_name, 48));
			}
		}
	}

	if let Some(prices) = prices {
		for (label, price) in [("Lowest", prices.lowest_price), ("Median", prices.median_price)] {
			if let Some(price) = price.filter(|p| !p.trim().is_empty()) {
				stats.prices.push(format!("{label} {} USD", truncate(&price, 32)));
			}
		}
		let volume = prices
			.volume
			.as_u64()
			.or_else(|| prices.volume.as_str()?.replace(',', "").parse::<u64>().ok());
		if let Some(volume) = volume {
			stats.prices.push(format!("{} sold in 24h", group_digits(volume)));
		}
	}

	let summary = std::iter::once(&stats.game)
		.chain(&stats.attributes)
		.chain(&stats.prices)
		.map(String::as_str)
		.collect::<Vec<_>>()
		.join(" • ");
	let mut preview = Preview::new("Market listing", title, &summary, image);
	preview.details = Details::Listing(stats);
	Some(preview)
}
