//! A public inventory context, or the owner's public showcase during a Steam outage.
use super::{
	CACHE_SECONDS, Details, Preview, app,
	html::{self, Page, first, selector},
	market::{display_text, economy_image},
};
use crate::{
	emojis, http,
	profile::count_label,
	text::{html_text, truncate},
};
use futures_util::future::{join, join_all};
use scraper::{ElementRef, Html};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::collections::HashMap;

pub struct Item {
	pub name: String,
	pub kind: String,
	pub image: Option<String>,
	pub url: String,
}

#[derive(Deserialize)]
struct Inventory {
	success: u8,
	total_inventory_count: u64,
	#[serde(default)]
	assets: Vec<Asset>,
	#[serde(default)]
	descriptions: Vec<Description>,
}

#[derive(Deserialize)]
struct Asset {
	appid: u32,
	contextid: String,
	assetid: String,
	classid: String,
	instanceid: String,
}

#[derive(Deserialize)]
struct Description {
	// The inventory JSON sends a number, while Steam's item hover sends a string.
	#[serde(deserialize_with = "app_id")]
	appid: u32,
	classid: String,
	instanceid: String,
	#[serde(default, deserialize_with = "display_text")]
	name: String,
	#[serde(default, deserialize_with = "display_text")]
	market_name: String,
	#[serde(default, rename = "type", deserialize_with = "display_text")]
	kind: String,
	icon_url: Option<String>,
	icon_url_large: Option<String>,
}

fn app_id<'de, D: serde::Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
	#[derive(Deserialize)]
	#[serde(untagged)]
	enum Id {
		Number(u32),
		Text(String),
	}
	match Id::deserialize(input)? {
		Id::Number(id) => Ok(id),
		Id::Text(id) => id.parse().map_err(serde::de::Error::custom),
	}
}

impl Description {
	fn item(&self, url: String) -> Option<Item> {
		let name = [&self.name, &self.market_name]
			.into_iter()
			.find(|name| !name.trim().is_empty())?;
		Some(Item {
			name: truncate(name, 72),
			kind: truncate(&self.kind, 72),
			image: economy_image(self.icon_url.as_deref(), 128)
				.or_else(|| economy_image(self.icon_url_large.as_deref(), 128)),
			url,
		})
	}
}

enum Failure {
	Restricted,
	RateLimited,
	Unavailable,
}

async fn inventory(id: &str, appid: u32, contextid: u64) -> Result<Inventory, Failure> {
	let url = format!("https://steamcommunity.com/inventory/{id}/{appid}/{contextid}?l=english&count=12");
	let response = http::send(&url, json!({"Accept": "application/json"}), CACHE_SECONDS)
		.await
		.map_err(|_| Failure::Unavailable)?;
	match response.status_code() {
		200 => {}
		429 => return Err(Failure::RateLimited),
		500..=599 => return Err(Failure::Unavailable),
		_ => return Err(Failure::Restricted),
	}
	let bytes = http::bytes(response).await.map_err(|_| Failure::Unavailable)?;
	// A denial can also be a 200 response with success=0 or null.
	let data: Inventory = serde_json::from_slice(&bytes).map_err(|_| Failure::Restricted)?;
	if data.success != 1 {
		return Err(Failure::Restricted);
	}
	Ok(data)
}

pub(super) async fn populate(preview: &mut Preview, id: &str, appid: u32, contextid: u64, scoped: bool) {
	let game = async {
		if appid == 753 {
			None
		} else {
			app(&appid.to_string()).await
		}
	};
	let (result, game) = join(inventory(id, appid, contextid), game).await;
	let community = (appid, contextid) == (753, 6);
	let scope = if community {
		"Steam Community".to_owned()
	} else {
		let name = game.map_or_else(|| format!("App {appid}"), |game| truncate(&game.name, 72));
		format!("{name} • Context {contextid}")
	};
	let inventory = match result {
		Ok(data) => data,
		Err(error) => {
			let (message, icon) = match error {
				Failure::Restricted => ("is private or unavailable", emojis::PRIVATE),
				Failure::RateLimited => {
					("is temporarily rate limited by Steam. Try again later.", emojis::ACTIVITY)
				}
				Failure::Unavailable => ("is temporarily unavailable. Try again later.", emojis::ACTIVITY),
			};
			preview.description = format!("{scope} inventory {message}");
			preview.description_icon = Some(icon);
			if !matches!(error, Failure::Restricted) {
				showcase(preview, id, scoped.then_some((appid, contextid)), &scope).await;
			}
			return;
		}
	};

	let total = inventory.total_inventory_count;
	preview.description = if community {
		count_label(total, "Steam Community item")
	} else {
		format!("{scope} • {}", count_label(total, "item"))
	};
	if total == 0 {
		return;
	}

	let contextid = contextid.to_string();
	// Consume each class/instance pair only on its first matching asset.
	let mut descriptions: HashMap<_, _> = inventory
		.descriptions
		.iter()
		.filter(|entry| entry.appid == appid)
		.map(|entry| ((entry.classid.as_str(), entry.instanceid.as_str()), entry))
		.collect();
	let mut items = Vec::new();
	for asset in &inventory.assets {
		if asset.appid != appid || asset.contextid != contextid {
			continue;
		}
		let Some(asset_id) = asset.assetid.parse::<u64>().ok().filter(|id| *id != 0) else {
			continue;
		};
		let Some(entry) = descriptions.remove(&(asset.classid.as_str(), asset.instanceid.as_str())) else {
			continue;
		};
		let url = format!("https://steamcommunity.com/profiles/{id}/inventory/#{appid}_{contextid}_{asset_id}");
		if let Some(item) = entry.item(url) {
			items.push(item);
			if items.len() == 3 {
				break;
			}
		}
	}
	if !items.is_empty() {
		preview.details = Details::Inventory(items);
	}
}

// Public profile showcase links carry the asset ID, while the hover contains
// only the public name and artwork shared by all items of that class.
#[derive(Deserialize)]
struct ProfileData {
	steamid: String,
	url: String,
}

struct Featured {
	appid: u32,
	context: u64,
	asset: u64,
	class: u64,
	instance: u64,
	image: Option<String>,
}

fn script_data<T: DeserializeOwned>(doc: &Html, marker: &str) -> Option<T> {
	doc.select(&selector("script:not([src])"))
		.flat_map(|element| element.text())
		.find_map(|text| {
			let (_, tail) = text.split_once(marker)?;
			let object = &tail[tail.find('{')?..];
			// Read just the JSON object. Never execute the page's scripts.
			T::deserialize(&mut serde_json::Deserializer::from_str(object)).ok()
		})
}

fn featured(slot: ElementRef<'_>, prefix: &str) -> Option<Featured> {
	let link = first(slot, "a[href]")?
		.attr("href")?
		.strip_prefix(prefix)?
		.strip_prefix('#')?;
	let (appid, rest) = link.split_once('_')?;
	let (context, asset) = rest.split_once('_')?;
	let appid = appid.parse::<u32>().ok().filter(|&id| id > 0)?;
	let class = slot
		.attr("data-economy-item")?
		.strip_prefix(&format!("classinfo/{appid}/"))?;
	let (class, instance) = class.split_once('/')?;
	let image = first(slot, "img.item_image").and_then(|image| {
		let source = image.attr("src").filter(|src| http::trusted_image(src))?;
		let url = worker::Url::parse(source).ok()?;
		let icon = url.path().strip_prefix("/economy/image/")?.split('/').next()?;
		economy_image(Some(icon), 128)
	});
	Some(Featured {
		appid,
		context: context.parse().ok().filter(|&id| id > 0)?,
		asset: asset.parse().ok().filter(|&id| id > 0)?,
		class: class.parse().ok().filter(|&id| id > 0)?,
		instance: instance.parse().ok()?,
		image,
	})
}

async fn item_name(row: &mut Item, item: Featured) {
	let Featured { appid, class, instance, .. } = item;
	let path = format!("economy/itemclasshover/{appid}/{class}/{instance}?content_only=1&l=english");
	if let Ok(Page::Public(doc)) = http::within(800, html::fetch(&path)).await
		&& let Some(desc) = script_data::<Description>(&doc, "BuildHover(")
		&& desc.appid == appid
		&& desc.classid == class.to_string()
		&& desc.instanceid == instance.to_string()
		&& let Some(mut named) = desc.item(row.url.clone())
	{
		named.image = named.image.or_else(|| row.image.take());
		*row = named;
	}
}

async fn showcase(preview: &mut Preview, id: &str, scope: Option<(u32, u64)>, label: &str) {
	let Page::Public(doc) = html::fetch(&format!("profiles/{id}/?l=english")).await else { return };
	let Some(profile) = script_data::<ProfileData>(&doc, "g_rgProfileData =") else { return };
	if profile.steamid != id || !profile.url.starts_with("https://steamcommunity.com/") {
		return;
	}
	let prefix = format!("{}/inventory/", profile.url.trim_end_matches('/'));
	let count = first(doc.root_element(), "a.showcase_stat.item_count_stat").and_then(|link| {
		if scope.is_some() || link.attr("href")? != prefix {
			return None;
		}
		html_text(first(link, ".value")?).replace(',', "").parse::<u64>().ok()
	});
	let mut items = Vec::new();
	for slot in doc.select(&selector(".showcase_slot.item_showcase_item[data-economy-item]")) {
		if let Some(item) = featured(slot, &prefix)
			&& scope.is_none_or(|pair| pair == (item.appid, item.context))
			&& !items.iter().any(|previous: &Featured| {
				(previous.appid, previous.context, previous.asset) == (item.appid, item.context, item.asset)
			}) {
			items.push(item);
			if items.len() == 3 {
				break;
			}
		}
	}
	if items.is_empty() && count.is_none() {
		return;
	}
	preview.description_icon = None;
	preview.description = match count {
		Some(total) => format!("{} owned • Profile showcase", count_label(total, "item")),
		None if scope.is_some() => format!("{label} • Profile showcase"),
		None => "Profile showcase".to_owned(),
	};
	if items.is_empty() {
		return;
	}
	// Save the confirmed public links first, then improve each row as its
	// hover becomes available. A timeout still leaves usable item links.
	let rows = items
		.iter_mut()
		.map(|item| {
			let Featured { appid, context, asset, .. } = item;
			Item {
				name: "Featured item".into(),
				kind: format!("App {appid}"),
				image: item.image.take(),
				url: format!("https://steamcommunity.com/profiles/{id}/inventory/#{appid}_{context}_{asset}"),
			}
		})
		.collect();
	preview.details = Details::Inventory(rows);
	if let Details::Inventory(rows) = &mut preview.details {
		join_all(rows.iter_mut().zip(items).map(|(row, item)| item_name(row, item))).await;
	}
}
