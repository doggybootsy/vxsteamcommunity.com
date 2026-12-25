//! Recent earned badges and Steam level progress.
use super::{Details, Preview, app};
use crate::{
	emojis,
	profile::{self, EarnedBadge},
	routes::UserPage,
	text::group_digits,
};
use futures_util::future::join_all;
use std::cmp::Reverse;

pub struct Badge {
	pub name: String,
	pub url: String,
	pub image: Option<String>,
	pub level: u32,
	pub xp: Option<u64>,
	pub updated: u32,
	pub foil: bool,
}

fn badge_stats(data: &profile::Badges) -> String {
	let mut stats = Vec::new();
	if let Some(level) = data.player_level {
		stats.push(format!("Level {level}"));
	}
	if let Some(badges) = &data.badges {
		stats.push(profile::count_label(badges.len() as u64, "badge"));
	}
	if let Some(xp) = data.player_xp {
		stats.push(format!("{} XP", group_digits(xp)));
	}
	if let Some(remaining) = data.player_xp_needed_to_level_up.filter(|&xp| xp > 0) {
		stats.push(format!("{} XP to next level", group_digits(remaining)));
	}
	stats.join(" • ")
}

// Steam uses the same badge ID for Years of Service and game trading cards.
// Match the app first, and only construct known Steam artwork paths.
async fn badge(id: &str, item: EarnedBadge) -> Badge {
	let profile = format!("https://steamcommunity.com/profiles/{id}");
	let foil = item.appid != 0 && item.border_color == 1;
	let (name, url, image) = if item.appid != 0 {
		let appid = item.appid;
		let border = if foil { "?border=1" } else { "" };
		let url = format!("{profile}/gamecards/{appid}/{border}");
		match app(&appid.to_string()).await {
			Some(game) => (game.name, url, game.header_image.filter(|url| url.starts_with("https://"))),
			None => (format!("Game badge #{appid}"), url, None),
		}
	} else {
		let level = item.level;
		let (name, path) = match item.badgeid {
			1 => ("Years of Service".to_owned(), Some(format!("02_years/steamyears{level}_80.png"))),
			2 => (
				"Steam Community".to_owned(),
				(level <= 3).then(|| format!("01_community/community{level:02}_80.png")),
			),
			13 => ("Game Collector".to_owned(), None),
			_ => (format!("Community badge #{}", item.badgeid), None),
		};
		let image =
			path.map(|path| format!("https://community.fastly.steamstatic.com/public/images/badges/{path}"));
		(name, format!("{profile}/badges/{}", item.badgeid), image)
	};
	Badge { name, url, image, level: item.level, xp: item.xp, updated: item.completion_time, foil }
}

pub(super) async fn populate(preview: &mut Preview, id: &str, page: UserPage<'_>, key: &str) {
	let single = !matches!(page, UserPage::Badges);
	if single {
		preview.description = match page {
			UserPage::GameCards { .. } => "View game cards on Steam",
			_ => "View badge on Steam",
		}
		.to_owned();
		preview.description_icon = Some(emojis::LINK);
	}
	let Some(data) = profile::badges(id, key).await else {
		return;
	};
	if !single {
		preview.description = badge_stats(&data);
	}
	let mut earned = data.badges.unwrap_or_default();
	earned.retain(|item| {
		item.badgeid != 0
			&& item.level != 0
			&& match page {
				UserPage::Badges => true,
				UserPage::Badge { badgeid } => item.appid == 0 && item.badgeid == badgeid,
				UserPage::GameCards { appid, foil } => item.appid == appid && item.border_color == u32::from(foil),
				_ => false,
			}
	});
	earned.sort_by_key(|item| Reverse(item.completion_time));
	if single {
		if let Some(item) = earned.into_iter().next() {
			let row = badge(id, item).await;
			preview.description = if row.foil { "Earned foil badge" } else { "Earned badge" }.to_owned();
			preview.description_icon = None;
			preview.details = Details::Badges(vec![row]);
		}
	} else if !earned.is_empty() {
		let rows = join_all(earned.into_iter().take(3).map(|item| badge(id, item))).await;
		preview.details = Details::Badges(rows);
	}
}
