//! Preserve query escaping on redirects and shorten only the launch button when needed.
use super::{browse, listing_id, numeric};
use worker::Url;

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
