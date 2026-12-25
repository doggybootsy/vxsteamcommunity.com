//! Public Steam submissions from creator pages and game hubs.
use super::{Details, Preview, Submission, app};
use crate::{
	emojis,
	routes::{Browse, FileSection},
	steam,
	text::{group_digits, truncate},
};
use futures_util::future::join;
use serde::Deserialize;
use serde_json::json;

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
	fn visible_to_everyone(&self, author: Option<&str>, appid: u32) -> bool {
		self.result == 1
			&& author.is_none_or(|id| self.creator == id)
			&& self.visibility == Some(0)
			&& !self.banned
			&& (appid == 0 || self.consumer_appid == appid)
	}
}

pub(super) async fn popular(browse: Browse, key: &str) -> Option<Preview> {
	let appid = browse.appid;
	let section = browse.section.label();
	let header = async {
		if appid != 0 {
			app(&appid.to_string()).await
		} else {
			None
		}
	};
	let request = steam::unified::<Files>("IPublishedFileService/QueryFiles/v1", browse.query(), key);
	let (game, result) = join(header, request).await;
	let mut preview = if let Some(game) = game {
		let title = format!("{} :: {section}", game.name);
		Preview::new(section, &title, &game.short_description, game.header_image)
	} else if appid == 0 {
		Preview::new(section, "Steam Workshop", "Browse community creations", None).with_icon(emojis::LINK)
	} else {
		// A delisted game may still have public community files.
		let file = result
			.as_ref()
			.ok()?
			.publishedfiledetails
			.iter()
			.find(|file| file.visible_to_everyone(None, appid))?;
		let name = if file.app_name.trim().is_empty() {
			format!("App {appid}")
		} else {
			file.app_name.clone()
		};
		Preview::new(section, &format!("{name} :: {section}"), "", None)
	};
	if let Ok(files) = result {
		let empty = files.total == 0 && files.publishedfiledetails.is_empty();
		apply_files(&mut preview, files, None, appid);
		if matches!(preview.details, Details::Submissions(_)) {
			preview.description = browse.description();
			preview.description_icon = None;
		} else if empty {
			preview.description = "No public items found".to_owned();
			preview.description_icon = None;
		}
	}
	Some(preview)
}

pub(super) async fn populate_files(
	preview: &mut Preview,
	id: &str,
	appid: u32,
	kind: FileSection,
	page: u32,
	key: &str,
) {
	let query = json!({
		"steamid": id, "appid": appid, "filetype": kind as u8,
		"page": page, "numperpage": 3, "type": "myfiles", "sortmethod": "lastupdated",
		"return_vote_data": false, "return_kv_tags": false,
	});

	let result = steam::unified::<Files>("IPublishedFileService/GetUserFiles/v1", query, key).await;
	if let Ok(files) = result {
		apply_files(preview, files, Some(id), appid);
	}
}

fn apply_files(preview: &mut Preview, files: Files, author: Option<&str>, appid: u32) {
	let mut submissions = Vec::new();
	let mut scope = None;
	let mut all_public = files.total == 0 || !files.publishedfiledetails.is_empty();

	for file in files.publishedfiledetails {
		if submissions.len() == 3 {
			break;
		}
		if !file.visible_to_everyone(author, appid) {
			all_public = false;
			continue;
		}

		if author.is_some() && appid != 0 && !file.app_name.is_empty() {
			scope = Some(file.app_name.clone());
		}

		let Ok(item_id) = file.publishedfileid.parse::<u64>() else {
			continue;
		};

		if item_id == 0 {
			continue;
		}

		let title = match (file.title.trim(), preview.section) {
			("", "Screenshots") => "Screenshot",
			("", "Artwork") => "Artwork",
			("", _) => continue,
			(title, _) => title,
		};

		let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item_id}");
		if submissions.iter().any(|item: &Submission| item.url == url) {
			continue;
		}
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
			title: truncate(title, 72),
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
	if author.is_some() && all_public {
		let noun = if files.total == 1 { "item" } else { "items" };
		preview.description = format!("{} public {noun}", group_digits(files.total));
	} else if author.is_some() && !submissions.is_empty() {
		preview.description = "Recent public items".to_owned();
	}

	if !submissions.is_empty() {
		preview.details = Details::Submissions(submissions);
	}
}
