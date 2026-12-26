//! Game hubs and aggregate review ratings.
use super::{App, CACHE_SECONDS, Details, Preview, app, app_details};
use crate::{profile, steam, text::truncate};
use futures_util::future::{join, join3};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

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
		join3(app_details(id, "basic,developers,release_date,achievements"), players, hub_rating(id, key)).await;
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

// Aggregate cards only need votes. Skip allocating and decoding up to
// 100 review bodies and their authors.
#[derive(Deserialize)]
struct Ratings {
	query_summary: Option<Summary>,
	#[serde(default)]
	reviews: Vec<Vote>,
}

#[derive(Deserialize)]
struct Vote {
	voted_up: bool,
}

#[derive(Deserialize)]
struct Summary {
	total_reviews: u64,
	total_positive: u64,
	#[serde(deserialize_with = "crate::text::steam_text")]
	review_score_desc: String,
}

impl Summary {
	fn rating(&self) -> String {
		let label = self.review_score_desc.trim();
		if label.is_empty() {
			"Overall".to_owned()
		} else {
			truncate(label, 80)
		}
	}

	fn percent_positive(&self) -> Option<f64> {
		(self.total_reviews > 0 && self.total_positive <= self.total_reviews)
			.then(|| (100.0 * self.total_positive as f64 / self.total_reviews as f64).round())
	}
}

// A single cacheable page per game. GetAppReviews does not support an author filter.
// https://partner.steamgames.com/doc/webapi/IUserReviewsService
pub(super) async fn review_page<T: DeserializeOwned>(appid: &str, key: &str, num_per_page: u32) -> Option<T> {
	let input = json!({
		"appid": appid.parse::<u32>().ok()?,
		"languages": ["all"], "filter": 1, "purchase_type": 1, "num_per_page": num_per_page,
	});

	steam::unified("IUserReviewsService/GetAppReviews/v1", input, key)
		.await
		.ok()
}

async fn hub_rating(appid: &str, key: &str) -> Option<String> {
	let summary = review_page::<Ratings>(appid, key, 1).await?.query_summary?;
	let percent = summary.percent_positive()?;
	let count = profile::count_label(summary.total_reviews, "review");
	Some(format!("{} • {percent:.0}% positive across {count}", summary.rating()))
}

pub(super) async fn reviews(appid: &str, key: &str) -> Option<Preview> {
	let (game, page) = join(app(appid), review_page::<Ratings>(appid, key, 100)).await;
	let game = match game {
		Some(game) => game,
		None => {
			// A delisted game needs confirmation from the reviews API.
			page.as_ref()?.query_summary.as_ref()?.percent_positive()?;
			App::unnamed(appid)
		}
	};
	let mut preview =
		Preview::new("Reviews", "Reviews", &game.short_description, game.header_image).with_context(&game.name);

	let Some(Ratings { query_summary: Some(summary), reviews }) = page else {
		return Some(preview);
	};
	let total = summary.total_reviews;
	if total == 0 && summary.total_positive == 0 && reviews.is_empty() {
		preview.description = "No reviews yet".to_owned();
	} else if let Some(percent) = summary.percent_positive() {
		let count = profile::count_label(total, "review");
		let rating = summary.rating();
		preview.description = format!("{rating} • {percent}% positive • {count}");
		preview.details = Details::Reviews {
			rating,
			total,
			percent,
			recent: reviews.len(),
			recent_positive: reviews.iter().filter(|review| review.voted_up).count(),
		};
	}

	Some(preview)
}

#[cfg(test)]
mod tests {
	use super::Ratings;

	#[test]
	fn aggregate_ratings_only_need_the_votes() {
		let data = r#"{"reviews":[{"voted_up":true},{"voted_up":false}]}"#;
		let ratings: Ratings = serde_json::from_str(data).unwrap();
		assert_eq!(ratings.reviews.len(), 2);
		assert_eq!(ratings.reviews.iter().filter(|review| review.voted_up).count(), 1);
		assert!(serde_json::from_str::<Ratings>(r#"{"reviews":[{}]}"#).is_err());
	}
}
