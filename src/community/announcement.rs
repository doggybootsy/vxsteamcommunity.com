//! Public partner events, shared by game and group announcement links.
mod feed;
pub use feed::Entry;
pub(super) use feed::list;

use super::{Details, Preview, app, group, public_json};
use crate::{
	steam,
	text::{to_plain_text, truncate},
};
use futures_util::future::join;
use serde::Deserialize;

pub struct Post {
	pub posted: Option<u32>,
	pub updated: Option<u32>,
	pub comments: Option<u64>,
	pub upvotes: Option<u64>,
	pub excerpt: String,
	pub source: Option<String>,
}

#[derive(Deserialize)]
struct EventResponse {
	success: u32,
	event: Event,
}

#[derive(Deserialize)]
struct Event {
	appid: Option<u32>,
	announcement_body: Announcement,
	jsondata: Option<String>,
	published: Option<u8>,
	hidden: Option<u8>,
	votes_up: Option<u64>,
}

#[derive(Deserialize)]
struct Announcement {
	gid: String,
	clanid: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	headline: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	body: String,
	posttime: Option<u32>,
	updatetime: Option<u32>,
	commentcount: Option<u64>,
	voteupcount: Option<u64>,
	hidden: Option<u8>,
	banned: Option<u8>,
}

// Event localization data is itself a JSON string. Index zero is English.
fn banner(data: &str, clan: u32) -> Option<String> {
	let metadata: serde_json::Value = serde_json::from_str(data).ok()?;
	["localized_title_image", "localized_capsule_image"]
		.iter()
		.find_map(|&field| {
			let filename = metadata[field][0].as_str()?;
			let (stem, extension) = filename.rsplit_once('.')?;
			if stem.is_empty()
				|| !stem
					.bytes()
					.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
				|| !matches!(extension, "jpg" | "jpeg" | "png" | "webp" | "gif")
			{
				return None;
			}
			Some(format!("https://clan.fastly.steamstatic.com/images/{clan}/{filename}"))
		})
}

fn excerpt(body: &str) -> String {
	let body = body
		.replace("[*]", "\n• ")
		.replace("[/p]", "\n")
		.replace("[/h1]", "\n")
		.replace("[/h2]", "\n")
		.replace("[/h3]", "\n")
		.replace("[/list]", "\n")
		.replace("[br]", "\n");
	let lines = body
		.lines()
		.map(to_plain_text)
		.filter(|s| !s.is_empty())
		.collect::<Vec<_>>();
	truncate(&lines.join("\n"), 1000)
}

pub(super) async fn fetch(owner: &str, name: &str, post: &str, key: &str) -> Option<Preview> {
	let numeric = matches!(owner, "games" | "ogg") && name.bytes().all(|b| b.is_ascii_digit());
	let (scope, clan) = if numeric {
		(format!("appid={name}"), None)
	} else if owner == "gid" {
		let account = name.parse::<u64>().ok()? as u32;
		(format!("clan_accountid={account}"), Some(account))
	} else {
		let kind = if owner == "groups" { 2 } else { 3 };
		let steam_id = match steam::resolve_vanity(name, kind, key).await {
			Ok(id) => id,
			Err(_) => group(owner, name).await?.id,
		};
		let account = steam_id.parse::<u64>().ok()? as u32;
		(format!("clan_accountid={account}"), Some(account))
	};

	let url = format!(
		"https://store.steampowered.com/events/ajaxgetpartnerevent?announcement_gid={post}&{scope}&lang_list=0"
	);
	let game = async { if numeric { app(name).await } else { None } };
	let (result, game) = join(public_json::<EventResponse>(&url), game).await;
	let EventResponse { success, event } = result?;
	let item = event.announcement_body;
	let account = item.clanid.parse::<u32>().ok()?;
	if success != 1
		|| item.gid != post
		|| item.headline.trim().is_empty()
		|| clan.is_some_and(|id| id != account)
		|| (numeric && event.appid != Some(name.parse().ok()?))
		|| event.published.is_some_and(|v| v != 1)
		|| [event.hidden, item.hidden, item.banned]
			.iter()
			.flatten()
			.any(|&v| v != 0)
	{
		return None;
	}

	let image = event
		.jsondata
		.as_deref()
		.and_then(|data| banner(data, account))
		.or_else(|| game.as_ref()?.header_image.clone());
	let source = game
		.map(|game| game.name)
		.or_else(|| (!numeric && owner != "gid").then(|| name.to_owned()));
	let excerpt = excerpt(&item.body);
	let mut preview = Preview::new("Announcement", item.headline.trim(), &excerpt.replace('\n', " "), image);
	let posted = item.posttime.filter(|&ts| ts > 0);
	preview.details = Details::Announcement(Post {
		posted,
		updated: item.updatetime.filter(|&ts| ts > posted.unwrap_or(0)),
		comments: item.commentcount,
		upvotes: item.voteupcount.or(event.votes_up),
		excerpt,
		source,
	});
	Some(preview)
}
