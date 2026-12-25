//! Public profile sections and game reviews.
mod reviews;
use super::{App, Details, Preview, app, files::populate_files};
use crate::{
	emojis, http, profile,
	routes::UserPage,
	steam,
	text::{group_digits, to_plain_text, truncate},
};
use futures_util::future::join;
pub use reviews::ReviewLink;
use serde::Deserialize;
use serde_json::json;

pub(super) async fn fetch(id: &str, page: UserPage<'_>, key: &str, deadline: http::Deadline) -> Option<Preview> {
	let player = steam::get_player(id, key).await.ok()?;

	let section = match page {
		UserPage::Reviews { .. } => "Reviews",
		UserPage::Friends => "Friends",
		UserPage::Games | UserPage::RecentGames => "Games",
		UserPage::Achievements(_) => "Achievements",
		UserPage::Inventory { .. } => "Inventory",
		UserPage::Badges | UserPage::Badge { .. } | UserPage::GameCards { .. } => "Badges",
		UserPage::Files { section, .. } => section.label(),
		UserPage::Review(appid) => return review(id, player, appid, key).await,
	};

	let title = match page {
		UserPage::Files { .. } => format!("{}’s {section}", player.personaname),
		UserPage::RecentGames => format!("{} :: Recent Games", player.personaname),
		UserPage::Badge { .. } => format!("{} :: Badge", player.personaname),
		UserPage::GameCards { .. } => format!("{} :: Game Cards", player.personaname),
		_ => format!("{} :: {section}", player.personaname),
	};
	let restriction = player.restriction();
	let mut preview = Preview::new(section, &title, "", player.avatarfull);

	if let Some(message) = restriction {
		preview.description = message.to_owned();
		return Some(preview.with_icon(emojis::PRIVATE));
	}

	match page {
		UserPage::Reviews { page } => {
			preview.description = "Browse reviews on Steam".to_owned();
			preview.description_icon = Some(emojis::LINK);
			reviews::populate(&mut preview, id, &player.profileurl, page, key).await;
		}
		UserPage::Files { appid, section, page } => {
			populate_files(&mut preview, id, appid, section, page, key).await;
		}
		UserPage::Inventory { appid, contextid, scoped } => {
			let populate = super::inventory::populate(&mut preview, id, appid, contextid, scoped);
			if deadline.run(populate).await.is_err() && preview.description.is_empty() {
				preview.description = "Inventory temporarily unavailable".into();
			}
		}
		UserPage::Games => {
			if let Some(library) = profile::library(id, key, true).await {
				populate_games(&mut preview, library);
			}
		}
		UserPage::RecentGames => {
			if let Some(games) = profile::recent_games(id, key).await {
				if games.is_empty() {
					preview.description = "No games played in the last two weeks".to_owned();
				} else {
					let count = profile::count_label(games.len() as u64, "game");
					let duration = profile::recent_time(&games);
					preview.description = format!("{count} • {duration} in the last two weeks");
					preview.details = Details::RecentGames(games);
				}
			}
		}
		UserPage::Badges | UserPage::Badge { .. } | UserPage::GameCards { .. } => {
			super::badges::populate(&mut preview, id, page, key).await;
		}
		UserPage::Friends => super::friends::populate(&mut preview, id, key).await,
		UserPage::Achievements(appid) => super::achievements::player(&mut preview, id, appid, key).await,
		UserPage::Review(_) => {}
	}

	Some(preview)
}

fn populate_games(preview: &mut Preview, library: profile::Library) {
	preview.description = profile::count_label(u64::from(library.game_count), "game");
	let minutes = library.minutes();
	if let Some(total) = minutes.filter(|_| library.game_count > 0) {
		preview.description += &format!(" • {} played", profile::duration(total));
	}

	let mut games = library.games.unwrap_or_default();
	games.retain(|game| game.appid > 0 && !game.name.trim().is_empty());
	if games.is_empty() {
		return;
	}

	let most_played = minutes.is_some() && games.iter().any(|g| g.playtime_forever.is_some_and(|m| m > 0));
	if most_played {
		games.retain(|game| game.playtime_forever != Some(0));
		games.sort_by_key(|game| std::cmp::Reverse(game.playtime_forever));
	} else {
		games.sort_by(|a, b| a.name.cmp(&b.name));
	}
	preview.details = Details::Library { games, most_played };
}

#[derive(Deserialize)]
struct Reviews {
	query_summary: Option<Summary>,
	#[serde(default)]
	reviews: Vec<Review>,
}

#[derive(Deserialize)]
struct Summary {
	total_reviews: u64,
	total_positive: u64,
	#[serde(deserialize_with = "crate::text::steam_text")]
	review_score_desc: String,
}

impl Summary {
	fn percent_positive(&self) -> Option<f64> {
		(self.total_reviews > 0 && self.total_positive <= self.total_reviews)
			.then(|| (100.0 * self.total_positive as f64 / self.total_reviews as f64).round())
	}
}

#[derive(Deserialize)]
struct Review {
	author: Author,
	#[serde(deserialize_with = "crate::text::steam_text")]
	review: String,
	voted_up: bool,
	#[serde(default)]
	votes_up: u64,
}

#[derive(Deserialize)]
struct Author {
	steamid: String,
	playtime_at_review: Option<u64>,
}

// A single cacheable page per game. GetAppReviews does not support an author filter.
// https://partner.steamgames.com/doc/webapi/IUserReviewsService
async fn review_page(appid: &str, key: &str, num_per_page: u32) -> Option<Reviews> {
	let input = json!({
		"appid": appid.parse::<u32>().ok()?,
		"languages": ["all"], "filter": 1, "purchase_type": 1, "num_per_page": num_per_page,
	});

	steam::unified("IUserReviewsService/GetAppReviews/v1", input, key)
		.await
		.ok()
}

pub(super) async fn hub_rating(appid: &str, key: &str) -> Option<String> {
	let summary = review_page(appid, key, 1).await?.query_summary?;
	let percent = summary.percent_positive()?;
	let count = profile::count_label(summary.total_reviews, "review");
	Some(format!("{} • {percent:.0}% positive across {count}", truncate(&summary.review_score_desc, 80)))
}

pub(super) async fn app_reviews(appid: &str, key: &str) -> Option<Preview> {
	let (game, page) = join(app(appid), review_page(appid, key, 100)).await;
	let game = game.or_else(|| {
		page.as_ref()?
			.query_summary
			.as_ref()?
			.percent_positive()
			.map(|_| App::unnamed(appid))
	})?;
	let title = format!("{} :: Reviews", game.name);
	let mut preview = Preview::new("Reviews", &title, &game.short_description, game.header_image);

	let Some(page) = page else {
		return Some(preview);
	};

	if let Some(summary) = page.query_summary {
		if summary.total_reviews == 0 && summary.total_positive == 0 && page.reviews.is_empty() {
			preview.description = "No reviews yet".to_owned();
			return Some(preview);
		}
		let Some(percent) = summary.percent_positive() else { return Some(preview) };
		let total = summary.total_reviews;
		let count = profile::count_label(total, "review");
		let rating = truncate(&summary.review_score_desc, 80);
		preview.description = format!("{rating} • {percent}% positive • {count}");
		preview.details = Details::Reviews {
			game: truncate(&game.name, 160),
			rating,
			total,
			percent,
			recent: page.reviews.len(),
			recent_positive: page.reviews.iter().filter(|review| review.voted_up).count(),
		};
	}

	Some(preview)
}

fn verdict(voted_up: bool) -> &'static str {
	if voted_up { "Recommended" } else { "Not recommended" }
}

async fn review(id: &str, player: steam::Player, appid: &str, key: &str) -> Option<Preview> {
	let matching_review = async {
		if player.communityvisibilitystate != Some(3) {
			return None;
		}

		reviews::single(id, &player.profileurl, appid, key).await
	};

	let (game, matching) = join(app(appid), matching_review).await;
	let game = game.or_else(|| matching.as_ref().map(|_| App::unnamed(appid)))?;
	let title = format!("{} :: Review for {}", player.personaname, game.name);

	let Some(review) = matching else {
		let fallback = Preview::new("Review", &title, "Read the review on Steam", game.header_image);
		return Some(fallback.with_icon(emojis::LINK));
	};

	let verdict = verdict(review.voted_up);
	let mut stats = Vec::new();

	if let Some(minutes) = review.author.playtime_at_review {
		stats.push(format!("{} at review time", profile::duration(minutes)));
	}

	if review.votes_up > 0 {
		stats.push(format!("{} found helpful", group_digits(review.votes_up)));
	}

	let text = to_plain_text(&review.review);
	let mut summary = vec![verdict.to_owned()];
	summary.extend(stats.iter().cloned());
	let description = format!("{}\n{text}", summary.join(" • "));

	let mut preview = Preview::new("Review", &title, description.trim_end(), game.header_image);
	preview.details = Details::Review { verdict, stats, text };
	Some(preview)
}
