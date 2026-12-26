//! Exact Market item metadata and independent USD price overview.
mod offers;
use super::{
	Details, Preview, app,
	market::{self, Failure},
};
use crate::text::{group_digits, truncate};
use futures_util::future::join3;
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::json;
use worker::Url;

pub struct Stats {
	pub game: String,
	pub attributes: Vec<String>,
	pub properties: Vec<String>,
	pub prices: Vec<String>,
	pub selection: Option<String>,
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

#[derive(Default)]
struct Metadata {
	item: Description,
	total: Option<u64>,
	selected: bool,
	asking: Option<String>,
	properties: Vec<String>,
}

fn group_id(hash: &str) -> bool {
	hash.strip_prefix('G')
		.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl Description {
	fn matches(&self, appid: u32, hash: &str) -> bool {
		self.appid == appid
			&& [&self.market_hash_name, &self.market_bucket_group_id, &self.market_bucket_id]
				.into_iter()
				.any(|id| id.as_deref() == Some(hash))
	}

	fn title<'a>(&'a self, hash: &'a str, selected: bool) -> &'a str {
		if !selected
			&& self.market_bucket_group_id.as_deref() == Some(hash)
			&& !self.market_bucket_group_name.trim().is_empty()
		{
			return &self.market_bucket_group_name;
		}

		[self.market_name.as_str(), &self.name, &self.market_bucket_group_name]
			.into_iter()
			.find(|name| !name.trim().is_empty())
			.unwrap_or(hash)
	}
}

// https://github.com/Revadike/InternalSteamWebAPI/wiki/Get-Market-Item-Description
async fn description(appid: u32, hash: &str, detail: Option<&str>) -> Result<Metadata, Failure> {
	// QueryDescription returns data:null for modern group IDs.
	if detail.is_some() || group_id(hash) {
		match offers::fetch(appid, hash, detail).await {
			Err(Failure::NoData | Failure::Malformed) if detail.is_none() => {}
			result => return result,
		}
	}
	let item: Description = market::action("QueryDescription", json!([appid, hash, null])).await?;
	if !item.matches(appid, hash) {
		return Err(Failure::Mismatch.report("QueryDescription"));
	}
	Ok(Metadata { item, ..Metadata::default() })
}

async fn price_overview(url: &str) -> Result<Vec<String>, Failure> {
	const OP: &str = "PriceOverview";
	let body = market::read(OP, url, json!({"Accept":"application/json"})).await?;
	let prices: Prices = serde_json::from_slice(&body).map_err(|_| Failure::Malformed.report(OP))?;
	if !prices.success {
		return Err(Failure::NoData.report(OP));
	}
	let mut lines = Vec::new();
	for (label, price) in [("Lowest", prices.lowest_price), ("Median", prices.median_price)] {
		if let Some(price) = price.filter(|p| !p.trim().is_empty()) {
			lines.push(format!("{label} {} USD", truncate(&price, 32)));
		}
	}
	let volume = prices
		.volume
		.as_u64()
		.or_else(|| prices.volume.as_str()?.replace(',', "").parse::<u64>().ok());
	if let Some(volume) = volume {
		lines.push(format!("{} sold in 24h", group_digits(volume)));
	}
	if lines.is_empty() {
		return Err(Failure::NoData.report(OP));
	}
	Ok(lines)
}

pub(super) async fn fetch(appid: &str, hash: &str, detail: Option<&str>) -> Option<Preview> {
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

	let (prices, game, metadata) =
		join3(price_overview(url.as_str()), app(appid), description(id, &hash, detail)).await;
	let failure = match (&metadata, &prices) {
		(Err(item), Err(price)) => {
			if !item.transient() && !price.transient() && (game.is_none() || *item == Failure::Missing) {
				return None;
			}
			Some(if *price == Failure::Limited || !item.transient() && price.transient() {
				*price
			} else {
				*item
			})
		}
		_ => None,
	};
	let mut stats = Stats {
		game: game
			.as_ref()
			.map_or_else(|| format!("App {id}"), |game| truncate(&game.name, 72)),
		attributes: Vec::new(),
		properties: Vec::new(),
		prices: prices.unwrap_or_default(),
		selection: detail.map(|_| "Selected listing unavailable".to_owned()),
	};
	let mut title = hash.as_ref();
	let mut image = None;
	if let Ok(meta) = &metadata {
		let item = &meta.item;
		title = item.title(&hash, meta.selected);
		if meta.selected {
			stats.properties.clone_from(&meta.properties);
			stats.selection = Some(meta.asking.as_ref().map_or_else(
				|| "Price unavailable for this listing".to_owned(),
				|price| format!("Asking {price}"),
			));
		}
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

	if title == hash && group_id(&hash) {
		title = "Community Market";
		if image.is_none() {
			image = game
				.and_then(|g| g.header_image)
				.filter(|url| crate::http::trusted_image(url));
		}
	}

	if let Ok(meta) = &metadata
		&& let Some(total) = meta.total
	{
		stats.attributes.push(crate::profile::count_label(total, "listing"));
	}
	if let Some(error) = failure {
		stats.attributes.push(error.message().into());
	}

	let summary = std::iter::once(&stats.game)
		.chain(&stats.attributes)
		.chain(&stats.properties)
		.chain(&stats.selection)
		.chain(&stats.prices)
		.map(String::as_str)
		.collect::<Vec<_>>()
		.join(" • ");
	let mut preview = Preview::new("Market listing", title, &summary, image);
	preview.details = Details::Listing(stats);
	Some(preview)
}
