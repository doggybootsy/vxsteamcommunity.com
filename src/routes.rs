use worker::Url;

#[derive(Debug, PartialEq)]
pub enum Route<'a> {
	Home,
	File(String),
	Profile(&'a str),
	Player(&'a str),
	Community(Target<'a>),
	Redirect,
}

#[derive(Debug, PartialEq)]
pub enum Target<'a> {
	App(String, &'static str),
	UserSection { vanity: bool, user: &'a str, section: &'static str, review: Option<&'a str> },
	Group(&'a str, &'a str),
	Discussion { owner: &'a str, name: &'a str, forum: &'a str, topic: &'a str },
	Announcement { owner: &'a str, name: &'a str, post: &'a str },
	Listing(&'a str, &'a str),
	MarketSearch(Option<String>, String),
	Workshop,
	Market,
}

fn numeric(value: &str) -> bool {
	!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn vanity(value: &str) -> bool {
	!value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn classify(url: &Url) -> Route<'_> {
	use Route::*;
	let path = &url.path()[1..];
	let segments: Vec<_> = path.strip_suffix('/').unwrap_or(path).split('/').collect();
	let parameter = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, v)| v.into_owned());
	match segments.as_slice() {
		[""] if path.is_empty() => Home,
		["sharedfiles" | "workshop", "filedetails"] => {
			parameter("id").filter(|v| numeric(v)).map_or(Redirect, File)
		}
		["workshop"] => Community(Target::Workshop),
		["workshop", "browse"] => {
			parameter("appid").filter(|v| numeric(v)).map_or(Redirect, |id| Community(Target::App(id, "Workshop")))
		}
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
			let (section, review) = match rest {
				[] if *kind == "id" => return Profile(name),
				[] => return Player(name),
				["recommended", app] if numeric(app) => ("Review", Some(*app)),
				["friends"] => ("Friends", None),
				["games"] => ("Games", None),
				["inventory"] => ("Inventory", None),
				["badges"] => ("Badges", None),
				["screenshots"] => ("Screenshots", None),
				["images"] => ("Artwork", None),
				["videos"] => ("Videos", None),
				["myworkshopfiles"] => ("Workshop", None),
				_ => return Redirect,
			};
			Community(Target::UserSection { vanity: *kind == "id", user: name, section, review })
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
