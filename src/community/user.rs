//! Public profile sections and individual reviews.
mod reviews;
use super::{App, Details, Preview, app, files::populate_files, top_rows};
use crate::{
	covers, emojis, http, profile,
	routes::UserPage,
	steam,
	text::{group_digits, to_paragraphs},
};
use futures_util::future::join;
pub use reviews::ReviewLink;
use serde::Deserialize;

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
		UserPage::RecentGames => "Recent games",
		UserPage::Badge { .. } => "Badge",
		UserPage::GameCards { .. } => "Game cards",
		_ => section,
	};
	let restriction = player.restriction();
	let mut preview = Preview::new(section, title, "", player.avatarfull).with_owner(&player.personaname);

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
	}
	let games = ranked_games(games, most_played);
	preview.details = Details::Library { games, most_played };
}

fn ranked_games(mut games: Vec<profile::Game>, most_played: bool) -> Vec<profile::Game> {
	let compare = |a: &profile::Game, b: &profile::Game| {
		if most_played {
			b.playtime_forever.cmp(&a.playtime_forever)
		} else {
			a.name.cmp(&b.name)
		}
	};
	// The text shows three games. The cover mosaic uses up to nine distinct
	// app IDs, so only repeated IDs can require looking further down the list.
	let best = top_rows(&games, covers::MAX_GAMES, |a, b| compare(a, b).is_lt());
	if games.len() > best.len()
		&& best
			.iter()
			.enumerate()
			.any(|(i, game)| best[..i].iter().any(|other| other.appid == game.appid))
	{
		games.sort_by(compare);
		return games;
	}
	best.into_iter().cloned().collect()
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
	let card = |description: &str| {
		Preview::new("Review", &game.name, description, game.header_image).with_owner(&player.personaname)
	};

	let Some(review) = matching else {
		return Some(card("Read the review on Steam").with_icon(emojis::LINK));
	};

	let verdict = verdict(review.voted_up);
	let mut stats = Vec::new();

	if let Some(minutes) = review.author.playtime_at_review {
		stats.push(format!("{} at review time", profile::duration(minutes)));
	}

	if review.votes_up > 0 {
		stats.push(format!("{} found helpful", group_digits(review.votes_up)));
	}

	let text = to_paragraphs(&review.review);
	let mut summary = vec![verdict.to_owned()];
	summary.extend(stats.iter().cloned());
	let description = format!("{}\n{text}", summary.join(" • "));

	let mut preview = card(description.trim_end());
	preview.details = Details::Review { verdict, stats, text };
	Some(preview)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn repeated_top_games_still_fill_the_cover_mosaic() {
		let games = [1, 1, 2, 3, 4, 5, 6, 7, 8, 9]
			.into_iter()
			.map(|appid| profile::Game {
				appid,
				name: format!("Game {appid}"),
				playtime_forever: Some(10 - appid),
				playtime_2weeks: 0,
			})
			.collect();
		let games = ranked_games(games, true);
		let url = covers::thumbnail("https://example.com", &games).unwrap();
		assert!(url.ends_with("/1,2,3,4,5,6,7,8,9.png"));
	}
}
