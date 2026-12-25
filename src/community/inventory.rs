//! One public inventory context, with asset links into the same app and context.
use super::{
	Details, Preview, app,
	market::{display_text, economy_image},
	public_json,
};
use crate::{profile::count_label, text::truncate};
use futures_util::future::join;
use serde::Deserialize;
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

pub(super) async fn populate(preview: &mut Preview, id: &str, appid: u32, contextid: u64) {
	// Request one small page so repeated cards can share a single row.
	let url = format!("https://steamcommunity.com/inventory/{id}/{appid}/{contextid}?l=english&count=12");
	let game = async {
		if appid == 753 {
			None
		} else {
			app(&appid.to_string()).await
		}
	};
	let (inventory, game) = join(public_json::<Inventory>(&url), game).await;
	let Some(inventory) = inventory else {
		return;
	};
	if inventory.success != 1 {
		return;
	}

	let total = inventory.total_inventory_count;
	preview.description = if (appid, contextid) == (753, 6) {
		count_label(total, "Steam Community item")
	} else {
		let name = game.map_or_else(|| format!("App {appid}"), |game| truncate(&game.name, 72));
		format!("{name} • Context {contextid} • {}", count_label(total, "item"))
	};
	if total == 0 {
		return;
	}

	let contextid = contextid.to_string();
	// Steam may send more than requested. Index the descriptions once and
	// consume each class/instance pair only on its first matching asset.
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
		let name = if entry.name.trim().is_empty() {
			&entry.market_name
		} else {
			&entry.name
		};
		if name.trim().is_empty() {
			continue;
		}

		items.push(Item {
			name: truncate(name, 72),
			kind: truncate(&entry.kind, 72),
			image: economy_image(entry.icon_url.as_deref(), 128)
				.or_else(|| economy_image(entry.icon_url_large.as_deref(), 128)),
			url: format!("https://steamcommunity.com/profiles/{id}/inventory/#{appid}_{contextid}_{asset_id}"),
		});
		if items.len() == 3 {
			break;
		}
	}

	if !items.is_empty() {
		preview.details = Details::Inventory(items);
	}
}
