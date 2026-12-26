use super::{CACHE_SECONDS, Details, Preview, app, top_rows};
use crate::{
	steam,
	text::{group_digits, truncate},
};
use futures_util::future::join;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Deserialize)]
struct GameAchievements {
	achievements: Vec<Achievement>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Achievement {
	internal_name: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub localized_name: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub localized_desc: String,
	pub icon: Option<String>,
	#[serde(rename = "player_percent_unlocked", deserialize_with = "unlock_rate")]
	pub percent: Option<f64>,
	#[serde(skip)]
	pub unlocked_at: Option<u32>,
	hidden: bool,
	archived: bool,
}

#[derive(Deserialize)]
struct PlayerResponse {
	playerstats: PlayerStats,
}

#[derive(Deserialize)]
struct PlayerStats {
	success: bool,
	#[serde(rename = "steamID")]
	steamid: String,
	#[serde(rename = "gameName", default, deserialize_with = "crate::text::steam_text")]
	game: String,
	achievements: Vec<PlayerAchievement>,
}

#[derive(Deserialize)]
struct PlayerAchievement {
	apiname: String,
	achieved: u8,
	unlocktime: Option<u32>,
}

// GetGameAchievements sends percentages as strings. Missing rates aren't zeroes.
fn unlock_rate<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<f64>, D::Error> {
	let rate = match Value::deserialize(input)? {
		Value::String(raw) => raw.parse().ok(),
		Value::Number(raw) => raw.as_f64(),
		_ => None,
	};
	Ok(rate.filter(|n| (0.0..=100.0).contains(n)))
}

async fn metadata(appid: u32, key: &str) -> Option<Vec<Achievement>> {
	let query = json!({ "appid": appid, "language": "english" });
	let result: GameAchievements = steam::unified("IPlayerService/GetGameAchievements/v1", query, key)
		.await
		.ok()?;
	Some(result.achievements.into_iter().filter(|item| !item.archived).collect())
}

pub(super) async fn fetch(id: &str, key: &str) -> Option<Preview> {
	let appid = id.parse::<u32>().ok()?;
	let (game, result) = join(app(id), metadata(appid, key)).await;
	let mut preview = if let Some(game) = game {
		Preview::new("Achievements", "Achievements", &game.short_description, game.header_image)
			.with_context(&game.name)
	} else {
		if result.as_ref()?.is_empty() {
			return None;
		}
		Preview::new("Achievements", "Achievements", "", None).with_context(&format!("App {appid}"))
	};
	let Some(mut achievements) = result else {
		return Some(preview);
	};

	let total = achievements.len();
	let noun = if total == 1 { "achievement" } else { "achievements" };
	preview.description = format!("{} {noun}", group_digits(total as u64));

	// Count secret achievements, but don't reveal their names, icons or descriptions.
	achievements.retain(|item| !item.hidden && !item.localized_name.trim().is_empty());
	if achievements.iter().any(|item| item.percent.is_some()) {
		let ranked = achievements.into_iter().filter(|item| item.percent.is_some());
		achievements = top_rows(ranked, 3, |a, b| a.percent < b.percent);
		preview.description.push_str(" • Rarest public unlocks");
	}
	add_rows(&mut preview, appid, achievements);
	Some(preview)
}

pub(super) async fn player(preview: &mut Preview, id: &str, appid: &str, key: &str) {
	let Ok(game_id) = appid.parse::<u32>() else { return };
	if key.is_empty() || game_id == 0 {
		return;
	}
	let params = [("key", key), ("steamid", id), ("appid", appid), ("l", "english")];
	let Ok(response) =
		steam::api::<PlayerResponse>("ISteamUserStats/GetPlayerAchievements/v1", &params, CACHE_SECONDS).await
	else {
		return;
	};
	let stats = response.playerstats;
	if !stats.success || stats.steamid != id || stats.achievements.is_empty() {
		return;
	}
	let Some(achievements) = metadata(game_id, key).await else {
		return;
	};

	// Only match Steam's stable IDs. Never expose raw API names, descriptions or
	// timestamps from records whose visibility we cannot verify.
	let mut progress: HashMap<_, _> = stats
		.achievements
		.into_iter()
		.filter(|entry| !entry.apiname.is_empty() && entry.achieved <= 1)
		.map(|entry| (entry.apiname, (entry.achieved == 1, entry.unlocktime)))
		.collect();
	let mut total = 0;
	let mut unlocked = 0;
	let mut recent = Vec::new();
	for mut item in achievements {
		let Some((achieved, time)) = progress.remove(&item.internal_name) else { continue };
		total += 1;
		if achieved {
			unlocked += 1;
			if !item.hidden && !item.localized_name.trim().is_empty() {
				item.unlocked_at = time.filter(|&t| t > 0);
				recent.push(item);
			}
		}
	}
	if total == 0 {
		return;
	}
	let game = if stats.game.trim().is_empty() {
		format!("App {game_id}")
	} else {
		stats.game
	};
	preview.title = truncate(&format!("{} for {game}", preview.title), 200);
	let noun = if total == 1 { "achievement" } else { "achievements" };
	preview.description = format!("{} of {} {noun} unlocked", group_digits(unlocked), group_digits(total));
	let recent = top_rows(recent, 3, |a, b| a.unlocked_at > b.unlocked_at);
	add_rows(preview, game_id, recent);
}

fn add_rows(preview: &mut Preview, appid: u32, mut achievements: Vec<Achievement>) {
	achievements.truncate(3);
	for item in &mut achievements {
		item.icon = item
			.icon
			.take()
			.filter(|file| {
				(file.ends_with(".jpg") || file.ends_with(".png"))
					&& file.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
			})
			.map(|file| {
				format!("https://shared.fastly.steamstatic.com/community_assets/images/apps/{appid}/{file}")
			});
	}
	if !achievements.is_empty() {
		preview.details = Details::Achievements(achievements);
	}
}
