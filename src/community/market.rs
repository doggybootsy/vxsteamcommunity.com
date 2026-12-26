//! Public Market search and recent sales.
mod request;
use super::{CACHE_SECONDS, Details, Preview, app};
use crate::{
	emojis,
	text::{group_digits, truncate},
};
use futures_util::future::join;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
pub(super) use request::{Failure, action, page, read};
use serde::Deserialize;
use serde_json::{Value, json};

pub struct Listing {
	pub name: String,
	pub url: String,
	pub image: Option<String>,
	pub price: Option<String>,
	pub orders: Option<u64>,
	pub sold: bool,
}

#[derive(Deserialize)]
struct Sales {
	#[serde(rename = "rgSales")]
	sales: Vec<Value>,
}

#[derive(Deserialize)]
struct Home {
	route: String,
	#[serde(rename = "renderContext")]
	context: RenderContext,
}

#[derive(Deserialize)]
pub(super) struct RenderContext {
	#[serde(rename = "queryData")]
	query_data: String,
}

impl RenderContext {
	pub(super) fn query(self, matches: impl Fn(&Value) -> bool) -> Option<Value> {
		let mut cache: Value = serde_json::from_str(&self.query_data).ok()?;
		let entry = cache["queries"]
			.as_array_mut()?
			.iter_mut()
			.find(|q| q["state"]["status"] == "success" && matches(&q["queryKey"]))?;
		Some(entry["state"]["data"].take())
	}
}

impl Home {
	fn sales(self) -> Option<Sales> {
		if self.route != "/market/" {
			return None;
		}
		// Other queries on the homepage include recommendations for unrelated
		// categories. Only accept the successful, signed-out recent-sales query.
		let data = self.context.query(|key| key == &json!(["market", "recentsales"]))?;
		if data["eResult"] != 1 {
			return None;
		}
		serde_json::from_value(data).ok()
	}
}

async fn recent_sales() -> Result<Sales, Failure> {
	match action("QueryRecentSales", json!([])).await {
		// The public Market homepage sometimes still has a usable snapshot
		// during an API outage. Don't retry a throttled action.
		Err(error) if error.transient() || error == Failure::NoData => {
			let home = page::<Home>("MarketHome", "https://steamcommunity.com/market/?l=english").await;
			home.ok().and_then(Home::sales).ok_or(error)
		}
		result => result,
	}
}

#[derive(Deserialize)]
struct Results {
	total_count: u64,
	results: Vec<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
	#[serde(rename = "strHash")]
	hash: String,
	appid: Option<u32>,
	#[serde(rename = "strSoldPrice", deserialize_with = "crate::text::optional_steam_text")]
	sold_price: Option<String>,
	#[serde(rename = "cSellOrders")]
	orders: Option<u64>,
	#[serde(rename = "strMinSellSubtotal", deserialize_with = "crate::text::optional_steam_text")]
	price: Option<String>,
	#[serde(alias = "description")]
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
	market_bucket_group_id: Option<String>,
	market_hash_name: Option<String>,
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
	fn listing(self, appid: Option<u32>, sold: bool) -> Option<Listing> {
		let asset = self.asset_description?;
		if asset.appid == 0
			|| appid.is_some_and(|id| id != asset.appid)
			|| self.appid.is_some_and(|id| id != asset.appid)
		{
			return None;
		}

		// Search returns a representative variant in strHash, but the totals
		// and prices refer to the whole group. A sale is for one exact variant.
		let group = asset.market_bucket_group_id.filter(|id| !id.is_empty());
		let hash = if sold {
			asset.market_hash_name?
		} else {
			group.unwrap_or(self.hash)
		};
		let name = if sold {
			[asset.market_name, asset.name, asset.market_bucket_group_name]
		} else {
			[asset.market_bucket_group_name, asset.market_name, asset.name]
		}
		.into_iter()
		.find(|name| !name.trim().is_empty())?;
		if matches!(hash.trim(), "" | "." | "..") || hash.contains(char::is_control) {
			return None;
		}

		let hash = encode_hash(&hash);
		let url = format!("https://steamcommunity.com/market/listings/{}/{hash}", asset.appid);
		let image = economy_image(asset.icon_url.as_deref(), 128)
			.or_else(|| economy_image(asset.icon_url_large.as_deref(), 128));
		let price = if sold {
			self.sold_price
		} else {
			self.price.filter(|_| self.orders != Some(0))
		}
		.filter(|s| !s.trim().is_empty())
		.map(|s| truncate(&s, 32));

		Some(Listing { name: truncate(&name, 72), url, image, price, orders: self.orders, sold })
	}
}

pub(super) fn encode_hash(hash: &str) -> impl std::fmt::Display + '_ {
	const HASH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.');
	utf8_percent_encode(hash, HASH)
}

struct Page {
	summary: String,
	listings: Vec<Listing>,
	game: Option<String>,
}

// An unfiltered Search without an app returns null. The Market home page
// instead shows live sales, which have a separate action and price field.
async fn search(appid: Option<u32>, query: &str) -> Result<Page, Failure> {
	let sold = appid.is_none() && query.is_empty();
	let (operation, summary, rows) = if sold {
		let data = recent_sales().await?;
		("QueryRecentSales", "Recent sales".to_owned(), data.sales)
	} else {
		let mut input = json!({"start": 0, "count": 3, "sort": 0, "direction": 0});
		if let Some(id) = appid {
			input["appid"] = json!(id);
		}
		if !query.is_empty() {
			input["strQuery"] = json!(query);
		}
		let data: Results = action("Search", json!([input])).await?;
		if data.total_count == 0 && !data.results.is_empty() {
			return Err(Failure::Malformed.report("Search"));
		}
		let total = data.total_count;
		let mut summary = match total {
			0 => "No items found".to_owned(),
			1 => "1 item".to_owned(),
			_ => format!("{} items", group_digits(total)),
		};
		if !query.is_empty() {
			summary += &format!(" for “{}”", truncate(query, 100));
		}
		if total == 0 {
			return Ok(Page { summary, listings: Vec::new(), game: None });
		}
		("Search", summary, data.results)
	};

	let mut game = None;
	let mut listings = Vec::new();
	for row in rows {
		let Ok(mut item) = serde_json::from_value::<Item>(row) else { continue };
		let app = item.app.take();
		let Some(listing) = item.listing(appid, sold) else { continue };
		if let Some(app) = app.filter(|app| Some(app.appid) == appid && !app.name.trim().is_empty()) {
			game = Some(app.name);
		}
		if listings.iter().any(|other: &Listing| other.url == listing.url) {
			continue;
		}
		listings.push(listing);
		if listings.len() == 3 {
			break;
		}
	}
	if listings.is_empty() {
		return Err(Failure::Malformed.report(operation));
	}
	Ok(Page { summary, listings, game })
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
	let name = game
		.as_ref()
		.map(|g| g.name.as_str())
		.or_else(|| results.as_ref().ok()?.game.as_deref());
	let context = name
		.map(|name| truncate(name, 120))
		.or_else(|| id.map(|id| format!("Steam App {id}")));
	let title = if context.is_some() {
		"Community Market"
	} else {
		"Steam Community Market"
	};
	let (section, icon) = if query.is_some() {
		("Market search", emojis::SEARCH)
	} else {
		("Community Market", emojis::LINK)
	};
	let mut preview = Preview::new(section, title, "", game.and_then(|g| g.header_image)).with_icon(icon);
	if let Some(name) = context {
		preview = preview.with_context(&name);
	}
	match results {
		Ok(page) => {
			preview.description = page.summary;
			if !page.listings.is_empty() {
				preview.details = Details::Market(page.listings);
			}
		}
		Err(error) if !search_text.is_empty() => {
			preview.description =
				format!("Search results for {}\n{}", truncate(&search_text, 100), error.message());
		}
		Err(error) => preview.description = error.message().to_owned(),
	}
	Some(preview)
}
