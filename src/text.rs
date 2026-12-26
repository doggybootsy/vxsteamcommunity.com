use regex::{Captures, Regex};
use std::{borrow::Cow, sync::LazyLock};

/// Declares lazily compiled regexes
macro_rules! regexes {
	($($name:ident = $pattern:expr;)+) => {
		$(static $name: std::sync::LazyLock<regex::Regex> =
			std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("regex should be valid"));)+
	};
}

/// Text length the way JavaScript, and so Discord's client, counts it
pub fn utf16_len(text: &str) -> usize {
	text.chars().map(char::len_utf16).sum()
}

/// Shortens text to at most `max` UTF-16 units, on a line or word boundary when there is one in the second half
pub fn truncate(text: &str, max: usize) -> String {
	if max == 0 {
		return String::new();
	}
	// A UTF-8 byte count is an upper bound. For long descriptions stop
	// as soon as we know the ellipsis will be needed.
	if text.len() <= max {
		return text.to_owned();
	}
	let mut units = 0;
	let Some((index, last)) = text.char_indices().find(|(_, ch)| {
		units += ch.len_utf16();
		units >= max
	}) else {
		return text.to_owned();
	};
	if units == max && index + last.len_utf8() == text.len() {
		return text.to_owned();
	}

	let cut = &text[..index];
	let end = ['\n', ' ']
		.into_iter()
		.filter_map(|boundary| cut.rfind(boundary))
		.find(|&index| utf16_len(&cut[..index]) * 2 > max)
		.unwrap_or(cut.len());

	format!("{}…", cut[..end].trim_end())
}

regexes! {
	ENTITY = r"&(?:[a-zA-Z][a-zA-Z0-9]*|#[0-9]+|#x[0-9a-fA-F]+);";
}

/// Decode Steam display fields once, before truncation and output escaping.
/// Handle each entity separately so a bare ampersand or unknown name can't block the rest.
fn decode_entities(value: String) -> String {
	if !value.contains('&') {
		return value;
	}

	ENTITY
		.replace_all(&value, |captures: &Captures| {
			let entity = &captures[0];
			quick_xml::escape::unescape(entity)
				.unwrap_or_else(|_| entity.into())
				.into_owned()
		})
		.into_owned()
}

pub fn steam_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
	use serde::Deserialize;
	String::deserialize(input).map(decode_entities)
}

pub fn optional_steam_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
	use serde::Deserialize;
	Option::<String>::deserialize(input).map(|value| value.map(decode_entities))
}

/// Extract visible text from a Steam HTML fragment without copying links or markup.
pub fn html_text(root: scraper::ElementRef<'_>) -> String {
	let mut words = Vec::new();
	for node in root.descendants() {
		let Some(text) = node.value().as_text() else { continue };
		if node.ancestors().filter_map(scraper::ElementRef::wrap).any(|el| {
			matches!(el.value().name(), "script" | "style" | "textarea" | "template" | "noscript")
				|| el.attr("hidden").is_some()
				|| el.attr("aria-hidden") == Some("true")
				|| el.attr("style").is_some_and(|style| {
					style
						.split(';')
						.filter_map(|rule| rule.split_once(':'))
						.any(|(prop, value)| {
							let value = value.split('!').next().unwrap_or_default().trim();
							(prop.trim().eq_ignore_ascii_case("display") && value.eq_ignore_ascii_case("none"))
								|| (prop.trim().eq_ignore_ascii_case("visibility")
									&& value.eq_ignore_ascii_case("hidden"))
						})
				})
		}) {
			continue;
		}
		words.extend(text.split_whitespace());
	}
	words.join(" ")
}

pub fn escape_html(text: &str) -> String {
	let mut html = String::with_capacity(text.len());
	push_escaped_html(&mut html, text);
	html
}

pub fn push_escaped_html(html: &mut String, text: &str) {
	let mut start = 0;
	for (i, byte) in text.bytes().enumerate() {
		let entity = match byte {
			b'&' => "&amp;",
			b'<' => "&lt;",
			b'>' => "&gt;",
			b'"' => "&quot;",
			b'\'' => "&#39;",
			_ => continue,
		};
		html.push_str(&text[start..i]);
		html.push_str(entity);
		start = i + 1;
	}
	html.push_str(&text[start..]);
}

/// 1234567 -> 1,234,567
pub fn group_digits(number: u64) -> String {
	let digits = number.to_string();
	let mut grouped = String::new();

	for (index, digit) in digits.chars().enumerate() {
		if index > 0 && (digits.len() - index).is_multiple_of(3) {
			grouped.push(',');
		}
		grouped.push(digit);
	}

	grouped
}

/// 1234567 -> 1.2M
pub fn compact_number(number: u64) -> String {
	if number < 1000 {
		return number.to_string();
	}

	let units = [(1_000, "K"), (1_000_000, "M"), (1_000_000_000, "B"), (1_000_000_000_000, "T")];
	let tenths = |unit: u64| (u128::from(number) * 10 + u128::from(unit) / 2) / u128::from(unit);

	// Rounding can reach the next unit, 999,950 is 1M and not 1000K
	let (unit, suffix) = units
		.into_iter()
		.find(|&(unit, _)| tenths(unit) < 10_000)
		.unwrap_or(units[3]);
	let tenths = tenths(unit);

	match tenths % 10 {
		0 => format!("{}{suffix}", tenths / 10),
		decimal => format!("{}.{decimal}{suffix}", tenths / 10),
	}
}

/// Formats unix seconds like JavaScript's `Date.prototype.toISOString`
pub fn iso_date(timestamp: u32) -> String {
	let (days, seconds) = (timestamp / 86400, timestamp % 86400);

	// https://howardhinnant.github.io/date_algorithms.html#civil_from_days
	let shifted = days + 719_468;
	let era = shifted / 146_097;
	let day_of_era = shifted % 146_097;
	let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;

	let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
	let shifted_month = (5 * day_of_year + 2) / 153;
	let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
	let month = if shifted_month < 10 {
		shifted_month + 3
	} else {
		shifted_month - 9
	};
	let year = year_of_era + era * 400 + u32::from(month <= 2);

	format!(
		"{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
		seconds / 3600,
		seconds / 60 % 60,
		seconds % 60
	)
}

regexes! {
	BALANCED_LABEL = r"^(?:[^\[\]]|\[[^\[\]]*\])*$";
	DISCORD_TAG = r"(?i)^<(?:(?:@[!&]?|#)[0-9]+|a?:\w+:[0-9]+|/[^<>:\r\n]+:[0-9]+|(?:t|id|sound|https?|mailto):[^<>\s]+)>";
}

pub fn escape_markdown(text: &str) -> String {
	escape_discord(text, false)
}

// Discord can display the backslash itself in a masked link. Only escape
// punctuation that can start formatting in its current context.
fn escape_discord(text: &str, linked: bool) -> String {
	let safe_brackets =
		linked && !text.contains("](") && (!text.contains(['[', ']']) || BALANCED_LABEL.is_match(text));
	let escape_stars = !linked || text.matches('*').nth(1).is_some();
	let escape_underscores = !linked || text.matches('_').nth(1).is_some();
	let mut out = String::with_capacity(text.len());
	let mut line_start = true;
	for (i, ch) in text.char_indices() {
		let rest = &text[i..];
		let escape = match ch {
			'\\' | '`' => true,
			'[' | ']' => !safe_brackets,
			'<' => DISCORD_TAG.is_match(rest),
			'>' => !linked && line_start && (rest.starts_with("> ") || rest.starts_with(">>>")),
			'#' => {
				!linked
					&& (line_start || text[..i].ends_with('-'))
					&& (rest.starts_with("# ") || rest.starts_with("##"))
			}
			'|' | '~' => text[..i].ends_with(ch) || rest[1..].starts_with(ch),
			'*' => escape_stars,
			'_' => escape_underscores,
			_ => false,
		};
		if escape {
			out.push('\\');
		}
		out.push(ch);
		if ch == '\n' || ch == '\r' {
			line_start = true;
		} else if !ch.is_whitespace() {
			line_start = false;
		}
	}
	out
}

/// Whether there is anything besides whitespace and markdown
fn has_visible_text(text: &str) -> bool {
	text.chars()
		.any(|ch| !ch.is_whitespace() && !matches!(ch, '*' | '_' | '~' | '|'))
}

// Flags, keycaps, and pictographs with their modifiers and joiners. ©, ® and ™ only count when forced to emoji style
const EMOJI: &str = r"(?:[\x{1F1E6}-\x{1F1FF}]{2}|[0-9#*]\x{FE0F}?\x{20E3}|[©®™]\x{FE0F}|[\p{Extended_Pictographic}--[©®™]](?:\x{FE0F}|[\x{1F3FB}-\x{1F3FF}])?(?:\x{200D}\p{Extended_Pictographic}(?:\x{FE0F}|[\x{1F3FB}-\x{1F3FF}])?)*)";

regexes! {
	LEADING_EMOJI = &format!(r"^(?:{EMOJI}\s*)+");
	TRAILING_EMOJI = &format!(r"(?:\s*{EMOJI})+$");
	ANY_EMOJI = &format!(r"{EMOJI}\s*");
}

/// Discord doesn't render masked links that have emoji in their text, so emoji around the text are moved
/// outside the link and any left inside are removed
/// <https://github.com/discord/discord-api-docs/issues/6810>
pub fn title_link(text: &str, url: &str) -> String {
	masked_link(text, url, |label| escape_discord(label, true))
}

fn masked_link(text: &str, url: &str, format_label: impl FnOnce(&str) -> String) -> String {
	// ASCII labels cannot contain emoji. Avoid compiling and running the
	// Unicode patterns on the common path.
	if text.is_ascii() {
		return if has_visible_text(text) {
			format!("[{}]({url})", format_label(text.trim()))
		} else {
			format!("{} <{url}>", format_label(text))
		};
	}

	let label_start = LEADING_EMOJI.find(text).map_or(0, |found| found.end());
	let (leading, rest) = text.split_at(label_start);

	let label_end = TRAILING_EMOJI.find(rest).map_or(rest.len(), |found| found.start());
	let (label, trailing) = rest.split_at(label_end);

	let label = ANY_EMOJI.replace_all(label, "");
	let label = label.trim();

	// Only emoji, so there is no text to mask the url with
	if !has_visible_text(label) {
		return format!("{} <{url}>", format_label(text));
	}

	// Removing an emoji can bring a closing bracket and '(' together.
	let label = format_label(label);
	format!("{leading}[{label}]({url}){trailing}")
}

regexes! {
	EMBEDDED_MEDIA = r"(?i)\[img\b[^\]]*\](?s:.)*?\[/img\]|\[previewyoutube\b[^\]]*\](?s:.)*?\[/previewyoutube\]";
	ANY_TAG = r"\\\[|\[[^\]]*\]";
	PARAGRAPH_BREAK = r"\[(?:/p|/h[123]|/list|br|\*)\]";
	WHITESPACE = r"\s+";
}

fn strip_bbcode(description: &str) -> Cow<'_, str> {
	if !description.contains('[') {
		return Cow::Borrowed(description);
	}
	let text = EMBEDDED_MEDIA.replace_all(description, "");
	// Valve escapes bracketed headings in patch notes with a backslash.
	match ANY_TAG.replace_all(&text, |m: &Captures| if &m[0] == r"\[" { "[" } else { "" }) {
		Cow::Owned(clean) => Cow::Owned(clean),
		Cow::Borrowed(_) => text,
	}
}

pub fn to_plain_text(description: &str) -> String {
	let text = strip_bbcode(description);
	WHITESPACE.replace_all(text.trim(), " ").into_owned()
}

/// Preserve paragraph and list boundaries on detail cards. Strip media before
/// splitting lines so a multiline image tag can't leave a URL behind.
pub fn to_paragraphs(body: &str) -> String {
	let body = PARAGRAPH_BREAK.replace_all(body, |tag: &Captures| if &tag[0] == "[*]" { "\n• " } else { "\n" });
	let text = strip_bbcode(&body);
	let mut result = String::new();
	for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
		if !result.is_empty() {
			result.push('\n');
		}
		result.push_str(&WHITESPACE.replace_all(line, " "));
	}
	result
}

/// Applied in order
static BBCODE: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
	[
		(r"\r\n?", "\n"),
		(r"(?is)\[b\](.*?)\[/b\]", "**${1}**"),
		(r"(?is)\[i\](.*?)\[/i\]", "*${1}*"),
		(r"(?is)\[u\](.*?)\[/u\]", "__${1}__"),
		(r"(?is)\[strike\](.*?)\[/strike\]", "~~${1}~~"),
		(r"(?is)\[spoiler\](.*?)\[/spoiler\]", "||${1}||"),
		(r"(?is)\[url\](.*?)\[/url\]", "<${1}>"),
		(r"(?is)\[img\].*?\[/img\]", ""),
		(r"(?i)\[previewyoutube=.*?\](?s:.)*?\[/previewyoutube\]", ""),
		(r"(?is)\[h1\](.*?)\[/h1\]", "## ${1}"),
		(r"(?is)\[h2\](.*?)\[/h2\]", "### ${1}"),
		(r"(?is)\[h3\](.*?)\[/h3\]", "#### ${1}"),
	]
	.map(|(pattern, replacement)| (Regex::new(pattern).expect("regex should be valid"), replacement))
	.into()
});

regexes! {
	QUOTE = r"(?is)\[quote\](.*?)\[/quote\]";
	LIST = r"(?i)\[/?list\]";
	COLOR = r"(?is)\[color=[^\]]+\](.*?)\[/color\]";
	SIZE = r"(?is)\[size=[^\]]+\](.*?)\[/size\]";
	TABLE = r"(?i)\[(?:table|tr|td|th).*?\]|\[/(?:table|tr|td|th)\]";
	LINK_OR_TAG = r"(?i)\[url=([^\]]+)\]((?s:.)*?)\[/url\]|\[[^\]]+\]";
	NON_EMPTY_TAG = r"\[[^\]]+\]";
	BLANK_LINES = r"\n{3,}";
}

/// Turns Steam's bbcode into Discord's markdown
pub fn format_workshop_text(text: &str) -> String {
	if !text.contains(['[', '\r']) {
		return BLANK_LINES.replace_all(text.trim(), "\n\n").into_owned();
	}

	let mut text = Cow::Borrowed(text);
	for (pattern, replacement) in BBCODE.iter() {
		if let Cow::Owned(changed) = pattern.replace_all(&text, *replacement) {
			text = Cow::Owned(changed);
		}
	}

	let text = QUOTE.replace_all(&text, |quote: &Captures| {
		let lines = quote[1].trim().split('\n');
		let quoted_lines = lines.map(|line| format!("> {line}")).collect::<Vec<_>>();
		quoted_lines.join("\n")
	});

	let text = LIST.replace_all(&text, "").replace("[*]", "• ");
	let text = COLOR.replace_all(&text, "${1}");
	let text = SIZE.replace_all(&text, "${1}");
	let text = TABLE.replace_all(&text, "");

	// Links are built in the same pass that strips unknown tags, so their brackets are never rescanned
	let text = LINK_OR_TAG.replace_all(&text, |link: &Captures| {
		let (Some(href), Some(label)) = (link.get(1), link.get(2)) else {
			return String::new();
		};

		let label = NON_EMPTY_TAG.replace_all(label.as_str(), "");
		let label = label.trim();

		// Links around an image have no text left (or only leftover markdown), so drop them
		if has_visible_text(label) {
			masked_link(label, href.as_str(), str::to_owned)
		} else {
			String::new()
		}
	});

	BLANK_LINES.replace_all(&text, "\n\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn truncates_on_boundaries() {
		assert_eq!(truncate("short", 5), "short");
		assert_eq!(truncate("🌙界", 3), "🌙界");
		assert_eq!(truncate("🌙界", 4), "🌙界");
		assert_eq!(truncate("🌙", 1), "…");
		assert_eq!(truncate("abc", 0), "");
		assert_eq!(truncate("hello big world", 12), "hello big…");
		assert_eq!(truncate("aaaaaaaaaa", 5), "aaaa…");
		assert_eq!(truncate("ab", 1), "…");
		// Never splits a surrogate pair
		assert_eq!(truncate("a😀😀😀", 4), "a😀…");
	}

	#[test]
	fn escapes_html_in_one_pass() {
		assert_eq!(escape_html("界<&amp;>\"'🌙"), "界&lt;&amp;amp;&gt;&quot;&#39;🌙");
	}

	#[test]
	fn formats_numbers() {
		let cases = [
			(0, "0"),
			(999, "999"),
			(1000, "1K"),
			(1250, "1.3K"),
			(999_949, "999.9K"),
			(999_950, "1M"),
			(12_345_678, "12.3M"),
		];
		for (number, expected) in cases {
			assert_eq!(compact_number(number), expected);
		}
		assert_eq!(group_digits(123), "123");
		assert_eq!(group_digits(1_234_567), "1,234,567");
	}

	#[test]
	fn formats_dates() {
		assert_eq!(iso_date(0), "1970-01-01T00:00:00.000Z");
		assert_eq!(iso_date(1_709_210_096), "2024-02-29T12:34:56.000Z");
		assert_eq!(iso_date(1_735_689_599), "2024-12-31T23:59:59.000Z");
	}

	#[test]
	fn keeps_literal_punctuation_in_links_and_headings() {
		for title in ["Hey. Welcome to the tea <3", "C# | 1 < 2 > 0", "A ~ B #2", "<Mod> </3", "<:3 </Mod>"] {
			assert_eq!(title_link(title, "u"), format!("[{title}](u)"));
			assert_eq!(escape_markdown(title), title);
		}
		assert_eq!(title_link("player_one | eden* [v2]", "u"), "[player_one | eden* [v2]](u)");
		assert_eq!(title_link("A | ||hidden|| <3", "u"), r"[A | \|\|hidden\|\| <3](u)");
	}

	#[test]
	fn protects_discord_syntax_after_normalizing_label_text() {
		for tag in [
			"<@123>",
			"<@&123>",
			"<#123>",
			"<:heart:123>",
			"<a:wave:123>",
			"</play song:123>",
			"<t:123>",
			"<https://example.org>",
		] {
			assert_eq!(title_link(tag, "u"), format!(r"[\{tag}](u)"));
		}
		assert_eq!(title_link("[x]🔥(other)", "u"), r"[\[x\](other)](u)");
		assert_eq!(escape_markdown("# Title\n> quote\n~~x~~"), "\\# Title\n\\> quote\n\\~\\~x\\~\\~");
	}

	#[test]
	fn moves_emoji_out_of_links() {
		assert_eq!(title_link("🔥 Cool 🎉 mod ❤️", "u"), "🔥 [Cool mod](u) ❤️");
		assert_eq!(title_link("🔥", "u"), "🔥 <u>");
		assert_eq!(title_link("Mod™ 2", "u"), "[Mod™ 2](u)");
	}

	#[test]
	fn preserves_paragraphs_and_lists_while_removing_embedded_media() {
		let text = "[h2]Title[/h2][p]A  sentence[/p][img]a\nb[/img][list][*]One[*]Two[/list]End";
		assert_eq!(to_paragraphs(text), "Title\nA sentence\n• One\n• Two\nEnd");
	}

	#[test]
	fn converts_bbcode() {
		assert_eq!(format_workshop_text("  plain\n\n\ntext  "), "plain\n\ntext");
		assert_eq!(format_workshop_text("crlf\r\ntext"), "crlf\ntext");
		assert_eq!(format_workshop_text("[h1]Hi[/h1]\r\n[b]a[/b] [u]b[/u]"), "## Hi\n**a** __b__");
		assert_eq!(format_workshop_text("[quote]a\nb[/quote]"), "> a\n> b");
		assert_eq!(
			format_workshop_text("[url=https://a.b][b]x[/b][/url][url=https://a.b][img]y[/img][/url]"),
			"[**x**](https://a.b)"
		);
		assert_eq!(to_plain_text("[IMG]x[/IMG][b]a[/b]\n\n b"), "a b");
		assert_eq!(to_plain_text(r"Release \[ MAPS ] [b]Update[/b] ［test］"), "Release [ MAPS ] Update ［test］");
	}
}
