//! Profiles and the public sections under /id/ and /profiles/.
use super::{FileSection, Route, Target, numeric, page_number, parameter, positive_id};
use worker::Url;

#[derive(Debug, PartialEq)]
pub enum UserPage<'a> {
	Reviews { page: u32 },
	Friends,
	Games,
	RecentGames,
	Achievements(&'a str),
	Inventory { appid: u32, contextid: u64, scoped: bool },
	Badges,
	Badge { badgeid: u32 },
	GameCards { appid: u32, foil: bool },
	Review(&'a str),
	Files { section: FileSection, appid: u32, page: u32 },
}

pub(super) fn route<'a>(url: &Url, name: &'a str, vanity: bool, rest: &[&'a str]) -> Option<Route<'a>> {
	let page = match rest {
		[] if vanity => return Some(Route::Profile(name)),
		[] => return Some(Route::Player(name)),
		["recommended", app] if numeric(app) => UserPage::Review(app),
		["recommended" | "reviews"] => UserPage::Reviews { page: page_number(url) },
		["friends"] => UserPage::Friends,
		["games"] if parameter(url, "tab").as_deref() == Some("recent") => UserPage::RecentGames,
		["games"] => UserPage::Games,
		["stats", id] if positive_id(id).is_some() && parameter(url, "tab").as_deref() == Some("achievements") => {
			UserPage::Achievements(id)
		}
		["inventory"] => inventory(parameter(url, "appid"), parameter(url, "contextid"))?,
		["badges"] => UserPage::Badges,
		["badges", badge] => UserPage::Badge { badgeid: positive_id(badge)? },
		["gamecards", game] => {
			let appid = positive_id(game)?;
			let foil = match parameter(url, "border").as_deref() {
				None | Some("0") => false,
				Some("1") => true,
				_ => return None,
			};
			UserPage::GameCards { appid, foil }
		}
		[path] => files(url, path)?,
		_ => return None,
	};
	Some(Route::Community(Target::UserSection { vanity, user: name, page }))
}

fn files(url: &Url, path: &str) -> Option<UserPage<'static>> {
	let mut appid = 0;
	let mut page = 1;
	let mut section = String::new();

	for (name, value) in url.query_pairs() {
		match name.as_ref() {
			"appid" if !value.is_empty() => appid = value.parse().ok()?,
			"section" if path == "myworkshopfiles" => section = value.into_owned(),
			"p" => page = value.parse::<u32>().unwrap_or(1).max(1),
			// Do not preview a user's uploads for other tabs such as subscriptions.
			"browsefilter" if !value.is_empty() && value != "myfiles" => return None,
			_ => {}
		}
	}

	let section = if path == "myworkshopfiles" {
		match section.as_str() {
			"" | "items" => FileSection::Workshop,
			"collections" => FileSection::Collection,
			"guides" => FileSection::Guides,
			_ => return None,
		}
	} else {
		FileSection::media(path)?
	};

	Some(UserPage::Files { section, appid, page })
}

// Browsers never send Steam's #appid_contextid fragment to the Worker.
// Accept an explicit query and infer the context only for known inventories.
fn inventory(appid: Option<String>, contextid: Option<String>) -> Option<UserPage<'static>> {
	let scoped = appid.is_some() || contextid.is_some();
	let appid = positive_id(appid.as_deref().unwrap_or("753"))?;
	let contextid = match contextid {
		Some(value) if numeric(&value) => value.parse::<u64>().ok().filter(|&id| id != 0)?,
		Some(_) => return None,
		None => match appid {
			753 => 6,
			730 | 440 | 570 | 252490 => 2,
			_ => return None,
		},
	};
	Some(UserPage::Inventory { appid, contextid, scoped })
}
