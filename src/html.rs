//! Worker pages share one document. Rust checks each template's named slots at
//! compile time. Values inserted into a slot are never parsed as another template.
use crate::{
	color::{Tint, random_tint},
	component::Payload,
	text::{escape_html, push_escaped_html},
};
use std::fmt::{Display, Write};
use worker::{Response, Result, Url};

const NOINDEX: &str = include_str!("html/noindex.html");

fn render_page(title: &str, tint: Tint, head: impl Display, content: impl Display) -> String {
	format!(
		include_str!("html/base.html"),
		title = escape_html(title),
		tint = tint.rgb,
		head = head,
		styles = include_str!("html/site.css"),
		content = content,
	)
}

// Each visit to a local page picks a new color. Embeds instead use the card color
// and have their own cache policy.
fn local_page(title: &str, head: &str, content: impl Display) -> Result<Response> {
	let html = render_page(title, random_tint(), head, content);
	let mut response = Response::from_html(html)?;
	response.headers_mut().set("Cache-Control", "no-store")?;
	Ok(response)
}

pub fn home() -> Result<Response> {
	local_page("vxsteamcommunity.com", "", include_str!("html/www.html"))
}

pub fn open(steam: &Url) -> Result<Response> {
	local_page(
		"Open in Steam",
		NOINDEX,
		format_args!(include_str!("html/open.html"), destination = escape_html(steam.as_str())),
	)
}

pub fn privacy(date: &str, content: &str) -> Result<Response> {
	let title = format!("Privacy policy · {date} · vxsteamcommunity.com");
	let mut response = local_page(&title, "", format_args!(include_str!("html/privacy.html"), content = content))?;
	response.headers_mut().set(
		"Content-Security-Policy",
		"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'",
	)?;
	Ok(response)
}

pub fn error(message: &str, status: u16) -> Result<Response> {
	let content = format_args!(include_str!("html/error.html"), status = status, message = escape_html(message));
	Ok(local_page(message, NOINDEX, content)?.with_status(status))
}

pub fn embed(title: &str, steam: &str, tint: Tint, meta: Meta, payload: Option<Payload>) -> String {
	let steam_url = escape_html(steam);
	// The component serializer has already escaped '<' for the script context.
	// If the card exceeds Discord's limits, leave the entire script out.
	let discord = payload
		.map(|p| format!(include_str!("html/discord.html"), payload = p.json))
		.unwrap_or_default();
	
	render_page(
		title,
		tint,
		format_args!(
			include_str!("html/embed-head.html"),
			steam_url = steam_url,
			meta = meta.0,
			discord = discord
		),
		format_args!(include_str!("html/embed.html"), steam_url = steam_url),
	)
}

/// Keep repeated fields in insertion order, especially Open Graph gallery images.
#[derive(Default)]
pub struct Meta(String);

impl Meta {
	pub fn add(&mut self, key: &'static str, content: &str) {
		if content.is_empty() {
			return;
		}
		let attribute = if key.starts_with("og:") || key.starts_with("article:") {
			"property"
		} else {
			"name"
		};
		if !self.0.is_empty() {
			self.0.push_str("\n\t\t");
		}
		write!(self.0, r#"<meta {attribute}="{key}" content=""#).unwrap();
		push_escaped_html(&mut self.0, content);
		self.0.push_str("\">");
	}
}
