//! Public Workshop filters shared by the browse page and the game hub tabs.
use super::{FileSection, Url, positive_id};
use serde_json::{Value, json};

#[derive(Debug, PartialEq)]
pub struct Browse {
	pub appid: u32,
	pub section: FileSection,
	order: Order,
	days: u32,
	page: u32,
	search: String,
	required: Vec<String>,
	excluded: Vec<String>,
}

// EPublishedFileQueryType, distinct from Steam's file type filters.
#[derive(Debug, PartialEq, Clone, Copy)]
#[repr(u8)]
enum Order {
	TopRated = 0,
	Recent = 1,
	Trending = 3,
	Subscribed = 9,
	Relevant = 12,
	Updated = 21,
}

pub(super) fn is_filter(name: &str) -> bool {
	matches!(
		name,
		"section"
			| "browsefilter"
			| "browsesort"
			| "actualsort"
			| "days"
			| "searchtext"
			| "requiredtags[]"
			| "excludedtags[]"
	)
}

impl Browse {
	pub(super) fn parse(url: &Url, appid: u32, mut section: FileSection) -> Option<Self> {
		let mut order = None;
		let mut days = 7;
		let mut page = 1;
		let mut search = String::new();
		let (mut required, mut excluded) = (Vec::new(), Vec::new());
		for (name, value) in url.query_pairs().filter(|(_, value)| !value.is_empty()) {
			match name.as_ref() {
				"section" if section == FileSection::Workshop => match value.as_ref() {
					"collections" => section = FileSection::Collection,
					"items" | "readytouseitems" => {}
					_ => return None,
				},
				"browsefilter" | "browsesort" | "actualsort" => {
					order = Some(match value.as_ref() {
						"trend" | "mostpopular" => Order::Trending,
						"mostrecent" => Order::Recent,
						"toprated" => Order::TopRated,
						"mostsubscribed" => Order::Subscribed,
						"lastupdated" => Order::Updated,
						"textsearch" | "relevance" => Order::Relevant,
						// Never show public trends for a personalized feed.
						_ => return None,
					});
				}
				"days" => days = positive_id(&value).unwrap_or(7),
				"p" => page = positive_id(&value).unwrap_or(1),
				"searchtext" => {
					if value.len() > 256 {
						return None;
					}
					search = value.trim().to_owned();
				}
				"requiredtags[]" | "excludedtags[]" => {
					if value.len() > 128 || required.len() + excluded.len() >= 12 {
						return None;
					}
					let tags = if name == "requiredtags[]" {
						&mut required
					} else {
						&mut excluded
					};
					tags.push(value.into_owned());
				}
				_ => {}
			}
		}
		let order = order.unwrap_or(if search.is_empty() {
			Order::Trending
		} else {
			Order::Relevant
		});
		Some(Self { appid, section, order, days, page, search, required, excluded })
	}

	pub fn query(&self) -> Value {
		let mut query = json!({
			"query_type": self.order as u8, "appid": self.appid, "filetype": self.section as u8,
			"page": self.page, "numperpage": if self.page == 1 { 3 } else { 30 }, "return_details": true,
		});
		if self.order == Order::Trending {
			query["days"] = self.days.into();
		}
		if !self.search.is_empty() {
			query["search_text"] = json!(self.search);
		}
		if !self.required.is_empty() {
			query["requiredtags"] = json!(self.required);
		}
		if !self.excluded.is_empty() {
			query["excludedtags"] = json!(self.excluded);
		}
		query
	}

	pub fn description(&self) -> String {
		let mut parts = vec![match self.order {
			Order::Trending if self.days == 7 => "Trending this week".to_owned(),
			Order::Trending if self.days == 1 => "Trending today".to_owned(),
			Order::Trending => format!("Trending over {} days", self.days),
			Order::Updated => "Recently updated".to_owned(),
			Order::Recent => "Most recent".to_owned(),
			Order::TopRated => "Top rated".to_owned(),
			Order::Subscribed => "Most subscribed".to_owned(),
			Order::Relevant => "Most relevant".to_owned(),
		}];
		if !self.search.is_empty() {
			parts.push(format!("Search for {}", self.search));
		}
		if !self.required.is_empty() {
			parts.push(self.required.join(", "));
		}
		if self.page > 1 {
			parts.push(format!("Page {}", self.page));
		}
		crate::text::truncate(&parts.join(" • "), 180)
	}
}
