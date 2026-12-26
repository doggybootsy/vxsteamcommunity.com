//! Render the latest policy from the same public files that serve the archives.
use std::sync::LazyLock;

use crate::{error_response, tinted_page};
use regex::Regex;
use serde::Deserialize;
use worker::{Env, Response, Result, Url};

#[derive(Deserialize)]
struct PrivacyPolicy {
	latest: String,
	policies: Vec<String>,
}

enum PrivacyPolicyVersion {
	Latest,
	Date(String)
}

async fn get_privacy_policy(version: PrivacyPolicyVersion, env: &Env, url: &Url) -> Result<Option<(String, String)>> {
	let assets = env.assets("ASSETS")?;
	let latest_path = url.join("/privacy/info")?;
	let mut manifest = assets.fetch(latest_path.as_str(), None).await?;
	if manifest.status_code() != 200 {
		return Ok(None);
	}

	let Ok(privacy_policy) = serde_json::from_str::<PrivacyPolicy>(&manifest.text().await?) else {
		return Ok(None);
	};

	let (updated_at_str, privacy_policy_date) = match version {
		PrivacyPolicyVersion::Latest => ("Last updated", &privacy_policy.latest),
		PrivacyPolicyVersion::Date(date) => ("Created at", &date.to_owned())
	};

	if !privacy_policy.policies.contains(privacy_policy_date) {
		return Ok(None)
	}

	let Some(formatted_date) = format_policy_date(privacy_policy_date) else {
		return Ok(None);
	};

	let policy_path = url.join(&format!("/privacy/{}.md", privacy_policy_date))?;
	let mut policy = assets.fetch(policy_path.as_str(), None).await?;
	if policy.status_code() != 200 {
		return Ok(None);
	}

	let markdown = policy.text().await?;
	if markdown.trim().is_empty() {
		return Ok(None);
	}

	let mut older_policies = String::new();

	for date in &privacy_policy.policies {
		if *date == privacy_policy.latest {
			continue;
		}

		let Some(formatted) = format_policy_date(date) else {
			continue;
		};

		older_policies.push_str(&format!("- [{formatted}](/privacy/{date}.md)\n"));
	}

	let mut page = format!("# Privacy Policy\n\n**{updated_at_str} {formatted_date}**\n\n{markdown}\n");
	if !older_policies.is_empty() {
		page.push_str(&format!("\n**Older policies**\n\n{older_policies}"));
	}

	Ok(Some((privacy_policy_date.to_string(), page)))
}

/// Turns a `YYYY-DD-MM` policy date into e.g. `December 24, 2026`
fn format_policy_date(date: &str) -> Option<String> {
	const MONTHS: [&str; 12] = [
		"January",
		"February",
		"March",
		"April",
		"May",
		"June",
		"July",
		"August",
		"September",
		"October",
		"November",
		"December",
	];

	let mut parts = date.split('-').map(|part| part.parse::<usize>().ok());
	let (year, day, month) = (parts.next()??, parts.next()??, parts.next()??);
	if parts.next().is_some() || !(1..=31).contains(&day) {
		return None;
	}

	let month = MONTHS.get(month.checked_sub(1)?)?;
	Some(format!("{month} {day}, {year}"))
}

pub async fn serve(env: &Env, url: &Url) -> Result<Response> {
	static PRIVACY_POLICY_DATE_REGEX: LazyLock<Regex> = LazyLock::new(|| {
		Regex::new(r"/privacy/(\d{4}-\d{2}-\d{2})").unwrap()
	});

	let privacy_policy_version = match PRIVACY_POLICY_DATE_REGEX.captures(url.path()).map(|x| x.get(1)) {
		Some(Some(date)) => PrivacyPolicyVersion::Date(date.as_str().to_string()),
		_ => PrivacyPolicyVersion::Latest
	};
	
	let Some((policy_date, markdown)) = get_privacy_policy(privacy_policy_version, env, url).await? else {
		return error_response("Privacy policy unavailable", 503);
	};

	let mut content = String::new();
	pulldown_cmark::html::push_html(&mut content, pulldown_cmark::Parser::new(&markdown));

	let html = include_str!("html/privacy.html")
		.replace("{{date}}", &policy_date)
		.replace("{{content}}", &content);

	let mut response = tinted_page(&html)?;
	let headers = response.headers_mut();

	headers.set(
		"Content-Security-Policy",
		"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'",
	)?;

	Ok(response)
}
