//! Parse supported Steam links once for both previews and launch buttons.
//! Keep the original query encoding for links that pass through to Steam.
mod browse;
pub use browse::Browse;
use worker::Url;

#[derive(Debug, PartialEq)]
pub enum Route<'a> {
	File(String),
	Profile(&'a str),
	Player(&'a str),
	Community(Target<'a>),
}

#[derive(Debug, PartialEq)]
pub enum Target<'a> {
	GameHub(&'a str),
	AppReviews(&'a str),
	AppDiscussions(&'a str, &'a str),
	GroupDiscussions { owner: &'a str, name: &'a str, forum: &'a str },
	Achievements(&'a str),
	MarketApp(&'a str),
	UserSection { vanity: bool, user: &'a str, page: UserPage<'a> },
	Group(&'a str, &'a str),
	Discussion { owner: &'a str, name: &'a str, forum: &'a str, topic: &'a str },
	Announcements { owner: &'a str, name: &'a str },
	Announcement { owner: &'a str, name: &'a str, post: &'a str },
	Listing { appid: &'a str, hash: &'a str, detail: Option<String> },
	MarketSearch(Option<String>, String),
	Changelog { file: &'a str, page: u32 },
	PopularFiles(Browse),
	Market,
}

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

// GetUserFiles and QueryFiles use EPublishedFileInfoMatchingFileType filters. These differ
// from the file_type enum returned on each Workshop item.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub enum FileSection {
	Workshop = 0,
	Collection = 1,
	Artwork = 2,
	Videos = 3,
	Screenshots = 4,
	Guides = 10,
}

impl FileSection {
	pub fn label(self) -> &'static str {
		match self {
			Self::Workshop => "Workshop",
			Self::Collection => "Collection",
			Self::Artwork => "Artwork",
			Self::Videos => "Videos",
			Self::Screenshots => "Screenshots",
			Self::Guides => "Guides",
		}
	}

	fn media(path: &str) -> Option<Self> {
		match path {
			"images" => Some(Self::Artwork),
			"videos" => Some(Self::Videos),
			"screenshots" => Some(Self::Screenshots),
			_ => None,
		}
	}
}

/// The preview and /open/ handlers share the same allowlist.
pub fn classify(url: &Url) -> Option<Route<'_>> {
	use Route::*;

	let path = &url.path()[1..];
	// No supported route has more than five path segments.
	let mut segments = [""; 5];
	let mut count = 0;
	for segment in path.strip_suffix('/').unwrap_or(path).split('/') {
		*segments.get_mut(count)? = segment;
		count += 1;
	}
	let parameter = |name: &str| {
		url.query_pairs()
			.find(|(key, _)| key == name)
			.map(|(_, v)| v.into_owned())
	};
	let browse =
		|appid, section| Browse::parse(url, appid, section).map(|query| Community(Target::PopularFiles(query)));
	let page = || parameter("p").and_then(|p| positive_id(&p)).unwrap_or(1);

	Some(match &segments[..count] {
		["sharedfiles" | "workshop", "filedetails"] => File(parameter("id").filter(|v| numeric(v))?),
		["sharedfiles", "filedetails", "changelog", file] if numeric(file) => {
			Community(Target::Changelog { file, page: page() })
		}

		["workshop"] => browse(0, FileSection::Workshop)?,
		["workshop", "browse"] => browse(positive_id(&parameter("appid")?)?, FileSection::Workshop)?,

		["app", id] if numeric(id) => Community(Target::GameHub(id)),
		["app", id, path] if numeric(id) => {
			let section = match *path {
				"reviews" => return Some(Community(Target::AppReviews(id))),
				"discussions" => return Some(Community(Target::AppDiscussions(id, "0"))),
				"workshop" => FileSection::Workshop,
				"guides" => FileSection::Guides,
				_ => FileSection::media(path)?,
			};
			browse(positive_id(id)?, section)?
		}

		["achievements", id] | ["stats", id, "achievements"] if numeric(id) => Community(Target::Achievements(id)),

		[kind, name, rest @ ..] if (*kind == "id" && vanity(name)) || (*kind == "profiles" && numeric(name)) => {
			let page = match rest {
				[] if *kind == "id" => return Some(Profile(name)),
				[] => return Some(Player(name)),
				["recommended", app] if numeric(app) => UserPage::Review(app),
				["recommended" | "reviews"] => UserPage::Reviews { page: page() },
				["friends"] => UserPage::Friends,
				["games"] if parameter("tab").as_deref() == Some("recent") => UserPage::RecentGames,
				["games"] => UserPage::Games,
				["stats", id]
					if positive_id(id).is_some() && parameter("tab").as_deref() == Some("achievements") =>
				{
					UserPage::Achievements(id)
				}
				["inventory"] => inventory(parameter("appid"), parameter("contextid"))?,
				["badges"] => UserPage::Badges,
				["badges", badge] => UserPage::Badge { badgeid: positive_id(badge)? },
				["gamecards", game] => {
					let appid = positive_id(game)?;
					let foil = match parameter("border").as_deref() {
						None | Some("0") => false,
						Some("1") => true,
						_ => return None,
					};
					UserPage::GameCards { appid, foil }
				}
				[path] => files(url, path)?,
				_ => return None,
			};

			Community(Target::UserSection { vanity: *kind == "id", user: name, page })
		}

		[owner, name] if group(owner, name) => Community(Target::Group(owner, name)),
		[owner, name, "announcements"] if announcement_owner(owner, name) => {
			Community(Target::Announcements { owner, name })
		}
		[owner, name, "announcements", "detail", post] if numeric(post) && announcement_owner(owner, name) => {
			Community(Target::Announcement { owner, name, post })
		}

		["app", id, "discussions", forum] if numeric(id) && numeric(forum) => {
			Community(Target::AppDiscussions(id, forum))
		}
		["app", id, "discussions", forum, topic] if numeric(id) && numeric(forum) && numeric(topic) => {
			Community(Target::Discussion { owner: "ogg", name: id, forum, topic })
		}
		[owner, name, "discussions"] if group(owner, name) => {
			Community(Target::GroupDiscussions { owner, name, forum: "0" })
		}
		[owner, name, "discussions", forum] if group(owner, name) && numeric(forum) => {
			Community(Target::GroupDiscussions { owner, name, forum })
		}
		[owner, name, "discussions", forum, topic] if group(owner, name) && numeric(forum) && numeric(topic) => {
			Community(Target::Discussion { owner, name, forum, topic })
		}

		// Steam's own discussion hub is the official game group for app 753.
		["discussions", "forum", forum] if numeric(forum) => {
			Community(Target::GroupDiscussions { owner: "ogg", name: "753", forum })
		}
		["discussions", "forum", forum, topic] if numeric(forum) && numeric(topic) => {
			Community(Target::Discussion { owner: "ogg", name: "753", forum, topic })
		}

		["market"] => Community(Target::Market),
		["market", "search"] => Community(Target::MarketSearch(
			parameter("appid").filter(|v| numeric(v)),
			parameter("q").unwrap_or_default(),
		)),
		["market", "app", id] if numeric(id) => Community(Target::MarketApp(id)),
		["market", "listings", appid, hash] if numeric(appid) && !hash.is_empty() => {
			// Steam listing IDs exceed JavaScript's safe integer range. Preserve the decimal string.
			let detail = parameter("detail")
				.filter(|id| listing_id(id) && parameter("appid").as_deref().is_none_or(|app| app == *appid));
			Community(Target::Listing { appid, hash, detail })
		}

		_ => return None,
	})
}

impl Route<'_> {
	/// Steam selects a specific inventory with a fragment. Keep the query
	/// for launch buttons and restore the fragment on both destinations.
	pub fn inventory_fragment(&self) -> Option<String> {
		if let Self::Community(Target::UserSection {
			page: UserPage::Inventory { appid, contextid, scoped: true },
			..
		}) = self
		{
			Some(format!("{appid}_{contextid}"))
		} else {
			None
		}
	}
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

fn numeric(value: &str) -> bool {
	!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn positive_id(value: &str) -> Option<u32> {
	value.parse::<u32>().ok().filter(|&id| numeric(value) && id != 0)
}

fn listing_id(value: &str) -> bool {
	numeric(value) && value.parse::<u64>().is_ok_and(|id| id > 0)
}

fn group(owner: &str, name: &str) -> bool {
	(owner == "groups" && vanity(name)) || (owner == "gid" && numeric(name))
}

fn announcement_owner(owner: &str, name: &str) -> bool {
	group(owner, name) || (owner == "games" && vanity(name)) || (owner == "ogg" && numeric(name))
}

pub(crate) fn vanity(value: &str) -> bool {
	!value.is_empty()
		&& value
			.bytes()
			.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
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

	// Discard retired color settings on old links before building Steam URLs.
	strip_query_fields(&mut url, |field| {
		let key = field.split_once('=').map_or(field, |(key, _)| key);
		let name = percent_encoding::percent_decode_str(key).decode_utf8_lossy();
		matches!(name.as_ref(), "tint" | "ytbg")
	});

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

/// Strip the local debugging switch without re-encoding Steam's query or changing duplicate filters.
pub fn take_json_format(url: &mut Url) -> bool {
	strip_query_fields(url, |field| field == "format=json")
}

/// Remove VX-only fields while preserving Steam's original escaping and filter order.
fn strip_query_fields(url: &mut Url, remove: impl Fn(&str) -> bool) -> bool {
	let Some(query) = url.query().filter(|q| q.split('&').any(&remove)) else {
		return false;
	};

	let query = query
		.split('&')
		.filter(|field| !remove(field))
		.collect::<Vec<_>>()
		.join("&");
	url.set_query((!query.is_empty()).then_some(&query));
	true
}

/// Keep route inputs in the launch button when a full URL exceeds Discord's
/// payload budget. The browser redirect still carries the complete query.
pub fn compact_destination(destination: &str) -> String {
	let source = Url::parse(destination).expect("Steam Community URL");
	let mut target = source.clone();
	target.set_query(None);

	let path = source.path().trim_end_matches('/');
	for (name, value) in source.query_pairs() {
		let keep = match name.as_ref() {
			"id" | "appid" | "p" => numeric(&value),
			"contextid" => path.ends_with("/inventory") && numeric(&value),
			"detail" => path.starts_with("/market/listings/") && listing_id(&value),
			"tab" => {
				(path.ends_with("/games") && value == "recent")
					|| (path.contains("/stats/") && value == "achievements")
			}
			"border" => path.contains("/gamecards/") && value == "1",
			"q" => path == "/market/search",
			"section" | "browsefilter" if path.ends_with("/myworkshopfiles") => true,
			_ if path.starts_with("/workshop") || path.starts_with("/app/") => browse::is_filter(&name),
			_ => false,
		};

		if keep {
			target.query_pairs_mut().append_pair(&name, &value);
		}
	}

	target.into()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn market_details_belong_to_the_selected_app_and_survive_compaction() {
		let base = "https://steamcommunity.com/market/listings/730/G18FD0320B8043003";
		let detail = "8564351696217783986";
		let url = Url::parse(&format!("{base}?appid=730&detail={detail}&via=chat")).unwrap();
		assert_eq!(
			classify(&url).unwrap(),
			Route::Community(Target::Listing {
				appid: "730",
				hash: "G18FD0320B8043003",
				detail: Some(detail.into())
			})
		);
		assert_eq!(compact_destination(url.as_str()), format!("{base}?appid=730&detail={detail}"));

		for query in ["appid=440&detail=12", "detail=0", "detail=%2B3", "detail=18446744073709551616"] {
			let url = Url::parse(&format!("{base}?{query}")).unwrap();
			assert!(matches!(classify(&url), Some(Route::Community(Target::Listing { detail: None, .. }))));
		}
	}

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
		assert_eq!(classify(&file).unwrap(), Route::File("123".into()));

		for path in ["sharedfiles/filedetails/#123", "workshop/filedetails/?id=12/34", "app//bad/#730"] {
			assert_eq!(classify(&parse(path)), None);
		}
	}

	#[test]
	fn documented_previews_are_routable_and_launchable() {
		let routes = include_str!("../routes.md");
		let mut covered = 0;
		for line in routes
			.lines()
			.filter(|line| line.starts_with('|') && line.contains("🟢 Full"))
		{
			let template = line.split('`').nth(1).expect("a path in each coverage row");
			for (user, group) in [
				("id/Workshop_Creator", "groups/steamworks"),
				("profiles/76561199091461669", "gid/103582791433666425"),
			] {
				let path = template
					.replace("{user}", user)
					.replace("groups/{vanity}", group)
					.replace("{vanity}", "Workshop_Creator")
					.replace("{steamid64}", "76561199091461669")
					.replace("{groupid}", "103582791433666425")
					.replace("{market_hash_name}", "Item%20%7C%20Name%2FTest")
					.replace("{listingid}", "8564351696217783986")
					.replace("{appidOrVanity}", "CSGO")
					.replace("{appid}", "730")
					.replace("{contextid}", "2")
					.replace("{forumid}", "0")
					.replace("{topicid}", "42")
					.replace("{fileid}", "123")
					.replace("{badgeid}", "1")
					.replace("{gid}", "456");
				assert!(!path.contains('{'), "unexpanded route in {path}");
				let url = normalize(Url::parse(&format!("https://example.org{path}")).unwrap());
				assert!(classify(&url).is_some(), "no preview for {path}");
				let compact = Url::parse(&compact_destination(url.as_str())).unwrap();
				assert_eq!(classify(&compact), classify(&url), "shortening changed {path}");
			}
			covered += 1;
		}
		assert!(covered > 0, "no preview rows found in routes.md");
	}

	#[test]
	fn community_routes() {
		let check = |path: &str| {
			let url = Url::parse(&format!("https://example.org/{path}")).unwrap();
			assert!(matches!(classify(&url), Some(Route::Community(_))), "{path}");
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
