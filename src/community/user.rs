//! Public creator pages and game reviews.
use super::{Details, Preview, Submission, app};
use crate::{
	emojis, profile,
	routes::UserPage,
	steam,
	text::{group_digits, to_plain_text, truncate},
};
use futures_util::future::join;
use serde::Deserialize;
use serde_json::json;

pub(super) async fn fetch(id: &str, page: UserPage<'_>, key: &str) -> Option<Preview> {
	let player = steam::get_player(id, key).await.ok()?;

	let section = match page {
		UserPage::Overview(section) | UserPage::Files { section, .. } => section,
		UserPage::Review(appid) => return review(id, player, appid, key).await,
	};

	let title = match page {
		UserPage::Files { .. } => format!("{}’s {section}", player.personaname),
		_ => format!("{} :: {section}", player.personaname),
	};
	let mut preview = Preview::new(section, &title, "", player.avatarfull);

	if matches!(player.communityvisibilitystate, Some(1 | 2)) {
		preview.description = "Private profile".to_owned();
		return Some(preview.with_icon(emojis::PRIVATE));
	}

	match page {
		UserPage::Files { appid, file_type, page, .. } if player.communityvisibilitystate == Some(3) => {
			populate_files(&mut preview, id, appid, file_type, page, key).await;
		}
		UserPage::Overview("Reviews") => {
			// Steam's public review feed is scoped to a game, not to a user.
			preview.description = "Browse reviews on Steam".to_owned();
			preview.description_icon = Some(emojis::LINK);
		}
		_ => {}
	}

	Some(preview)
}

#[derive(Deserialize)]
struct Files {
	total: u64,
	#[serde(default)]
	publishedfiledetails: Vec<PublicFile>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PublicFile {
	result: u32,
	creator: String,
	visibility: Option<u32>,
	banned: bool,
	publishedfileid: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	title: String,
	consumer_appid: u32,
	#[serde(deserialize_with = "crate::text::steam_text")]
	app_name: String,
	preview_url: String,
	subscriptions: Option<u64>,
	favorited: Option<u64>,
	views: Option<u64>,
	time_updated: Option<u64>,
}

impl PublicFile {
	fn visible_to_everyone(&self, author: &str, appid: u32) -> bool {
		self.result == 1
			&& self.creator == author
			&& self.visibility == Some(0)
			&& !self.banned
			&& (appid == 0 || self.consumer_appid == appid)
	}
}

async fn populate_files(preview: &mut Preview, id: &str, appid: u32, file_type: u8, page: u32, key: &str) {
	let query = json!({
		"steamid": id, "appid": appid, "filetype": file_type,
		"page": page, "numperpage": 3, "type": "myfiles", "sortmethod": "lastupdated",
		"return_vote_data": false, "return_kv_tags": false,
	});

	let result = steam::unified::<Files>("IPublishedFileService/GetUserFiles/v1", query, key).await;
	let Ok(files) = result else {
		return;
	};

	let mut submissions = Vec::new();
	let mut scope = None;
	let mut all_public = files.total == 0 || !files.publishedfiledetails.is_empty();

	for file in files.publishedfiledetails.into_iter().take(3) {
		if !file.visible_to_everyone(id, appid) {
			all_public = false;
			continue;
		}

		if appid != 0 && !file.app_name.is_empty() {
			scope = Some(file.app_name.clone());
		}

		let Ok(item_id) = file.publishedfileid.parse::<u64>() else {
			continue;
		};

		if item_id == 0 || file.title.trim().is_empty() {
			continue;
		}

		let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item_id}");
		let image = worker::Url::parse(&file.preview_url)
			.ok()
			.filter(|url| {
				url.scheme() == "https"
					&& url.host_str().is_some_and(|host| {
						host.ends_with(".steamusercontent.com") || host.ends_with(".steamstatic.com")
					})
			})
			.map(|url| url.to_string());

		let show_game = appid == 0 && !file.app_name.is_empty();
		let workshop = preview.section == "Workshop";

		submissions.push(Submission {
			title: truncate(file.title.trim(), 72),
			url,
			image,
			game: show_game.then(|| truncate(&file.app_name, 36)),
			subscribers: file.subscriptions.filter(|_| workshop),
			views: file.views,
			favorites: file.favorited,
			updated: file.time_updated.filter(|time| *time > 0),
		});
	}

	if let Some(game) = scope {
		preview.title = truncate(&format!("{} for {game}", preview.title), 200);
	}

	// Omit the total if Steam included anything outside the public listing.
	if all_public {
		let noun = if files.total == 1 { "item" } else { "items" };
		preview.description = format!("{} public {noun}", group_digits(files.total));
	} else if !submissions.is_empty() {
		preview.description = "Recent public items".to_owned();
	}

	if !submissions.is_empty() {
		preview.details = Details::Submissions(submissions);
	}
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
async fn reviews(appid: &str, key: &str) -> Option<Reviews> {
	let input = json!({
		"appid": appid.parse::<u32>().ok()?,
		"languages": ["all"], "filter": 1, "purchase_type": 1, "num_per_page": 100,
	});

	steam::unified("IUserReviewsService/GetAppReviews/v1", input, key)
		.await
		.ok()
}

pub(super) async fn app_reviews(appid: &str, key: &str) -> Option<Preview> {
	let (game, page) = join(app(appid), reviews(appid, key)).await;
	let game = game?;
	let title = format!("{} :: Reviews", game.name);
	let mut preview = Preview::new("Reviews", &title, &game.short_description, game.header_image);

	let Some(page) = page else {
		return Some(preview);
	};

	let summary = page.query_summary;
	if let Some(summary) = summary.filter(|s| s.total_reviews > 0) {
		let total = summary.total_reviews;
		let percent = (100.0 * summary.total_positive as f64 / total as f64).round();
		let count = group_digits(total);
		preview.description = format!("{} • {percent}% positive • {count} reviews", summary.review_score_desc);
		preview.details = Details::Reviews {
			game: game.name,
			rating: summary.review_score_desc,
			total,
			percent,
			recent: page.reviews.len(),
			recent_positive: page.reviews.iter().filter(|review| review.voted_up).count(),
		};
	}

	Some(preview)
}

async fn review(id: &str, player: steam::Player, appid: &str, key: &str) -> Option<Preview> {
	let matching_review = async {
		if player.communityvisibilitystate != Some(3) {
			return None;
		}

		let page = reviews(appid, key).await?;
		page.reviews.into_iter().find(|r| r.author.steamid == id)
	};

	let (game, matching) = join(app(appid), matching_review).await;
	let game = game?;
	let title = format!("{} :: Review for {}", player.personaname, game.name);

	let Some(review) = matching else {
		let fallback = Preview::new("Review", &title, "Read the review on Steam", game.header_image);
		return Some(fallback.with_icon(emojis::LINK));
	};

	let verdict = if review.voted_up {
		"Recommended"
	} else {
		"Not recommended"
	};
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
