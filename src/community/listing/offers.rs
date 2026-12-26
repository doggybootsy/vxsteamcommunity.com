//! A group has one public listing page and many variants. A detail link selects a
//! specific sell order, which may have moved off the first page or been sold.
use super::{
	Description, Metadata,
	market::{self, Failure},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Offers {
	total_count: u64,
	listings: Vec<Value>,
}

impl Offers {
	fn metadata(self, appid: u32, hash: &str, detail: Option<&str>) -> Result<Metadata, Failure> {
		if self.total_count == 0 && self.listings.is_empty() {
			return Err(Failure::NoData);
		}
		if self.total_count == 0 {
			return Err(Failure::Malformed);
		}

		let total = Some(self.total_count);
		let mut group = None;
		let mut failure = Failure::Malformed;
		for row in self.listings {
			let Ok(offer) = serde_json::from_value::<Offer>(row) else { continue };
			if !offer.description.matches(appid, hash) {
				failure = Failure::Mismatch;
				continue;
			}
			if detail == Some(&offer.listingid) {
				return Ok(offer.selected(total));
			}

			// Representative artwork is useful, but the seller's name, wear,
			// quality and asking price apply only to that particular offer.
			let item = group.get_or_insert_with(Description::default);
			let sample = offer.description;
			if sample.market_bucket_group_id.as_deref() == Some(hash)
				&& item.market_bucket_group_name.trim().is_empty()
			{
				item.market_bucket_group_id = sample.market_bucket_group_id;
				item.market_bucket_group_name = sample.market_bucket_group_name;
			}
			item.icon_url = item.icon_url.take().or(sample.icon_url);
			item.icon_url_large = item.icon_url_large.take().or(sample.icon_url_large);
		}
		group
			.map(|item| Metadata { item, total, ..Metadata::default() })
			.ok_or(failure)
	}
}

#[derive(Deserialize)]
struct Offer {
	listingid: String,
	#[serde(rename = "strSubtotal", default, deserialize_with = "market::display_text")]
	price: String,
	#[serde(rename = "eCurrency")]
	currency: Option<u32>,
	description: Description,
	#[serde(default)]
	asset: Value,
}

impl Offer {
	// Steam's CS2 asset schema defines property 1 as the pattern template
	// and 2 as the wear rating. They describe only this particular asset.
	fn properties(&self) -> Vec<String> {
		let mut result = Vec::new();
		if self.description.appid != 730 || self.asset["appid"] != 730 {
			return result;
		}
		let Some(properties) = self.asset["asset_properties"].as_array() else { return result };
		let property = |id: u32| properties.iter().find(|p| p["propertyid"] == id);
		if let Some(wear) = property(2)
			.and_then(|p| p["float_value"].as_f64())
			.filter(|v| (0.0..=1.0).contains(v))
		{
			result.push(format!("Wear {wear:.6}"));
		}
		if let Some(pattern) = property(1).and_then(|p| p["int_value"].as_str()?.parse::<u32>().ok()) {
			result.push(format!("Pattern {pattern}"));
		}
		result
	}

	fn selected(self, total: Option<u64>) -> Metadata {
		let currency = if self.currency == Some(1) { " USD" } else { "" };
		// Steam can return a zero subtotal for an unavailable sell order.
		// Check for a nonzero digit without assuming a particular currency or decimal separator.
		let asking = self
			.price
			.bytes()
			.any(|b| matches!(b, b'1'..=b'9'))
			.then(|| format!("{}{}", crate::text::truncate(&self.price, 32), currency));
		Metadata { properties: self.properties(), item: self.description, total, selected: true, asking }
	}
}

// Steam's public page can have both the first page of search results and a
// separate order selected by the URL, even when the action is unavailable.
#[derive(Deserialize)]
struct Page {
	route: Option<String>,
	#[serde(default, rename = "loaderData")]
	loaders: Vec<Option<String>>,
	#[serde(rename = "renderContext")]
	context: Option<market::RenderContext>,
}

#[derive(Deserialize)]
struct Loader {
	success: bool,
	appid: u32,
	#[serde(rename = "initialSelectedListing")]
	selected: Offer,
}

fn selected_order(loaders: Vec<Option<String>>, appid: u32, hash: &str, detail: &str) -> Result<Offer, Failure> {
	let mut failure = Failure::NoData;
	for raw in loaders.into_iter().flatten() {
		let Ok(value) = serde_json::from_str::<Value>(&raw) else {
			failure = Failure::Malformed;
			continue;
		};
		if value["initialSelectedListing"].is_null() {
			continue;
		}
		let Ok(loader) = serde_json::from_value::<Loader>(value) else {
			failure = Failure::Malformed;
			continue;
		};
		if !loader.success {
			failure = Failure::Unavailable;
			continue;
		}
		let offer = loader.selected;
		if loader.appid == appid && offer.listingid == detail && offer.description.matches(appid, hash) {
			return Ok(offer);
		}
		failure = Failure::Mismatch;
	}
	Err(failure)
}

fn snapshot(
	context: market::RenderContext,
	appid: u32,
	hash: &str,
	detail: Option<&str>,
) -> Result<Metadata, Failure> {
	// A page may contain other searches and individual variant descriptions.
	// Only the unfiltered item query can supply the group's listing count.
	let mut data = context
		.query(|key| {
			let input = &key[1];
			key[0] == "market_item_search"
				&& input["appid"] == appid
				&& input["strItemName"] == hash
				&& ["filters", "accessoryFilters", "propertyFilters"].iter().all(|field| {
					input
						.get(field)
						.is_none_or(|filters| filters.as_object().is_some_and(|obj| obj.is_empty()))
				})
		})
		.ok_or(Failure::NoData)?;
	let page = data["pages"]
		.as_array_mut()
		.and_then(|pages| pages.first_mut())
		.ok_or(Failure::Malformed)?;
	if page["eResult"] != 1 || page["start"] != 0 {
		return Err(Failure::Unavailable);
	}
	let offers: Offers = serde_json::from_value(page.take()).map_err(|_| Failure::Malformed)?;
	offers.metadata(appid, hash, detail)
}

async fn public_page(appid: u32, hash: &str, detail: Option<&str>) -> Result<Metadata, Failure> {
	let op = if detail.is_some() {
		"SelectedListing"
	} else {
		"MarketListing"
	};
	let mut url = format!("https://steamcommunity.com/market/listings/{appid}/{}?", market::encode_hash(hash));
	if let Some(detail) = detail {
		url += &format!("appid={appid}&detail={detail}&");
	}
	url += "l=english";
	let page: Page = market::page(op, &url).await?;
	if page
		.route
		.as_deref()
		.is_some_and(|route| route != "/market/listings/:appid/:name/:bucket?")
	{
		return Err(Failure::Mismatch.report(op));
	}
	let results = page
		.context
		.ok_or(Failure::NoData)
		.and_then(|context| snapshot(context, appid, hash, detail));
	if let Some(detail) = detail {
		match selected_order(page.loaders, appid, hash, detail) {
			Ok(offer) => return Ok(offer.selected(results.ok().and_then(|meta| meta.total))),
			Err(error) if results.is_err() => return Err(error.report(op)),
			_ => {}
		}
	}
	results.map_err(|error| error.report(op))
}

// https://github.com/Revadike/InternalSteamWebAPI/wiki/Get-Market-Item-Listings
pub(super) async fn fetch(appid: u32, hash: &str, detail: Option<&str>) -> Result<Metadata, Failure> {
	const OP: &str = "QueryListingsForItem";
	let query = json!([{"appid": appid, "strItemName":hash, "start":0, "count":20}]);
	let result = market::action::<Offers>(OP, query)
		.await
		.and_then(|page| page.metadata(appid, hash, detail).map_err(|failure| failure.report(OP)));
	match &result {
		Ok(meta)
			if meta.selected || (detail.is_none() && !meta.item.market_bucket_group_name.trim().is_empty()) =>
		{
			return result;
		}
		Err(Failure::Missing) => return result,
		_ => {}
	}

	match public_page(appid, hash, detail).await {
		Ok(mut page) => {
			page.total = result.ok().and_then(|meta| meta.total).or(page.total);
			Ok(page)
		}
		Err(error) if error.transient() && matches!(result, Err(failure) if !failure.transient()) => Err(error),
		Err(_) => result,
	}
}
