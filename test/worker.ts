import { env, exports } from "cloudflare:workers";
import { afterEach, beforeEach, expect, vi } from "vite-plus/test";

export const OPEN = "https://example.com/open/";

// Each test can mock different Steam data for the same game. Keep edge cache
// behavior within a test, then discard the entries it created.
const gamePages = new Set<string>();

export async function fetchWorker(url: string, init: RequestInit = {}): Promise<Response> {
	if (!exports.default) {
		throw new Error("The Worker has no default export");
	}

	const response = await exports.default.fetch(url, { ...init, redirect: "manual" });
	if (response.headers.get("x-vx-cache") === "miss") {
		gamePages.add(url + "?vx-page=1");
	}
	return response;
}

beforeEach(() => {
	Object.assign(env, { STEAM_API_KEY: "test-key" });
});

afterEach(async () => {
	vi.unstubAllGlobals();
	for (const key of gamePages) {
		await caches.default.delete(key);
	}
	gamePages.clear();
});

// Exercise workerd's actual timers across multiple subrequests. A single slow
// fetch would only exercise the shorter, per-request timeout.
export function delaySteam(ms: number) {
	const respond = globalThis.fetch;
	const signals: Array<AbortSignal> = [];
	vi.stubGlobal("fetch", async (request: Request, init: RequestInit) => {
		if (init.signal) {
			signals.push(init.signal);
		}
		await new Promise<void>((resolve, reject) => {
			const timer = setTimeout(resolve, ms);
			init.signal?.addEventListener(
				"abort",
				() => {
					clearTimeout(timer);
					reject(new Error("Request aborted"));
				},
				{ once: true },
			);
		});
		return respond(request, init);
	});
	return signals;
}

export const profile = "https://steamcommunity.com/id/Vendicated/";
export const preview = "https://example.com/id/Vendicated/";

export function redPixel() {
	// A single opaque red pixel.
	return new Response(
		Uint8Array.from(
			atob(
				"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC",
			),
			(c) => c.charCodeAt(0),
		),
		{ headers: { "Content-Type": "image/png" } },
	);
}

export function mockProfile(player: object | null, extras?: (url: URL) => Response) {
	const calls: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		calls.push(url);
		if (url.hostname === "steamcommunity.com") {
			expect(url.href).toBe("https://steamcommunity.com/profiles/765/?xml=1");
			return extras?.(url) ?? new Response(null, { status: 403 });
		}
		if (url.hostname === "avatars.steamstatic.com") {
			expect(url.searchParams.has("key")).toBe(false);
			return extras?.(url) ?? new Response(null, { status: 404 });
		}
		expect(url.hostname).toBe("api.steampowered.com");
		expect(url.searchParams.has("key")).toBe(false);
		expect(request.headers.get("x-webapi-key")).toBe("test-key");
		if (url.pathname === "/ISteamUser/ResolveVanityURL/v1/") {
			expect(url.searchParams.get("vanityurl")).toBe("Vendicated");
			return Response.json({ response: player ? { success: 1, steamid: "765" } : { success: 42 } });
		}
		if (url.pathname === "/ISteamUser/GetPlayerSummaries/v2/") {
			expect(url.searchParams.get("steamids")).toBe("765");
			return Response.json({ response: { players: [{ steamid: "765", ...player }] } });
		}
		expect(url.searchParams.get("steamid")).toBe("765");
		return extras?.(url) ?? new Response(null, { status: 403 });
	});
	return calls;
}

export function componentPayload(html: string) {
	const payload =
		/<script id="discord:component-embed" type="application\/json">(.*?)<\/script>/.exec(
			html,
		)?.[1] ?? "";
	expect(payload).not.toBe("");
	expect(new TextEncoder().encode(payload).length).toBeLessThanOrEqual(3000);
	expect(headingText(payload)).toMatch(/^## \S/);
	return payload;
}

function headingText(payload: string): string {
	const card: unknown = JSON.parse(payload);
	if (!card || typeof card !== "object" || !("component" in card)) {
		throw new Error("Missing embed container");
	}
	// A thumbnail adds a Section around the first Text Display.
	let node = card.component;
	while (node && typeof node === "object") {
		if ("content" in node && typeof node.content === "string") {
			return node.content;
		}
		if (!("components" in node) || !Array.isArray(node.components)) {
			break;
		}
		node = node.components[0];
	}
	throw new Error("Missing embed heading");
}

export function expectHeading(payload: string, title: string, context?: string) {
	const [headline, source] = headingText(payload).split("\n");
	expect(headline).toBe("## " + title);
	if (context === undefined) {
		expect(source).toBeUndefined();
		return;
	}
	expect(source).toMatch(/^-# /);
	expect(source).toContain(context);
}

export const groupResponse = `<?xml version="1.0"?><memberList>
	<groupID64>103582791432902485</groupID64>
	<groupDetails><groupName><![CDATA[A & B]]></groupName>
	<headline>Public group</headline><memberCount>1234</memberCount>
	<avatarFull>https://example.com/img.jpg</avatarFull></groupDetails>
</memberList>`;

export function mockCommunity({
	visibility = 3,
	files = [] as Array<object>,
	reviewers = [] as Array<object>,
	reviewRating = "Very Positive",
	showcases = [] as Array<object>,
	reviewHtml = "",
	reviewStatus = 503,
	storeStatus = 200,
	recentGames = [] as Array<object>,
	recommendations = [] as Array<object>,
	achievements = undefined as Array<object> | undefined,
	playerStats = undefined as object | undefined,
	forumPage = null as object | null,
	publicForum = true,
	forumDetails = {},
	topicFlags = {},
	authorLookup = true,
} = {}) {
	const requests: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		requests.push(url);
		const params = url.searchParams;
		const api =
			url.hostname === "api.steampowered.com" &&
			url.pathname !== "/IForumsService/GetTopicDetails/v1/" &&
			url.pathname !== "/ISteamUserStats/GetNumberOfCurrentPlayers/v1/";
		expect(request.headers.has("cookie")).toBe(false);
		expect(params.has("key")).toBe(false);
		expect(url.href).not.toContain("test-key");
		expect(request.headers.get("x-webapi-key")).toBe(api ? "test-key" : null);
		expect(params.has("tracking")).toBe(false);
		switch (url.origin + url.pathname) {
			case "https://shared.fastly.steamstatic.com/red.png":
				return redPixel();
			case "https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/":
				return Response.json({ response: { result: 1, player_count: 1_234_567 } });
			case "https://store.steampowered.com/api/appdetails":
				expect(params.get("appids")).toBe("730");
				if (storeStatus !== 200) {
					return new Response(null, { status: storeStatus });
				}
				return Response.json({
					730: {
						success: true,
						data: {
							name: "Counter-Strike 2",
							developers: ["Valve"],
							release_date: { coming_soon: false, date: "Aug 21, 2012" },
							achievements: { total: 1 },
							short_description: "A & B",
							header_image: "https://shared.fastly.steamstatic.com/red.png",
						},
					},
				});
			case "https://api.steampowered.com/ISteamUser/ResolveVanityURL/v1/":
				return Response.json({
					response: {
						success: 1,
						steamid: params.get("url_type") === "2" ? "103582791433666425" : "765",
					},
				});
			case "https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2/":
				if (params.get("steamids")?.startsWith("76561197960265729")) {
					if (!authorLookup) {
						return new Response(null, { status: 503 });
					}
					return Response.json({
						response: {
							players: [
								{ steamid: "76561197960265730", personaname: "Ana" },
								{
									steamid: "76561197960265729",
									personaname: "Ven",
									avatarfull: "https://avatars.fastly.steamstatic.com/ven.jpg",
								},
							],
						},
					});
				}
				return Response.json({
					response: {
						players: [
							{
								steamid: "765",
								personaname: "Ven",
								profileurl: profile,
								communityvisibilitystate: visibility,
							},
						],
					},
				});
			case "https://steamcommunity.com/inventory/765/753/6":
			case "https://api.steampowered.com/ISteamUser/GetFriendList/v1/":
				return new Response(null, { status: 403 });
			case "https://api.steampowered.com/IPublishedFileService/QueryFiles/v1/":
			case "https://api.steampowered.com/IPublishedFileService/GetUserFiles/v1/":
				return Response.json({ response: { total: files.length, publishedfiledetails: files } });
			case "https://api.steampowered.com/IPlayerService/GetGameAchievements/v1/":
				return Response.json({ response: { achievements } });
			case "https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v1/":
				return Response.json({ playerstats: playerStats });
			case "https://steamcommunity.com/profiles/765/recommended/":
			case "https://steamcommunity.com/profiles/765/recommended/730/":
				return reviewHtml
					? new Response(reviewHtml, { headers: { "Content-Type": "text/html" } })
					: new Response(null, { status: reviewStatus });
			case "https://api.steampowered.com/IPlayerService/GetProfileCustomization/v1/":
				return Response.json({ response: { customizations: showcases } });
			case "https://api.steampowered.com/IPlayerService/GetRecentlyPlayedGames/v1/":
				return Response.json({ response: { games: recentGames } });
			case "https://api.steampowered.com/IUserReviewsService/GetIndividualRecommendations/v1/":
				return Response.json({ response: { recommendations } });
			case "https://api.steampowered.com/IUserReviewsService/GetAppReviews/v1/":
				return Response.json({
					response: {
						query_summary: {
							total_reviews: 1000,
							total_positive: 825,
							review_score_desc: reviewRating,
						},
						reviews: reviewers,
					},
				});
			case "https://steamcommunity.com/ogg/753/memberslistxml/":
				expect(params.get("xml")).toBe("1");
				return new Response(
					groupResponse
						.replace("103582791432902485", "103582791433530667")
						.replace("A & B", "Steam"),
					{ headers: { "Content-Type": "application/xml" } },
				);
			case "https://steamcommunity.com/gid/103582791433666425/memberslistxml/":
				expect(params.get("xml")).toBe("1");
				return new Response(
					groupResponse
						.replace("103582791432902485", "103582791433666425")
						.replace("A & B", "Workshop Club"),
					{ headers: { "Content-Type": "application/xml" } },
				);
			case "https://steamcommunity.com/ogg/730/memberslistxml/":
			case "https://steamcommunity.com/groups/test/memberslistxml/":
				expect(params.get("xml")).toBe("1");
				return new Response(groupResponse, { headers: { "Content-Type": "application/xml" } });
			case "https://steamcommunity.com/forum/3381077/General/render/0/":
			case "https://steamcommunity.com/forum/3381077/General/render/17/":
			case "https://steamcommunity.com/forum/4009259/General/render/0/":
			case "https://steamcommunity.com/forum/4145017/General/render/0/":
				return forumPage ? Response.json(forumPage) : new Response(null, { status: 503 });
			case "https://api.steampowered.com/IForumsService/GetTopicDetails/v1/": {
				const input: unknown = JSON.parse(params.get("input_json") ?? "");
				if (
					!input ||
					typeof input !== "object" ||
					!("steamid" in input) ||
					!("gidfeature" in input) ||
					typeof input.steamid !== "string" ||
					typeof input.gidfeature !== "string"
				) {
					throw new Error("Missing forum owner or feature ID");
				}
				const globalForum = input.steamid === "103582791433530667";
				const details = {
					is_public_forum: publicForum,
					clanidowner: Number(BigInt.asUintN(32, BigInt(input.steamid))),
					forumtype: "General",
					gidfeature: input.gidfeature,
					name: globalForum ? "Steam Discussions" : "#Discussions_ForumName_General",
					...forumDetails,
				};
				if (forumPage) {
					if (input.gidfeature === "17") {
						details.name = "Troubleshooting";
					}
					return Response.json({
						response: {
							forum_details: details,
							topics: [
								{
									gidforumtopic: "41",
									title: "Deleted topic",
									deleted: true,
									originalpost_accountid: 3,
								},
								{
									gidforumtopic: "42",
									title: "Game news",
									textpreview: "[b]New map[/b]",
									originalpost_accountid: 1,
									replies: 1,
								},
								{ gidforumtopic: "43", title: "Unrequested topic" },
								{ gidforumtopic: "44", title: "Tips &amp; tricks", originalpost_accountid: 2 },
							],
						},
					});
				}
				expect(input).toMatchObject({
					forumtype: "General",
					gidfeature: "0",
					gidtopics: ["42"],
					include_full_text: true,
				});
				return Response.json({
					response: {
						forum_details: details,
						topics: [
							{
								gidforumtopic: "42",
								title: "Topic",
								originalpost_accountid: 1,
								full_text: "[b]First post[/b]",
								originalpost_date: 1_700_000_000,
								lastpost_date: 1_700_000_100,
								replies: 1234,
								...topicFlags,
							},
						],
					},
				});
			}
			case "https://store.steampowered.com/events/ajaxgetpartnerevent":
				expect(params.get("announcement_gid")).toBe("42");
				expect(params.get("clan_accountid")).toBe("4145017");
				return Response.json({
					success: 1,
					event: {
						announcement_body: {
							gid: "42",
							clanid: "4145017",
							headline: "Event",
							body: "[p]Event details[/p]",
						},
					},
				});
			case "https://steamcommunity.com/market/actions":
				return new Response(null, { status: 429 });
			case "https://steamcommunity.com/market/priceoverview/":
				expect(params.get("market_hash_name")).toBe("AK-47 | Redline (Field-Tested)");
				expect(params.get("currency")).toBe("1");
				return Response.json({ success: true, lowest_price: "$8.00", median_price: "$9.00" });
			default:
				throw new Error("Unexpected request for " + url.pathname);
		}
	});
	return requests;
}
