use crate::http;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

const ITEM_CACHE_SECONDS: u32 = 5 * 60;
const PLAYER_CACHE_SECONDS: u32 = 30 * 60;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct WorkshopItem {
	pub result: u32,
	pub creator: String,
	pub consumer_app_id: Option<u64>,
	pub consumer_appid: Option<u64>,
	pub app_name: Option<String>,
	pub title: String,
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

#[derive(Deserialize)]
pub struct Tag {
	tag: String,
	display_name: Option<String>,
}

impl Tag {
	pub fn name(&self) -> &str {
		self.display_name.as_deref().filter(|name| !name.is_empty()).unwrap_or(&self.tag)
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

#[derive(Deserialize)]
pub struct Player {
	pub personaname: String,
	pub profileurl: String,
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

async fn request<T: DeserializeOwned>(path: &str, query: &str, cache_seconds: u32) -> Result<T, String> {
	let url = format!("https://api.steampowered.com/{path}/?{query}");
	let response = http::get(&url, json!({}), cache_seconds).await.map_err(|error| format!("{path}: {error}"))?;
	let body = http::bytes(response).await?;

	serde_json::from_slice::<Envelope<T>>(&body)
		.map(|envelope| envelope.response)
		.map_err(|error| format!("{path}: {error}"))
}

pub async fn get_workshop_item(id: &str, api_key: &str) -> Result<WorkshopItem, String> {
	let query = format!(
		"itemcount=1&publishedfileids%5B0%5D={id}&includevotes=true&includeadditionalpreviews=true&key={api_key}"
	);
	let response: ItemResponse = request("IPublishedFileService/GetDetails/v1", &query, ITEM_CACHE_SECONDS).await?;
	let item = response.publishedfiledetails.into_iter().next().ok_or("Steam returned no workshop item")?;

	// Steam still returns an entry for items that don't exist, 1 is the only successful result
	if item.result != 1 {
		return Err(format!("Steam returned result {} for workshop item {id}", item.result));
	}

	Ok(item)
}

pub async fn get_player(id: &str, api_key: &str) -> Result<Player, String> {
	let query = format!("key={api_key}&steamids={id}");
	let response: PlayerResponse = request("ISteamUser/GetPlayerSummaries/v2", &query, PLAYER_CACHE_SECONDS).await?;

	response.players.into_iter().next().ok_or_else(|| format!("Steam returned no player for {id}"))
}
