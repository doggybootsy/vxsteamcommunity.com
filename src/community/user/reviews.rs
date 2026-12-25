//! Steam exposes reviews by game or by (author, game), without an author-only feed.
mod public;

use super::{Author, Details, Preview, Review, app};
use crate::{
	profile::Game,
	steam,
	text::{to_plain_text, truncate},
};
use futures_util::future::{join, join_all};
use serde::Deserialize;
use serde_json::json;

pub struct ReviewLink {
	pub title: String,
	pub url: String,
	pub image: Option<String>,
	pub verdict: Option<&'static str>,
	pub text: String,
}

#[derive(Deserialize)]
struct Recommendations {
	recommendations: Vec<Recommendation>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Recommendation {
	steamid: String,
	appid: u32,
	is_public: bool,
	moderator_hidden: bool,
	deleted: bool,
	voted_up: Option<bool>,
	#[serde(deserialize_with = "crate::text::steam_text")]
	review: String,
	playtime_at_review: Option<i64>,
	votes_up: u64,
}

impl Recommendation {
	fn visible(&self) -> bool {
		self.is_public && !self.moderator_hidden && !self.deleted
	}
}

// https://github.com/SteamDatabase/Protobufs/blob/master/webui/service_userreviews.proto
async fn recommendations(id: &str, appids: &[u32], key: &str) -> Vec<Recommendation> {
	let requests: Vec<_> = appids
		.iter()
		.map(|appid| json!({"steamid": id, "appid": appid}))
		.collect();
	let query = json!({"requests": requests});
	let result =
		steam::unified::<Recommendations>("IUserReviewsService/GetIndividualRecommendations/v1", query, key).await;
	let Ok(mut data) = result else {
		return Vec::new();
	};
	data.recommendations
		.retain(|item| item.steamid == id && appids.contains(&item.appid));
	data.recommendations
}

pub(super) async fn single(id: &str, profile: &str, appid: &str, key: &str) -> Option<Review> {
	let game = appid.parse::<u32>().ok().filter(|&id| id != 0)?;
	if let Some(item) = recommendations(id, &[game], key).await.into_iter().next() {
		// Don't fall back to a potentially stale feed for a hidden review.
		if !item.visible() {
			return None;
		}
		return Some(Review {
			author: Author {
				steamid: item.steamid,
				playtime_at_review: item.playtime_at_review.and_then(|minutes| minutes.try_into().ok()),
			},
			review: item.review,
			voted_up: item.voted_up?,
			votes_up: item.votes_up,
		});
	}

	public::single(id, profile, game, key).await
}

#[derive(Deserialize)]
struct Customizations {
	customizations: Vec<Showcase>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Showcase {
	customization_type: u32,
	active: bool,
	slots: Vec<Slot>,
}

#[derive(Deserialize)]
struct Slot {
	appid: Option<u32>,
}

async fn featured(id: &str, key: &str) -> Vec<u32> {
	const RECOMMENDATION: u32 = 10;
	let params = [("key", key), ("steamid", id), ("include_inactive_customizations", "0")];
	let Ok(profile) =
		steam::request::<Customizations>("IPlayerService/GetProfileCustomization/v1", &params, 300).await
	else {
		return Vec::new();
	};
	let mut ids = Vec::new();
	for showcase in profile.customizations {
		if !showcase.active || showcase.customization_type != RECOMMENDATION {
			continue;
		}
		for appid in showcase.slots.into_iter().filter_map(|slot| slot.appid) {
			if appid > 0 && !ids.contains(&appid) {
				ids.push(appid);
			}
			if ids.len() == 3 {
				return ids;
			}
		}
	}
	ids
}

#[derive(Deserialize)]
struct Activity {
	games: Vec<Game>,
}

async fn recent(id: &str, key: &str) -> Vec<Game> {
	let params = [("key", key), ("steamid", id), ("count", "10")];
	let Ok(mut data) = steam::request::<Activity>("IPlayerService/GetRecentlyPlayedGames/v1", &params, 600).await
	else {
		return Vec::new();
	};
	data.games.retain(|g| g.appid > 0 && !g.name.trim().is_empty());
	data.games.truncate(10);
	data.games
}

pub(super) async fn populate(preview: &mut Preview, id: &str, profile: &str, page: u32, key: &str) {
	// Showcases and recent games cannot supply a particular page.
	if public::populate(preview, id, profile, page).await || page != 1 {
		return;
	}

	let mut ids = featured(id, key).await;
	let showcase = !ids.is_empty();
	let mut games = Vec::new();
	if !showcase {
		games = recent(id, key).await;
		ids.extend(games.iter().map(|g| g.appid));
	}
	if ids.is_empty() {
		return;
	}

	// Recently played titles already have names. Only featured reviews need store lookups.
	let lookups = ids
		.iter()
		.map(|appid| async move { if showcase { app(&appid.to_string()).await } else { None } });
	let (reviews, apps) = join(recommendations(id, &ids, key), join_all(lookups)).await;
	let mut items = Vec::new();
	for (appid, app) in ids.into_iter().zip(apps) {
		let review = reviews.iter().find(|item| item.appid == appid);
		if review.is_some_and(|item| !item.visible()) || (!showcase && review.is_none()) {
			continue;
		}
		let (title, image) = match app {
			Some(app) => (app.name, app.header_image.filter(|url| url.starts_with("https://"))),
			None => match games.iter().find(|game| game.appid == appid) {
				Some(game) => (game.name.clone(), None),
				None => continue,
			},
		};
		items.push(ReviewLink {
			title: truncate(&title, 72),
			url: format!("https://steamcommunity.com/profiles/{id}/recommended/{appid}/"),
			image,
			verdict: review.and_then(|r| r.voted_up).map(super::verdict),
			text: review
				.map(|r| truncate(&to_plain_text(&r.review), 160))
				.unwrap_or_default(),
		});
		if items.len() == 3 {
			break;
		}
	}

	if !items.is_empty() {
		preview.description = match (showcase, items.len()) {
			(true, 1) => "Featured review",
			(true, _) => "Featured reviews",
			(false, _) => "Reviews of recently played games",
		}
		.to_owned();
		preview.description_icon = None;
		preview.details = Details::ReviewList(items);
	}
}
