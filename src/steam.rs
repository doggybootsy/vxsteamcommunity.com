use crate::http;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

const ITEM_CACHE_SECONDS: u32 = 5 * 60;
const VANITY_CACHE_SECONDS: u32 = 30 * 60;
const VISIBILITY_SECONDS: u32 = 120;

/// Only fixed categories and numeric HTTP statuses may reach observability.
#[derive(Debug)]
pub enum Error {
	Http(http::Error),
	Missing,
	Restricted,
	Unavailable,
	RateLimited,
	Malformed,
	NotConfigured,
}

impl From<http::Error> for Error {
	fn from(error: http::Error) -> Self {
		Self::Http(error)
	}
}

impl Error {
	fn from_result(result: u32) -> Self {
		match result {
			9 | 42 => Self::Missing,
			15 => Self::Restricted,
			16 => Self::Http(http::Error::Timeout),
			25 | 84 => Self::RateLimited,
			_ => Self::Unavailable,
		}
	}
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct WorkshopItem {
	pub result: u32,
	visibility: Option<u32>,
	banned: bool,
	publishedfileid: Option<String>,
	pub file_type: u32,
	pub views: u64,
	pub creator: String,
	pub consumer_app_id: Option<u64>,
	pub consumer_appid: Option<u64>,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	pub app_name: Option<String>,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub title: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub file_description: String,
	pub time_created: u32,
	pub time_updated: u32,
	pub subscriptions: u64,
	pub favorited: u64,
	pub preview_url: String,
	pub file_url: Option<String>,
	pub url: Option<String>,
	pub youtubevideoid: Option<String>,
	pub tags: Vec<Tag>,
	pub vote_data: Option<VoteData>,
	pub previews: Vec<Preview>,
}

impl WorkshopItem {
	pub fn game_id(&self) -> Option<u32> {
		[self.consumer_appid, self.consumer_app_id]
			.into_iter()
			.flatten()
			.find_map(|id| u32::try_from(id).ok().filter(|&id| id != 0))
	}

	// https://partner.steamgames.com/doc/api/ISteamRemoteStorage#EWorkshopFileType
	pub fn kind(&self) -> Option<&'static str> {
		match self.file_type {
			2 => Some("Collection"),
			3 => Some("Artwork"),
			4 | 14 => Some("Video"),
			5 => Some("Screenshot"),
			9 | 10 => Some("Guide"),
			_ => None,
		}
	}
}

#[derive(Deserialize)]
pub struct Tag {
	#[serde(deserialize_with = "crate::text::steam_text")]
	tag: String,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	display_name: Option<String>,
}

impl Tag {
	pub fn name(&self) -> &str {
		self.display_name
			.as_deref()
			.filter(|name| !name.is_empty())
			.unwrap_or(&self.tag)
	}
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct VoteData {
	pub votes_up: u64,
	pub votes_down: u64,
}

#[derive(Deserialize)]
pub struct Preview {
	#[serde(default)]
	pub sortorder: i64,
	/// Missing on videos
	pub url: Option<String>,
	pub filename: Option<String>,
	/// 0 = image, 1 = youtube video
	pub preview_type: u32,
}

#[derive(Default, Deserialize)]
pub struct Player {
	steamid: String,
	#[serde(deserialize_with = "crate::text::steam_text")]
	pub personaname: String,
	pub profileurl: String,
	pub avatarfull: Option<String>,
	#[serde(default, deserialize_with = "crate::text::optional_steam_text")]
	pub gameextrainfo: Option<String>,
	pub timecreated: Option<u32>,
	pub communityvisibilitystate: Option<u8>,
	pub loccountrycode: Option<String>,
}

impl Player {
	pub fn restriction(&self) -> Option<&'static str> {
		match self.communityvisibilitystate {
			Some(3) => None,
			Some(1 | 2) => Some("Private profile"),
			_ => Some("Profile details unavailable"),
		}
	}
}

#[derive(Deserialize)]
struct VanityResponse {
	success: u32,
	steamid: Option<String>,
}

#[derive(Deserialize)]
struct Envelope<T> {
	response: T,
}

#[derive(Deserialize)]
struct ItemResponse {
	publishedfiledetails: Vec<WorkshopItem>,
}

#[derive(Deserialize)]
struct PlayerResponse {
	players: Vec<Player>,
}

pub(crate) async fn request<T: DeserializeOwned>(
	path: &str,
	params: &[(&str, &str)],
	cache_seconds: u32,
) -> Result<T, Error> {
	let data: Envelope<T> = api(path, params, cache_seconds).await?;
	Ok(data.response)
}

pub(crate) async fn api<T: DeserializeOwned>(
	path: &str,
	params: &[(&str, &str)],
	cache_seconds: u32,
) -> Result<T, Error> {
	let body = fetch(path, params, cache_seconds).await?;
	serde_json::from_slice(&body).map_err(|_| Error::Malformed)
}

// Keep one copy of the request and streaming logic in Wasm for all response types.
async fn fetch(path: &str, params: &[(&str, &str)], cache_seconds: u32) -> Result<Vec<u8>, Error> {
	let endpoint = format!("https://api.steampowered.com/{path}/");
	let mut url = worker::Url::parse(&endpoint).map_err(|_| Error::Malformed)?;
	// Steam accepts x-webapi-key on all Web API methods. Never put credentials
	// in an outbound URL, cache key, error message, or automatic fetch span.
	let mut headers = json!({});
	{
		let mut query = url.query_pairs_mut();
		for &(name, value) in params {
			if name == "key" {
				if value.is_empty() {
					return Err(Error::NotConfigured);
				}
				headers["x-webapi-key"] = json!(value);
			} else {
				query.append_pair(name, value);
			}
		}
	}

	let response = http::get_url(url, headers, cache_seconds).await?;
	// An entire public library can contain thousands of games.
	if path == "IPlayerService/GetOwnedGames/v1" {
		Ok(http::bytes_limited(response, 8 * 1024 * 1024).await?)
	} else {
		Ok(http::bytes(response).await?)
	}
}

pub async fn get_workshop_item(id: &str, api_key: &str) -> Result<WorkshopItem, Error> {
	let response: ItemResponse = request(
		"IPublishedFileService/GetDetails/v1",
		&[
			("itemcount", "1"),
			("publishedfileids[0]", id),
			("includevotes", "true"),
			("includeadditionalpreviews", "true"),
			("key", api_key),
		],
		ITEM_CACHE_SECONDS,
	)
	.await?;

	let mut item = response.publishedfiledetails.into_iter().next().ok_or(Error::Missing)?;

	// Steam still returns an entry for items that don't exist, 1 is the only successful result
	if item.result != 1 {
		return Err(Error::from_result(item.result));
	}
	if item.visibility != Some(0) || item.banned {
		return Err(Error::Restricted);
	}
	if item.publishedfileid.as_deref().is_some_and(|file| file != id)
		|| !item.creator.bytes().all(|b| b.is_ascii_digit())
		|| !item.creator.parse::<u64>().is_ok_and(|creator| creator > 0)
	{
		return Err(Error::Malformed);
	}

	if item.title.trim().is_empty() {
		item.title = item.kind().unwrap_or("Workshop item").to_owned();
	}

	Ok(item)
}

/// Creator, discussion and profile requests share the same cache key for a
/// single user. Never warm it for longer than the profile visibility check.
pub(crate) async fn player_summaries<T: DeserializeOwned>(ids: &str, key: &str) -> Result<T, Error> {
	request("ISteamUser/GetPlayerSummaries/v2", &[("key", key), ("steamids", ids)], VISIBILITY_SECONDS).await
}

pub async fn get_player(id: &str, api_key: &str) -> Result<Player, Error> {
	let response: PlayerResponse = player_summaries(id, api_key).await?;
	let mut players = response.players.into_iter();
	let player = players.next().ok_or(Error::Missing)?;
	if player.steamid != id || players.next().is_some() {
		return Err(Error::Malformed);
	}
	Ok(player)
}

/// The public file already names its creator by ID. If Steam cannot provide
/// a display name, keep the link without guessing who owns it.
pub async fn creator(id: &str, api_key: &str) -> Player {
	get_player(id, api_key).await.unwrap_or_else(|_| Player {
		profileurl: format!("https://steamcommunity.com/profiles/{id}/"),
		personaname: "Steam user".into(),
		..Player::default()
	})
}

pub async fn resolve_vanity(name: &str, kind: u8, api_key: &str) -> Result<String, Error> {
	let response: VanityResponse = request(
		"ISteamUser/ResolveVanityURL/v1",
		&[("key", api_key), ("vanityurl", name), ("url_type", &kind.to_string())],
		VANITY_CACHE_SECONDS,
	)
	.await?;

	if response.success != 1 {
		return Err(Error::from_result(response.success));
	}
	response
		.steamid
		.filter(|id| id.parse::<u64>().is_ok_and(|value| value > 0))
		.ok_or(Error::Malformed)
}

pub async fn unified<T: DeserializeOwned>(path: &str, input: serde_json::Value, key: &str) -> Result<T, Error> {
	let input_json = input.to_string();
	let params = [("input_json", input_json.as_str()), ("key", key)];

	request(path, &params, ITEM_CACHE_SECONDS).await
}
