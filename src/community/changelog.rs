//! Steam's public Change Notes tab uses the update timestamp as each note's anchor.
use super::{
	Details, Preview,
	html::{self, Page, first, selector},
};
use crate::{
	profile::count_label,
	text::{html_text, truncate},
};

pub struct Change {
	pub timestamp: u32,
	pub author: String,
	pub note: String,
}

pub(super) async fn fetch(file: &str, page: u32) -> Option<Preview> {
	let path = format!("sharedfiles/filedetails/changelog/{file}");
	let Page::Public(document) = html::fetch(&format!("{path}?l=english&p={page}")).await else {
		return None;
	};
	let root = document.root_element();
	let tab = first(root, ".sharedfiles_tabs_ctn a.sectionTab.active.changelog")?;
	if tab.attr("href")?.trim_end_matches('/') != format!("https://steamcommunity.com/{path}") {
		return None;
	}
	let title = html_text(first(root, ".workshopItemTitle")?);
	if title.is_empty() {
		return None;
	}

	let mut changes = Vec::new();
	for row in document.select(&selector("#profileBlock .changeLogCtn")) {
		let Some(content) = first(row, "p[id]") else { continue };
		let Some(timestamp) = content
			.attr("id")
			.and_then(|s| s.parse::<u32>().ok())
			.filter(|&t| t > 0)
		else {
			continue;
		};
		let author = first(row, ".changelog.author a").map(html_text).unwrap_or_default();
		let note = html_text(content);
		changes.push(Change { timestamp, author: truncate(&author, 64), note: truncate(&note, 360) });
		if changes.len() == 3 {
			break;
		}
	}
	let total = html::count(&document);
	if changes.is_empty() && total != Some(0) {
		return None;
	}
	let mut description = total.map(|n| count_label(n, "update")).unwrap_or_default();
	if page > 1 {
		if !description.is_empty() {
			description += " • ";
		}
		description += &format!("Page {page}");
	}
	let mut preview = Preview::new("Change notes", "Change notes", &description, None).with_context(&title);
	preview.details = Details::Changelog(changes);
	Some(preview)
}
