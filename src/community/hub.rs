//! Game hub metadata. The Store, current player count and reviews can fail independently.
use super::{App, CACHE_SECONDS, Details, Preview, app_details, user};
use crate::{steam, text::truncate};
use futures_util::future::join3;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Release {
	coming_soon: bool,
	#[serde(deserialize_with = "crate::text::steam_text")]
	date: String,
}

#[derive(Deserialize)]
pub(super) struct Achievements {
	total: u64,
}

#[derive(Deserialize)]
struct Players {
	result: u32,
	player_count: u64,
}

pub(super) async fn fetch(id: &str, key: &str) -> Option<Preview> {
	let params = [("appid", id)];
	let players =
		steam::request::<Players>("ISteamUserStats/GetNumberOfCurrentPlayers/v1", &params, CACHE_SECONDS);
	let (game, players, rating) =
		join3(app_details(id, "basic,developers,release_date,achievements"), players, user::hub_rating(id, key))
			.await;
	let players = players
		.ok()
		.filter(|data| data.result == 1)
		.map(|data| data.player_count);
	let game = game.or_else(|| (players.is_some() || rating.is_some()).then(|| App::unnamed(id)))?;
	let mut preview = Preview::new("Game hub", &game.name, &game.short_description, game.header_image);
	let mut byline = Vec::new();
	let developers = game
		.developers
		.into_iter()
		.filter(|name| !name.trim().is_empty())
		.collect::<Vec<_>>();
	if !developers.is_empty() {
		byline.push(truncate(&developers.join(", "), 100));
	}
	if let Some(release) = game.release_date {
		let date = release.date.trim();
		if !date.is_empty() {
			byline.push(truncate(date, 48));
		} else if release.coming_soon {
			byline.push("Coming soon".to_owned());
		}
	}
	let achievements = game.achievements.map(|data| data.total);
	preview.details = Details::GameHub { byline: byline.join(" • "), players, achievements, rating };
	Some(preview)
}
