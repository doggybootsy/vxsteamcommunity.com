//! Aggregate public friendship ages without retaining account identifiers.
use super::{Details, Preview};
use crate::{profile, text::iso_date};

#[derive(Default)]
pub struct Summary {
	pub oldest_year: String,
	pub under_one: u64,
	pub one_to_five: u64,
	pub five_plus: u64,
	pub unknown: u64,
}

pub(super) async fn populate(preview: &mut Preview, id: &str, key: &str) {
	let Some(friends) = profile::friends(id, key).await else {
		return;
	};
	let count = friends.len() as u64;
	preview.description = profile::count_label(count, "friend");

	let now = worker::Date::now().as_millis() / 1000;
	let mut summary = Summary::default();
	let mut oldest = u32::MAX;
	const YEAR: u64 = 31_557_600;
	for friend in friends {
		let Some(since) = friend.friend_since.filter(|&time| time > 0 && u64::from(time) <= now) else {
			summary.unknown += 1;
			continue;
		};
		oldest = oldest.min(since);
		match (now - u64::from(since)) / YEAR {
			0 => summary.under_one += 1,
			1..=4 => summary.one_to_five += 1,
			_ => summary.five_plus += 1,
		}
	}
	if summary.unknown < count {
		summary.oldest_year = iso_date(oldest)[..4].to_string();
		preview.details = Details::Friends(summary);
	}
}
