//! Budget every outbound fetch, including redirects and the response stream.
use futures_util::{
	StreamExt,
	future::{Either, select},
};
use serde_json::{Value, json};
use std::{fmt, future::Future, pin::pin, time::Duration};
use wasm_streams::ReadableStream;
use worker::{
	AbortController, Delay, Fetch, Headers, ResponseBody, Url,
	js_sys::{JSON, Uint8Array},
	wasm_bindgen::JsCast,
	web_sys,
};

const DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
const DOCUMENT_MS: u64 = 2_000;
const IMAGE_MS: u64 = 1_000;
const MAX_REDIRECTS: usize = 2;

// Do not retain a URL, request headers, upstream text, or a JS exception in a diagnostic.
#[derive(Debug)]
pub enum Error {
	InvalidRequest,
	Network,
	Status(u16),
	Timeout,
	TooLarge,
}

impl Error {
	pub fn kind(&self) -> &'static str {
		match self {
			Self::InvalidRequest => "invalid request",
			Self::Network => "network failure",
			Self::Status(401 | 403) => "restricted",
			Self::Status(404 | 410) => "missing",
			Self::Status(429) => "rate limited",
			Self::Status(_) => "upstream failure",
			Self::Timeout => "timeout",
			Self::TooLarge => "size limit",
		}
	}
}

impl fmt::Display for Error {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.kind())?;
		if let Self::Status(status) = self {
			write!(f, " (HTTP {status})")?;
		}
		Ok(())
	}
}

async fn race<F: Future>(deadline: &mut Delay, work: F) -> Result<F::Output, Error> {
	match select(pin!(work), deadline).await {
		Either::Left((output, _)) => Ok(output),
		Either::Right(_) => Err(Error::Timeout),
	}
}

pub async fn within<F: Future>(millis: u64, work: F) -> Result<F::Output, Error> {
	race(&mut Delay::from(Duration::from_millis(millis)), work).await
}

/// Optional requests share the page's remaining time. Each use also keeps
/// the individual fetch deadline, even when the page still has time left.
#[derive(Clone, Copy)]
pub struct Deadline(u64);

impl Deadline {
	pub fn after(millis: u64) -> Self {
		Self(worker::Date::now().as_millis() + millis)
	}

	pub async fn run<F: Future>(self, work: F) -> Result<F::Output, Error> {
		let remaining = self.0.saturating_sub(worker::Date::now().as_millis());
		if remaining == 0 {
			return Err(Error::Timeout);
		}
		within(remaining, work).await
	}
}

// Dropping a Rust future alone doesn't stop fetch(). Abort when either deadline fires,
// a status is rejected, or the caller only wanted the beginning of the response.
struct Cancel(Option<AbortController>);

impl Drop for Cancel {
	fn drop(&mut self) {
		if let Some(controller) = self.0.take() {
			controller.abort();
		}
	}
}

pub struct Response {
	inner: worker::Response,
	deadline: Delay,
	cancel: Cancel,
}

impl Response {
	pub fn status_code(&self) -> u16 {
		self.inner.status_code()
	}

	pub fn headers(&self) -> &Headers {
		self.inner.headers()
	}

	fn success(self) -> Result<Self, Error> {
		match self.status_code() {
			200..=299 => Ok(self),
			status => Err(Error::Status(status)),
		}
	}
}

fn https(url: &Url) -> bool {
	url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none()
}

pub(crate) fn cdn(url: &Url) -> bool {
	https(url)
		&& url
			.host_str()
			.is_some_and(|host| host.ends_with(".steamstatic.com") || host.ends_with(".steamusercontent.com"))
}

pub fn trusted_image(url: &str) -> bool {
	Url::parse(url).is_ok_and(|url| cdn(&url))
}

pub async fn get(url: &str, headers: Value, cache_seconds: u32) -> Result<Response, Error> {
	send(url, headers, cache_seconds).await?.success()
}

/// Steam API methods already have a parsed URL for their query parameters.
pub async fn get_url(url: Url, headers: Value, cache_seconds: u32) -> Result<Response, Error> {
	request(url, headers, cache_seconds, false).await?.success()
}

fn parse(url: &str) -> Result<Url, Error> {
	Url::parse(url).map_err(|_| Error::InvalidRequest)
}

/// Return the status when a missing public document must suppress API fallbacks.
pub async fn send(url: &str, headers: Value, cache_seconds: u32) -> Result<Response, Error> {
	request(parse(url)?, headers, cache_seconds, false).await
}

pub async fn image(url: &str, cache_seconds: u32) -> Result<Response, Error> {
	request(parse(url)?, json!({}), cache_seconds, true).await?.success()
}

pub async fn gif_header(url: &str, cache_seconds: u32) -> Result<Vec<u8>, Error> {
	let response = request(parse(url)?, json!({"Range": "bytes=0-9"}), cache_seconds, true)
		.await?
		.success()?;
	read(response, 10, true).await
}

async fn request(mut url: Url, headers: Value, cache_seconds: u32, image: bool) -> Result<Response, Error> {
	let timeout = if image { IMAGE_MS } else { DOCUMENT_MS };
	let mut deadline = Delay::from(Duration::from_millis(timeout));
	// Build cf by hand: worker::CfProperties would send an empty cache key and TTL 0.
	let options = json!({
		"headers": headers,
		"redirect": "manual",
		"cf": {
			"cacheEverything": true,
			"cacheTtlByStatus": { "200-299": cache_seconds, "300-599": -1 }
		}
	});
	let init = JSON::parse(&options.to_string()).map_err(|_| Error::InvalidRequest)?;
	for hop in 0..=MAX_REDIRECTS {
		if !https(&url) || (image && !cdn(&url)) {
			return Err(Error::InvalidRequest);
		}
		let request = web_sys::Request::new_with_str_and_init(url.as_str(), init.unchecked_ref())
			.map_err(|_| Error::InvalidRequest)?;
		let controller = AbortController::default();
		let signal = controller.signal();
		let cancel = Cancel(Some(controller));
		let fetch = Fetch::Request(request.into());
		let inner = race(&mut deadline, fetch.send_with_signal(&signal))
			.await?
			.map_err(|_| Error::Network)?;
		if !matches!(inner.status_code(), 301 | 302 | 303 | 307 | 308) {
			return Ok(Response { inner, deadline, cancel });
		}
		// Never forward a Web API credential. Anonymous documents may only change
		// paths on the same origin. Image redirects must pass the CDN check again.
		if hop == MAX_REDIRECTS || headers.get("x-webapi-key").is_some() {
			return Err(Error::Status(inner.status_code()));
		}
		let location = inner
			.headers()
			.get("location")
			.ok()
			.flatten()
			.ok_or(Error::InvalidRequest)?;
		let next = url.join(&location).map_err(|_| Error::InvalidRequest)?;
		if !image && next.origin() != url.origin() {
			return Err(Error::InvalidRequest);
		}
		url = next;
	}
	Err(Error::InvalidRequest)
}

pub async fn bytes(response: Response) -> Result<Vec<u8>, Error> {
	bytes_limited(response, DOCUMENT_BYTES).await
}

pub async fn bytes_limited(response: Response, limit: usize) -> Result<Vec<u8>, Error> {
	read(response, limit, false).await
}

async fn read(response: Response, limit: usize, prefix: bool) -> Result<Vec<u8>, Error> {
	let Response { inner, mut deadline, mut cancel } = response;
	let length = inner
		.headers()
		.get("content-length")
		.ok()
		.flatten()
		.and_then(|n| n.parse::<u64>().ok());
	if !prefix && length.is_some_and(|n| n > limit as u64) {
		return Err(Error::TooLarge);
	}
	let raw = match inner.into_parts().1 {
		ResponseBody::Empty => return Ok(Vec::new()),
		ResponseBody::Stream(stream) => stream,
		ResponseBody::Body(mut body) if prefix || body.len() <= limit => {
			body.truncate(limit);
			return Ok(body);
		}
		ResponseBody::Body(_) => return Err(Error::TooLarge),
	};
	// Inspect JS chunks before copying into Wasm. Dropping this stream cancels
	// its reader, even when a CDN ignores Range and sends a whole animation.
	let mut stream = ReadableStream::from_raw(raw.unchecked_into())
		.try_into_stream()
		.map_err(|_| Error::Network)?;
	// Content-Length is a hint. Cap speculative allocation for a stalled or
	// dishonest peer, and always enforce the limit on the stream itself.
	let capacity = (length.unwrap_or_default().min(256 * 1024) as usize).min(limit);
	let mut bytes = Vec::new();
	let mut empty_chunks = 0;
	while let Some(chunk) = race(&mut deadline, stream.next()).await? {
		let data = chunk
			.map_err(|_| Error::Network)?
			.dyn_into::<Uint8Array>()
			.map_err(|_| Error::Network)?;
		let remaining = limit - bytes.len();
		let len = data.length() as usize;
		// A chain of immediately resolved, empty reads can starve JS timers.
		if len == 0 {
			empty_chunks += 1;
			if empty_chunks > 8 {
				return Err(Error::Network);
			}
			continue;
		}
		empty_chunks = 0;
		if !prefix && len > remaining {
			return Err(Error::TooLarge);
		}
		let chunk = if len > remaining {
			data.subarray(0, remaining as u32)
		} else {
			data
		};
		let offset = bytes.len();
		if offset == 0 && capacity <= len {
			bytes = chunk.to_vec();
		} else {
			if offset == 0 {
				bytes.reserve_exact(capacity);
			}
			bytes.resize(offset + len.min(remaining), 0);
			chunk.copy_to(&mut bytes[offset..]);
		}
		if prefix && bytes.len() == limit {
			return Ok(bytes);
		}
	}
	cancel.0 = None;
	Ok(bytes)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_accept_https_steam_cdn_images() {
		for url in ["https://images.steamusercontent.com/ugc/1", "https://shared.fastly.steamstatic.com/art"] {
			assert!(trusted_image(url));
		}
		for url in [
			"http://avatars.steamstatic.com/img",
			"https://user@avatars.steamstatic.com/img",
			"https://avatars.steamstatic.com:444/img",
			"https://steamstatic.com.example.org/img",
			"https://nonsteamstatic.com/img",
			"https://127.0.0.1/img",
			"//images.steamusercontent.com/img",
		] {
			assert!(!trusted_image(url), "{url}");
		}
	}
}
