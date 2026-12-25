use crate::http;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

const ITEM_CACHE_SECONDS: u32 = 5 * 60;
const PLAYER_CACHE_SECONDS: u32 = 30 * 60;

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
	pub tags: Vec<Tag>,
	pub vote_data: Option<VoteData>,
	pub previews: Vec<Preview>,
}

impl WorkshopItem {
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
	steamid: Option<String>,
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
) -> Result<T, String> {
	let data: Envelope<T> = api(path, params, cache_seconds).await?;
	Ok(data.response)
}

pub(crate) async fn api<T: DeserializeOwned>(
	path: &str,
	params: &[(&str, &str)],
	cache_seconds: u32,
) -> Result<T, String> {
	let endpoint = format!("https://api.steampowered.com/{path}/");
	let mut url = worker::Url::parse(&endpoint).map_err(|_| "Invalid API path")?;
	url.query_pairs_mut().extend_pairs(params);

	let response = http::get(url.as_str(), json!({}), cache_seconds)
		.await
		.map_err(|error| format!("{path}: {error}"))?;
	let body = http::bytes(response).await?;

	serde_json::from_slice(&body).map_err(|error| format!("{path}: {error}"))
}

pub async fn get_workshop_item(id: &str, api_key: &str) -> Result<WorkshopItem, String> {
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

	let mut item = response
		.publishedfiledetails
		.into_iter()
		.next()
		.ok_or("Steam returned no workshop item")?;

	// Steam still returns an entry for items that don't exist, 1 is the only successful result
	if item.result != 1 {
		return Err(format!("Steam returned result {} for workshop item {id}", item.result));
	}
	if item.visibility != Some(0) || item.banned || item.publishedfileid.as_deref().is_some_and(|file| file != id)
	{
		return Err("Workshop item unavailable".to_owned());
	}

	if item.title.trim().is_empty() {
		item.title = item.kind().unwrap_or("Workshop item").to_owned();
	}

	Ok(item)
}

pub async fn get_player(id: &str, api_key: &str) -> Result<Player, String> {
	player_summary(id, api_key, PLAYER_CACHE_SECONDS).await
}

pub async fn player_summary(id: &str, api_key: &str, ttl: u32) -> Result<Player, String> {
	let response: PlayerResponse =
		request("ISteamUser/GetPlayerSummaries/v2", &[("key", api_key), ("steamids", id)], ttl).await?;

	response
		.players
		.into_iter()
		.find(|p| p.steamid.as_deref().is_none_or(|returned| returned == id))
		.ok_or_else(|| format!("Steam returned no player for {id}"))
}

pub async fn resolve_vanity(name: &str, kind: u8, api_key: &str) -> Result<String, String> {
	let response: VanityResponse = request(
		"ISteamUser/ResolveVanityURL/v1",
		&[("key", api_key), ("vanityurl", name), ("url_type", &kind.to_string())],
		PLAYER_CACHE_SECONDS,
	)
	.await?;

	response
		.steamid
		.filter(|id| response.success == 1 && id.parse::<u64>().is_ok())
		.ok_or_else(|| "Unknown Steam vanity URL".to_owned())
}

pub async fn unified<T: DeserializeOwned>(path: &str, input: serde_json::Value, key: &str) -> Result<T, String> {
	let input_json = input.to_string();
	let params = [("input_json", input_json.as_str()), ("key", key)];

	request(path, &params, ITEM_CACHE_SECONDS).await
}
