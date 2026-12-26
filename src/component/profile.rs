use super::{
	MEDIA_GALLERY, SEPARATOR, action_row, component_payload, heading, illustrated_text, link_button,
	open_in_steam, quote, text_display,
};
use crate::{
	color::Tint,
	emojis,
	profile::{Game, Profile, activity_heading, duration, lifetime},
	text::{escape_markdown, title_link, truncate},
};
use serde_json::{Value, json};

pub fn profile_payload(profile: &Profile, origin: &str, steam: &str) -> Option<String> {
	// Keep tracking parameters out of the masked link and section buttons.
	let url = steam.split('?').next().unwrap_or(steam);
	// Try shorter bios and fewer games before omitting artwork and activity.
	let layouts = [(3, 240, true), (2, 240, true), (2, 90, true), (3, 180, false), (2, 80, false), (0, 0, false)];
	component_payload(profile.tint, layouts, |(games, bio, artwork), extra| {
		profile_container(profile, origin, url, games, bio, artwork, extra)
	})
}

fn profile_container(
	profile: &Profile,
	origin: &str,
	url: &str,
	game_limit: usize,
	bio_limit: usize,
	artwork: bool,
	extra: Option<Tint>,
) -> Vec<Value> {
	let tint = profile.tint;
	let player = &profile.player;
	let flag = profile.flag().map_or(String::new(), |flag| format!("{flag} "));
	let title = flag + &title_link(&player.personaname, url);
	let vanity = profile
		.vanity()
		.map(|name| emojis::USER.optional(extra) + &escape_markdown(name))
		.unwrap_or_default();
	let mut heading = heading(&title, &vanity);

	if let Some(message) = player.restriction() {
		heading += &format!("\n-# {}{message}", emojis::PRIVATE.optional(extra));
	} else if let Some(game) = profile.playing() {
		let name = escape_markdown(&truncate(game, 80));
		heading += &format!("\n{}Playing **{name}**", emojis::PLAYING.optional(extra));
	}

	let stats = profile.stats(extra);
	if !stats.is_empty() {
		heading += &format!("\n-# {}", stats.join(" • "));
	}

	let library = profile.library_stats(extra);
	if !library.is_empty() {
		heading += &format!("\n-# {}", library.join(" • "));
	}

	let mut components = vec![illustrated_text(heading, player.avatarfull.as_deref())];
	if let Some(bio) = profile.bio.as_ref().filter(|_| bio_limit > 0) {
		components.push(text_display(quote(&truncate(bio, bio_limit))));
	}

	if !profile.games.is_empty() && game_limit > 0 {
		components.push(json!({ "type": SEPARATOR }));

		let thumbnail = crate::covers::thumbnail(origin, &profile.games);

		components.push(compact_activity(&profile.games, game_limit, thumbnail.as_deref(), extra));
	}

	if let Some(background) = profile.background.as_ref().filter(|_| artwork) {
		components.push(json!({
			"type": MEDIA_GALLERY,
			"items": [{ "media": { "url": background }, "description": "Steam profile background" }]
		}));
	}

	if let Some(created) = profile.joined() {
		components.push(json!({ "type": SEPARATOR }));
		let calendar = emojis::CALENDAR.optional(extra);
		components.push(text_display(format!("-# {calendar}Member since <t:{created}:D>")));
	}

	let mut buttons = vec![open_in_steam(origin, tint, url, false)];
	if player.restriction().is_none() {
		buttons.push(link_button(origin, tint, "Games", emojis::GAMES, &format!("{url}games/")));
		buttons.push(link_button(origin, tint, "Inventory", emojis::INVENTORY, &format!("{url}inventory/")));
		buttons.push(link_button(origin, tint, "Workshop", emojis::WORKSHOP, &format!("{url}myworkshopfiles/")));
	}

	components.push(action_row(buttons));

	components
}

fn compact_activity(games: &[Game], limit: usize, thumbnail: Option<&str>, extra: Option<Tint>) -> Value {
	let mut text = emojis::ACTIVITY.optional(extra) + &activity_heading(games);

	for game in games.iter().take(limit) {
		let url = format!("https://store.steampowered.com/app/{}/", game.appid);
		let link = title_link(&truncate(&game.name, 42), &url);
		let played = duration(u64::from(game.playtime_2weeks));
		text += &format!("\n{link} — {played}");

		if let Some(total) = game.playtime_forever.filter(|&total| total >= game.playtime_2weeks) {
			text += &format!(" · {} total", lifetime(u64::from(total)));
		}
	}

	illustrated_text(text, thumbnail)
}
