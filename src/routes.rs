use worker::Url;

#[derive(Debug, PartialEq)]
pub enum Route<'a> {
	Home,
	Privacy,
	File(String),
	Profile(&'a str),
	Player(&'a str),
	Community(Target<'a>),
	Redirect,
}

#[derive(Debug, PartialEq)]
pub enum Target<'a> {
	App(String, &'static str),
	UserSection { vanity: bool, user: &'a str, page: UserPage<'a> },
	Group(&'a str, &'a str),
	Discussion { owner: &'a str, name: &'a str, forum: &'a str, topic: &'a str },
	Announcement { owner: &'a str, name: &'a str, post: &'a str },
	Listing(&'a str, &'a str),
	MarketSearch(Option<String>, String),
	Workshop,
	Market,
}

#[derive(Debug, PartialEq)]
pub enum UserPage<'a> {
	Overview(&'static str),
	Review(&'a str),
	Files { section: &'static str, appid: u32, file_type: u8, page: u32 },
}

/// Normalize the path without decoding escaped separators in market names or query values.
pub fn normalize(mut url: Url) -> Url {
	url.set_fragment(None);

	if url.path().contains("//") {
		let mut path = String::new();
		for segment in url.path().split('/').filter(|part| !part.is_empty()) {
			path.push('/');
			path.push_str(segment);
		}

		if url.path().ends_with('/') {
			path.push('/');
		}

		url.set_path(&path);
	}

	// A slash appended to a copied link can land after the numeric ID.
	// Keep other fields byte-for-byte intact, including embedded URLs.
	if let Some(query) = url.query().filter(|query| query.contains('/')) {
		let fields = query.split('&').map(|field| {
			let trimmed = field.trim_end_matches('/');
			match trimmed.split_once('=') {
				Some(("id" | "appid", value)) if numeric(value) => trimmed,
				_ => field,
			}
		});
		let query = fields.collect::<Vec<_>>().join("&");
		url.set_query(Some(&query));
	}

	url
}

/// Keep route inputs in the launch button when a full URL exceeds Discord's
/// payload budget. The browser redirect still carries the complete query.
pub fn compact_destination(destination: &str) -> String {
	let source = Url::parse(destination).expect("Steam Community URL");
	let mut target = source.clone();
	target.set_query(None);

	for (name, value) in source.query_pairs() {
		let keep = match name.as_ref() {
			"id" | "appid" | "p" => numeric(&value),
			"q" => source.path().trim_end_matches('/') == "/market/search",
			"section" | "browsefilter" => source.path().trim_end_matches('/').ends_with("/myworkshopfiles"),
			_ => false,
		};

		if keep {
			target.query_pairs_mut().append_pair(&name, &value);
		}
	}

	target.into()
}

// GetUserFiles uses EPublishedFileInfoMatchingFileType filters. These differ
// from the file_type enum returned on each Workshop item.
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

	let (section, file_type) = match path {
		"screenshots" => ("Screenshots", 4),
		"images" => ("Artwork", 2),
		"videos" => ("Videos", 3),
		"myworkshopfiles" => match section.as_str() {
			"" | "items" => ("Workshop", 0),
			"collections" => ("Collection", 1),
			"guides" => ("Guides", 10),
			_ => return None,
		},
		_ => return None,
	};

	Some(UserPage::Files { section, appid, file_type, page })
}

fn numeric(value: &str) -> bool {
	!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn vanity(value: &str) -> bool {
	!value.is_empty()
		&& value
			.bytes()
			.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Changelogs are button destinations even though they have no preview.
pub fn can_open(url: &Url) -> bool {
	if let Some(id) = url.path().strip_prefix("/sharedfiles/filedetails/changelog/") {
		return numeric(id.trim_end_matches('/'));
	}

	!matches!(classify(url), Route::Home | Route::Privacy | Route::Redirect)
}

pub fn classify(url: &Url) -> Route<'_> {
	use Route::*;

	let path = &url.path()[1..];
	let segments: Vec<_> = path.strip_suffix('/').unwrap_or(path).split('/').collect();
	let parameter = |name: &str| {
		url.query_pairs()
			.find(|(key, _)| key == name)
			.map(|(_, v)| v.into_owned())
	};

	match segments.as_slice() {
		[""] if path.is_empty() => Home,
		["privacy"] => Privacy,
		["sharedfiles" | "workshop", "filedetails"] => {
			parameter("id").filter(|v| numeric(v)).map_or(Redirect, File)
		}

		["workshop"] => Community(Target::Workshop),
		["workshop", "browse"] => parameter("appid")
			.filter(|v| numeric(v))
			.map_or(Redirect, |id| Community(Target::App(id, "Workshop"))),

		["app", id] if numeric(id) => Community(Target::App(id.to_string(), "Game hub")),
		["app", id, section] if numeric(id) => {
			let label = match *section {
				"workshop" => "Workshop",
				"screenshots" => "Screenshots",
				"images" => "Artwork",
				"videos" => "Videos",
				"guides" => "Guides",
				"reviews" => "Reviews",
				"discussions" => "Discussions",
				_ => return Redirect,
			};

			Community(Target::App(id.to_string(), label))
		}

		["achievements", id] | ["stats", id, "achievements"] if numeric(id) => {
			Community(Target::App(id.to_string(), "Achievements"))
		}

		[kind, name, rest @ ..] if (*kind == "id" && vanity(name)) || (*kind == "profiles" && numeric(name)) => {
			let page = match rest {
				[] if *kind == "id" => return Profile(name),
				[] => return Player(name),
				["recommended", app] if numeric(app) => UserPage::Review(app),
				["recommended" | "reviews"] => UserPage::Overview("Reviews"),
				["friends"] => UserPage::Overview("Friends"),
				["games"] => UserPage::Overview("Games"),
				["inventory"] => UserPage::Overview("Inventory"),
				["badges"] => UserPage::Overview("Badges"),
				[path] => match files(url, path) {
					Some(page) => page,
					None => return Redirect,
				},
				_ => return Redirect,
			};

			Community(Target::UserSection { vanity: *kind == "id", user: name, page })
		}

		["groups", name] if vanity(name) => Community(Target::Group("groups", name)),
		["gid", id] if numeric(id) => Community(Target::Group("gid", id)),
		[kind, name, "announcements", "detail", post]
			if numeric(post)
				&& match *kind {
					"groups" | "games" => vanity(name),
					"ogg" => numeric(name),
					_ => false,
				} =>
		{
			Community(Target::Announcement { owner: kind, name, post })
		}

		["app", id, "discussions", forum, topic] if numeric(id) && numeric(forum) && numeric(topic) => {
			Community(Target::Discussion { owner: "ogg", name: id, forum, topic })
		}
		["groups", name, "discussions", forum, topic] if vanity(name) && numeric(forum) && numeric(topic) => {
			Community(Target::Discussion { owner: "groups", name, forum, topic })
		}

		// Steam's own discussion hub is the official game group for app 753.
		["discussions", "forum", forum, topic] if numeric(forum) && numeric(topic) => {
			Community(Target::Discussion { owner: "ogg", name: "753", forum, topic })
		}

		["market"] => Community(Target::Market),
		["market", "search"] => Community(Target::MarketSearch(
			parameter("appid").filter(|v| numeric(v)),
			parameter("q").unwrap_or_default(),
		)),
		["market", "app", id] if numeric(id) => Community(Target::App(id.to_string(), "Community Market")),
		["market", "listings", id, hash] if numeric(id) && !hash.is_empty() => {
			Community(Target::Listing(id, hash))
		}

		_ => Redirect,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn normalizes_copied_urls_without_changing_data() {
		let original =
			"https://example.org///market//listings/730//a%2Fb%23c///?q=one//two%23three&via=https://site/#42";
		let url = normalize(Url::parse(original).unwrap());

		assert_eq!(url.path(), "/market/listings/730/a%2Fb%23c/");
		assert_eq!(url.query(), Some("q=one//two%23three&via=https://site/"));
		assert!(url.fragment().is_none());
		assert_eq!(normalize(url.clone()), url);
	}

	#[test]
	fn anchors_do_not_supply_or_replace_required_ids() {
		let parse = |path: &str| normalize(Url::parse(&format!("https://example.org/{path}")).unwrap());
		let file = parse("sharedfiles//filedetails///?tracking=value&id=123//#999");
		assert_eq!(classify(&file), Route::File("123".into()));

		for path in ["sharedfiles/filedetails/#123", "workshop/filedetails/?id=12/34", "app//bad/#730"] {
			assert_eq!(classify(&parse(path)), Route::Redirect);
		}
	}

	#[test]
	fn community_routes() {
		let check = |path: &str| {
			let url = Url::parse(&format!("https://example.org/{path}")).unwrap();
			assert!(matches!(classify(&url), Route::Community(_)), "{path}");
		};

		for path in [
			"workshop/",
			"workshop/browse/?appid=730",
			"app/730",
			"app/730/discussions/0/123/",
			"achievements/730",
			"stats/730/achievements",
			"groups/steamworks/",
			"gid/123/",
			"groups/steamworks/announcements/detail/123",
			"groups/steamworks/discussions/0/123/",
			"games/Dota2/announcements/detail/123",
			"games/730/announcements/detail/123",
			"ogg/730/announcements/detail/123",
			"discussions/forum/0/123/",
			"market/",
			"market/search?q=test",
			"market/app/730",
			"market/listings/730/AK-47%20%7C%20Redline",
		] {
			check(path);
		}

		for section in ["workshop", "screenshots", "images", "videos", "guides", "reviews", "discussions"] {
			check(&format!("app/730/{section}/"));
		}

		for profile in ["id/Vendicated", "profiles/76561199091461669"] {
			for section in [
				"recommended",
				"reviews",
				"recommended/730",
				"friends",
				"games",
				"inventory",
				"badges",
				"screenshots",
				"images",
				"videos",
				"myworkshopfiles",
			] {
				check(&format!("{profile}/{section}/"));
			}
		}
	}
}
