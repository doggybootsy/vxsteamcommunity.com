import { env, exports } from "cloudflare:workers";
import { afterEach, beforeEach, expect, it, vi } from "vite-plus/test";
import emojiIds from "../src/emoji-ids.json";

const emojis: Record<string, string> = emojiIds;
function inlineEmoji(name: string) {
	const id = emojis[`i_${name}`];
	return id ? `<:i_${name}:${id}> ` : "";
}

const OPEN = "https://example.com/open/";
const ITEM_URL = "https://example.com/sharedfiles/filedetails/?id=123";

const item = {
	result: 1,
	creator: "765",
	consumer_app_id: 4000,
	app_name: "Garry's Mod",
	title: "Cool <Mod>",
	file_description: "[h1]Hello[/h1]\n[b]bold[/b] </script>",
	time_created: 1_700_000_000,
	time_updated: 1_710_000_000,
	subscriptions: 1_234_567,
	favorited: 1500,
	tags: [{ tag: "Addon" }],
};

function mockSteam(details: object): void {
	vi.stubGlobal("fetch", async ({ url, cf }: Request) => {
		expect(cf).toEqual({ cacheEverything: true, cacheTtlByStatus: expect.any(Object) });

		return url.includes("GetPlayerSummaries")
			? Response.json({
					response: {
						players: [{ personaname: "doggy", profileurl: "https://steamcommunity.com/id/doggy/" }],
					},
				})
			: Response.json({ response: { publishedfiledetails: [details] } });
	});
}

async function fetchWorker(url: string): Promise<Response> {
	if (!exports.default) {
		throw new Error("The Worker has no default export");
	}

	return exports.default.fetch(url, { redirect: "manual" });
}

beforeEach(() => {
	Object.assign(env, { STEAM_API_KEY: "test-key" });
});

afterEach(() => {
	vi.unstubAllGlobals();
});

it("serves the homepage", async () => {
	const response = await fetchWorker("https://example.com/");
	expect(response.status).toBe(200);
	const html = await response.text();
	expect(html).toContain("<title>vxsteamcommunity.com</title>");
	expect(html).toContain('href="/privacy"');
});

it("serves public files directly without rendering Markdown or contacting Steam", async () => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const latest = await fetchWorker("https://example.com/public/privacy/latest");
	expect(latest.status).toBe(200);
	const date = (await latest.text()).trim();
	expect(date).toBe("2026-24-12");

	const policy = await fetchWorker("https://example.com/public/privacy/" + date + ".md?v=1");
	expect(policy.status).toBe(200);
	expect(await policy.text()).toMatch(/^# Privacy policy/);
	expect(fetch).not.toHaveBeenCalled();
});

it.each(["/public/missing.txt", "/public/src/lib.rs"])(
	"returns a local 404 for %s",
	async (path) => {
		const response = await fetchWorker("https://example.com" + path);
		expect(response.status).toBe(404);
		expect(response.headers.has("location")).toBe(false);
	},
);

it.each(["/privacy", "/privacy/"])("serves %s locally without contacting Steam", async (path) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker("https://example.com" + path);
	expect(response.status).toBe(200);
	const html = await response.text();
	expect(html).toContain("<title>Privacy policy · 2026-24-12 · vxsteamcommunity.com</title>");
	expect(html).toContain("<h1>Privacy policy</h1>");
	expect(html).toContain("<h2>Test section</h2>");
	expect(html).toContain("<li><strong>Bold</strong></li>");
	expect(html).toContain('<a href="/">Home</a>');
	expect(html).not.toContain("{{content}}");
	expect(fetch).not.toHaveBeenCalled();
});

it.each(["https://example.com/", "https://example.com/privacy", OPEN + "app/730/"])(
	"uses the same fresh tint for page styling and browser chrome on %s",
	async (url) => {
		const response = await fetchWorker(url);
		const html = await response.text();
		const tint = /name="theme-color" content="(#[a-f0-9]{6})"/.exec(html)?.[1];

		expect(response.headers.get("cache-control")).toBe("no-store");
		expect(tint).toBeDefined();
		expect(html).toContain(`--tint: ${tint}`);
		expect(html).not.toContain("{{tint}}");
	},
);

it("renders a link preview page for workshop items", async () => {
	mockSteam({ ...item, vote_data: { votes_up: 19, votes_down: 1 } });

	const response = await fetchWorker(ITEM_URL);
	const html = await response.text();

	expect(response.status).toBe(200);
	expect(response.headers.get("content-type")).toBe("text/html; charset=utf-8");
	expect(html).toContain('<meta property="og:title" content="Cool &lt;Mod&gt;">');
	expect(html).toContain('<meta name="twitter:data2" content="1,234,567">');
	expect(html).toContain(`<meta property="og:url" content="${ITEM_URL}">`);

	const payload =
		/<script id="discord:component-embed" type="application\/json">(.*?)<\/script>/.exec(html);
	const { components } = JSON.parse(payload?.[1] ?? "").component;
	const heading: string = components[0].content;
	expect(heading.split("\n")[1]).toBe(
		"by [doggy](https://steamcommunity.com/id/doggy/) for **Garry's Mod**",
	);
	expect(components[1].content).toBe(
		`-# ${inlineEmoji("red_userplus")}1.2M subscribers • ${inlineEmoji("red_heart")}1.5K favorites • ${inlineEmoji("red_thumbsup")}95% positive`,
	);
	expect(components).toContainEqual(
		expect.objectContaining({
			content: expect.stringContaining(
				`${inlineEmoji("red_refresh")}Updated <t:1710000000:R> • ${inlineEmoji("red_calendar")}Posted <t:1700000000:D>`,
			),
		}),
	);
	expect(components).toContainEqual({
		type: 1,
		components: [
			expect.objectContaining({
				label: "Open in Steam",
				url: OPEN + "sharedfiles/filedetails/?id=123",
			}),
			expect.objectContaining({
				url: OPEN + "sharedfiles/filedetails/changelog/123",
			}),
			expect.objectContaining({
				label: "More by creator",
				emoji: emojis.red_user ? { name: "red_user", id: emojis.red_user } : { name: "👤" },
				url: OPEN + "profiles/765/myworkshopfiles/?appid=4000",
			}),
		],
	});
	expect(payload?.[1]).toContain(String.raw`**bold** \u003c/script>`);
});

it("responds with a 404 when Steam doesn't have the item", async () => {
	mockSteam({ result: 9 });

	const response = await fetchWorker(ITEM_URL);
	expect(response.status).toBe(404);
});

const profile = "https://steamcommunity.com/id/Vendicated/";
const preview = "https://example.com/id/Vendicated/";

function redPixel() {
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

function mockProfile(player: object | null, extras?: (url: URL) => Response) {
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
		expect(url.searchParams.get("key")).toBe("test-key");
		if (url.pathname === "/ISteamUser/ResolveVanityURL/v1/") {
			expect(url.searchParams.get("vanityurl")).toBe("Vendicated");
			return Response.json({ response: player ? { success: 1, steamid: "765" } : { success: 42 } });
		}
		if (url.pathname === "/ISteamUser/GetPlayerSummaries/v2/") {
			expect(url.searchParams.get("steamids")).toBe("765");
			return Response.json({ response: { players: [player] } });
		}
		expect(url.searchParams.get("steamid")).toBe("765");
		return extras?.(url) ?? new Response(null, { status: 403 });
	});
	return calls;
}

function profilePayload(html: string) {
	const payload =
		/<script id="discord:component-embed" type="application\/json">(.*?)<\/script>/.exec(
			html,
		)?.[1] ?? "";
	expect(new TextEncoder().encode(payload).length).toBeLessThanOrEqual(3000);
	return payload;
}

it("shows a public profile's bio, animated avatar, badges and three most played games", async () => {
	mockProfile(
		{
			personaname: "Ven",
			profileurl: profile,
			communityvisibilitystate: 3,
			personastate: 1,
			loccountrycode: "DE",
			timecreated: 1_700_000_000,
			avatarfull: "https://avatars.steamstatic.com/test.png",
		},
		(url) => {
			switch (url.pathname) {
				case "/test.png":
					return redPixel();
				case "/ISteamUser/GetFriendList/v1/":
					return Response.json({ friendslist: { friends: [{ steamid: "not-displayed" }] } });
				case "/IPlayerService/GetOwnedGames/v1/":
					return Response.json({
						response: {
							game_count: 4,
							games: [
								{ playtime_forever: 60_000 },
								{ playtime_forever: 120 },
								{ playtime_forever: 90 },
								{ playtime_forever: 5 },
							],
						},
					});
				case "/profiles/765/":
					return new Response("<profile><summary><![CDATA[Hello *Steam*]]></summary></profile>");
				case "/IPlayerService/GetBadges/v1/":
					return Response.json({
						response: { player_level: 30, badges: [{ badgeid: 1 }, { badgeid: 2 }] },
					});
				case "/IPlayerService/GetProfileItemsEquipped/v1/":
					return Response.json({
						response: {
							animated_avatar: { image_large: "items/730/animated.gif" },
							profile_background: { image_large: "items/730/background.jpg" },
						},
					});
				case "/IPlayerService/GetRecentlyPlayedGames/v1/":
					return Response.json({
						response: {
							games: [
								{ appid: 1, name: "Fourth", playtime_2weeks: 5 },
								{ appid: 2, name: "Second", playtime_2weeks: 60 },
								{ appid: 3, name: "First", playtime_2weeks: 135, playtime_forever: 60_023 },
								{ appid: 4, name: "Third", playtime_2weeks: 20 },
							],
						},
					});
				default:
					throw new Error("Unexpected profile API");
			}
		},
	);
	const html = await (await fetchWorker(preview + "?tracking=test")).text();
	const card = JSON.parse(profilePayload(html)).component;
	expect(card.accent_color).toBe(0xff_70_75);
	expect(html).toContain('name="theme-color" content="#ff7075"');
	expect(card.components[0].accessory.media.url).toContain("/items/730/animated.gif");
	expect(card.components[0].accessory).not.toHaveProperty("description");
	const heading: string = card.components[0].components[0].content;
	expect(heading).toBe(
		[
			`## 🇩🇪 [Ven](${profile})`,
			"-# Vendicated",
			`${inlineEmoji("red_trophy")}Level 30 • ${inlineEmoji("red_medal")}2 badges • ${inlineEmoji("red_gridsquare")}4 games`,
			`-# ${inlineEmoji("red_clock")}1,003h played • ${inlineEmoji("red_friends")}1 friend`,
		].join("\n"),
	);
	expect(html).not.toMatch(/Online|not-displayed/);
	expect(card.components[1].content).toBe(String.raw`> Hello \*Steam\*`);
	expect(html).not.toContain("Featured badge");
	const activity = card.components[3];
	expect(activity.accessory.media.url).toBe("https://example.com/covers/3,2,4,1.png");
	expect(activity.accessory).not.toHaveProperty("description");
	expect(activity.components[0].content).toContain(
		[
			"**Recent Activity** – 3h40m • 4 games",
			"[First](https://store.steampowered.com/app/3/) — 2h 15m · 1,000h total",
			"[Second](https://store.steampowered.com/app/2/) — 1h",
			"[Third](https://store.steampowered.com/app/4/) — 20m",
		].join("\n"),
	);
	expect(html).not.toContain("Fourth");
	expect(card.components[5].content).toContain(
		`${inlineEmoji("red_calendar")}Member since <t:1700000000:R>`,
	);
	expect(card.components[6].type).toBe(12);
	expect(card.components[6].items[0].media.url).toContain("/items/730/background.jpg");
	expect(card.components[7].type).toBe(1);
	expect(card.components[7].components[0].emoji).toEqual(
		emojis.red_steam ? { name: "red_steam", id: emojis.red_steam } : { name: "🔗" },
	);
	expect(card.components[7].components).toMatchObject([
		{ label: "Open in Steam", url: OPEN + "id/Vendicated/" },
		{ label: "Games", url: OPEN + "id/Vendicated/games/" },
		{
			label: "Inventory",
			url: OPEN + "id/Vendicated/inventory/",
		},
		{
			label: "Workshop",
			url: OPEN + "id/Vendicated/myworkshopfiles/",
		},
	]);
	expect(html).toContain("3h 40m in the last two weeks");
	expect(html).toContain(`content="0; url=${profile}?tracking=test"`);
});

it("renders identical previews for every Steam presence state", async () => {
	const pages = [];
	for (let personastate = 0; personastate <= 6; personastate++) {
		mockProfile({ personaname: "Ven", profileurl: profile, personastate });
		pages.push(await (await fetchWorker(preview)).text());
	}
	expect(new Set(pages).size).toBe(1);
	expect(pages[0]).not.toMatch(/Online|Offline|Away|Busy|Snooze|Looking to/);
});

it("skips public details for private accounts", async () => {
	const calls = mockProfile({
		personaname: "Ven",
		profileurl: profile,
		communityvisibilitystate: 1,
		personastate: 0,
		gameextrainfo: "Hidden game",
		timecreated: 1_700_000_000,
	});
	const html = await (await fetchWorker("https://example.com/profiles/765/")).text();
	expect(calls).toHaveLength(1);
	expect(JSON.parse(profilePayload(html)).component.components[0].content).toContain(
		`${inlineEmoji("sky_lock")}Private profile`,
	);
	expect(html).not.toMatch(/Hidden game|Member since|Offline|myworkshopfiles/);
	expect(JSON.parse(profilePayload(html)).component.components[1].components).toHaveLength(1);
});

it("keeps the profile when optional API calls fail", async () => {
	const calls = mockProfile({
		personaname: "Ven",
		profileurl: profile,
		communityvisibilitystate: 3,
		personastate: 1,
		gameextrainfo: "Portal 2",
	});
	const html = await (await fetchWorker(preview)).text();
	expect(calls).toHaveLength(8);
	expect(JSON.parse(profilePayload(html)).component.accent_color).toBe(0x66_c0_f4);
	expect(html).toContain("Playing **Portal 2**");
	expect(html).not.toMatch(/Recent Activity|Level 0|0 badges/);
});

it("omits unavailable friend and playtime totals without losing public counts", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, (url) => {
		if (url.pathname === "/IPlayerService/GetOwnedGames/v1/") {
			return Response.json({ response: { game_count: 2, games: [{ playtime_forever: 42 }, {}] } });
		}
		return new Response(null, { status: 403 });
	});
	const html = await (await fetchWorker(preview)).text();
	expect(html).toContain("2 games");
	expect(html).not.toMatch(/42m|0m played|friends|Recent Activity/);
});

it("fits the Discord payload budget even after escaping long Markdown text", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, (url) => {
		if (url.hostname === "steamcommunity.com") {
			return new Response(`<profile><summary><![CDATA[${"<".repeat(240)}]]></summary></profile>`);
		}
		return Response.json({
			response: {
				games: [1, 2, 3].map((appid) => ({ appid, name: "<".repeat(80), playtime_2weeks: 1 })),
			},
		});
	});
	const html = await (await fetchWorker(preview)).text();
	expect(JSON.parse(profilePayload(html)).component.components[0].content).toContain("Ven");
});

it("renders a custom Steam profile and redirects to Steam", async () => {
	const avatar = "https://avatars.steamstatic.com/example.jpg";
	mockProfile({
		personaname: "Ven & Co",
		profileurl: profile,
		avatarfull: avatar,
		gameextrainfo: "Portal 2",
		timecreated: 1_700_000_000,
	});
	const response = await fetchWorker(preview);
	expect(response.status).toBe(200);
	const html = await response.text();
	expect(html).toContain(`content="0; url=${profile}"`);
	expect(html).toContain('<meta property="og:title" content="Ven &amp; Co">');
	expect(html).toContain(`<meta property="og:image" content="${avatar}">`);
	const payload =
		/<script id="discord:component-embed" type="application\/json">(.*?)<\/script>/.exec(html);
	const header = JSON.parse(payload?.[1] ?? "").component.components[0];
	expect(header.accessory.media.url).toBe(avatar);
	expect(header.components[0].content).toContain(`## [Ven & Co](${profile})\n`);
	expect(header.components[0].content).toContain(
		`\n${inlineEmoji("sky_play")}Playing **Portal 2**`,
	);
});

it("supports profiles without public activity or a trailing slash", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile });
	const html = await (await fetchWorker(preview.slice(0, -1))).text();
	expect(html).toContain(`## [Ven](${profile})`);
	expect(html).not.toContain("Member since");
});

it("returns 404 for unknown profile names", async () => {
	mockProfile(null);
	expect((await fetchWorker(preview)).status).toBe(404);
});

it("looks up numeric profiles without resolving a vanity name", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile });
	const html = await (await fetchWorker("https://example.com/profiles/765/")).text();
	expect(html).toContain("## [Ven](https://steamcommunity.com/profiles/765/)");
});

it("decodes Steam entities once before formatting Discord and Open Graph text", async () => {
	mockSteam({
		...item,
		title: "A & B &quot;Mod&quot;",
		file_description: "[b]It&#39;s &#x201C;good&#x201D;[/b] &unknown; &amp;quot; &lt;/script&gt;",
	});
	const html = await (await fetchWorker(ITEM_URL)).text();
	const parts: Array<{ content?: string }> = JSON.parse(profilePayload(html)).component.components;
	const content = parts.map((part) => part.content).join("\n");
	expect(content).toContain('A & B "Mod"');
	expect(content).toContain("**It's “good”** &unknown; &quot; </script>");
	expect(html).toContain('<meta property="og:title" content="A &amp; B &quot;Mod&quot;">');
});

it("supports the Workshop alias and displays shared screenshots without subscriber counts", async () => {
	mockSteam({ ...item, title: "", file_type: 5, views: 1234 });
	const html = await (await fetchWorker("https://example.com/workshop/filedetails/?id=123")).text();
	expect(html).toContain(
		'content="0; url=https://steamcommunity.com/workshop/filedetails/?id=123"',
	);
	expect(html).toContain('<meta property="og:title" content="Screenshot">');
	expect(html).toContain('<meta name="twitter:data2" content="1,234">');
	expect(JSON.parse(profilePayload(html)).component.components[1].content).toContain(
		`${inlineEmoji("red_camera")}Screenshot • ${inlineEmoji("red_eye")}1.2K views`,
	);
	expect(html).not.toContain("subscribers");
	expect(html).not.toContain("Changelog");
});

const groupResponse = `<?xml version="1.0"?><memberList>
	<groupID64>103582791432902485</groupID64>
	<groupDetails><groupName><![CDATA[A & B]]></groupName>
	<headline>Public group</headline><memberCount>1234</memberCount>
	<avatarFull>https://example.com/img.jpg</avatarFull></groupDetails>
</memberList>`;

function mockCommunity({
	visibility = 3,
	files = [] as Array<object>,
	reviewers = [] as Array<object>,
} = {}) {
	const requests: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		requests.push(url);
		const params = url.searchParams;
		const api = url.hostname === "api.steampowered.com";
		expect(request.headers.has("cookie")).toBe(false);
		expect(params.get("key")).toBe(api ? "test-key" : null);
		expect(url.href.includes("test-key")).toBe(api);
		expect(params.has("tracking")).toBe(false);
		switch (url.origin + url.pathname) {
			case "https://shared.fastly.steamstatic.com/red.png":
				return redPixel();
			case "https://store.steampowered.com/api/appdetails":
				expect(params.get("appids")).toBe("730");
				return Response.json({
					730: {
						success: true,
						data: {
							name: "Counter-Strike 2",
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
				return Response.json({
					response: {
						players: [
							{ personaname: "Ven", profileurl: profile, communityvisibilitystate: visibility },
						],
					},
				});
			case "https://api.steampowered.com/IPublishedFileService/GetUserFiles/v1/":
				return Response.json({ response: { total: files.length, publishedfiledetails: files } });
			case "https://api.steampowered.com/IUserReviewsService/GetAppReviews/v1/":
				return Response.json({
					response: {
						query_summary: {
							total_reviews: 1000,
							total_positive: 825,
							review_score_desc: "Very Positive",
						},
						reviews: reviewers,
					},
				});
			case "https://steamcommunity.com/ogg/730/memberslistxml/":
			case "https://steamcommunity.com/ogg/753/memberslistxml/":
			case "https://steamcommunity.com/groups/test/memberslistxml/":
				expect(params.get("xml")).toBe("1");
				return new Response(groupResponse, { headers: { "Content-Type": "application/xml" } });
			case "https://api.steampowered.com/IForumsService/GetTopicDetails/v1/":
				expect(JSON.parse(params.get("input_json") ?? "")).toMatchObject({
					steamid: "103582791432902485",
					gidfeature: "0",
					gidtopics: ["42"],
				});
				return Response.json({
					response: {
						forum_details: { is_public_forum: true },
						topics: [
							{
								gidforumtopic: "42",
								title: "Topic",
								originalpost_accountid: 1,
								full_text: "[b]First post[/b]",
							},
						],
					},
				});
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

it.each([
	["app/730/images/", "red_paintpalette", "Artwork"],
	["app/730/discussions/", "red_forum", "Discussions"],
	["app/730/discussions/0/42/", "sky_chat", "Discussion"],
	["profiles/765/friends/", "sky_friends", "Friends"],
	["market/search?q=hat&appid=730", "red_magnifyingglass", "Search results for hat"],
	[
		"market/listings/730/AK-47%20%7C%20Redline%20%28Field-Tested%29",
		"sky_bill",
		"Counter-Strike 2",
	],
])("shows the default icon on %s", async (path, key, label) => {
	mockCommunity();
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const card = JSON.parse(profilePayload(html)).component;
	expect(JSON.stringify(card)).toContain(inlineEmoji(key) + label);
});

const publishedFile = {
	result: 1,
	publishedfileid: "123",
	creator: "765",
	title: "The first map",
	visibility: 0,
	app_name: "Counter-Strike 2",
	consumer_appid: 730,
};

it("keeps Workshop filters and ignores unrelated query fields and anchors", async () => {
	const requests = mockCommunity({ files: [publishedFile] });
	const path =
		"id//Vendicated///myworkshopfiles//?tracking=x&section=guides&appid=730&p=2&foo=bar#123";
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const api = requests.find((request) => request.pathname.endsWith("/GetUserFiles/v1/"));
	expect(JSON.parse(api?.searchParams.get("input_json") ?? "")).toMatchObject({
		appid: 730,
		filetype: 10,
		page: 2,
	});
	expect(profilePayload(html)).toContain("The first map");
	expect(html).toContain(
		"https://steamcommunity.com/id/Vendicated/myworkshopfiles/?tracking=x&amp;section=guides",
	);
});

it("keeps profile actions clean with duplicate slashes, a query and an anchor", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile });
	const html = await (
		await fetchWorker("https://example.com//id///Vendicated///?ref=foo#inventory")
	).text();
	const payload = profilePayload(html);
	expect(payload).toContain(OPEN + "id/Vendicated/games/");
	expect(payload).not.toMatch(/ref=foo|#inventory/);
});

it("handles a slash after a shared file ID without rewriting other query values", async () => {
	mockSteam(item);
	const html = await (
		await fetchWorker("https://example.com/sharedfiles//filedetails///?src=a//b&id=123/#comments")
	).text();
	expect(profilePayload(html)).toContain(OPEN + "sharedfiles/filedetails/?src=a//b&id=123");
});

it("keeps the file ID when a long tracking query would overflow the card", async () => {
	mockSteam(item);
	const query = "tracking=" + "x".repeat(3500);
	const html = await (await fetchWorker(ITEM_URL + "&" + query)).text();
	const payload = profilePayload(html);
	expect(payload).toContain(OPEN + "sharedfiles/filedetails/?id=123");
	expect(payload).not.toContain("tracking=");
	expect(html).toContain("https://steamcommunity.com/sharedfiles/filedetails/?id=123&amp;" + query);
});

it("normalizes Steam launch paths while retaining encoded query data", async () => {
	const html = await (
		await fetchWorker(OPEN + "/market///search//?q=hat%23blue%2F&appid=730#results")
	).text();
	expect(html).toContain(
		'href="steam://openurl/https://steamcommunity.com/market/search/?q=hat%23blue%2F&amp;appid=730"',
	);
});

it.each([
	["id/Vendicated/myworkshopfiles", 0, 0, "Workshop"],
	["profiles/765/myworkshopfiles/?appid=730", 730, 0, "Workshop for Counter-Strike 2"],
	[
		"profiles/765/myworkshopfiles/?section=guides&appid=730",
		730,
		10,
		"Guides for Counter-Strike 2",
	],
	["id/Vendicated/myworkshopfiles/?section=collections", 0, 1, "Collection"],
	["id/Vendicated/images/", 0, 2, "Artwork"],
	["profiles/765/videos/", 0, 3, "Videos"],
	["profiles/765/screenshots/", 0, 4, "Screenshots"],
])("links public submissions on %s", async (path, appid, filetype, section) => {
	const requests = mockCommunity({ files: [publishedFile] });
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const url = requests.find((r) => r.pathname.endsWith("/GetUserFiles/v1/"));
	expect(JSON.parse(url?.searchParams.get("input_json") ?? "")).toMatchObject({
		steamid: "765",
		appid,
		filetype,
		numperpage: 3,
		type: "myfiles",
	});
	expect(html).toContain(`<meta property="og:title" content="Ven’s ${section}">`);
	const payload = profilePayload(html);
	expect(payload).toContain("1 public item");
	expect(payload).toContain(
		"[The first map](https://steamcommunity.com/sharedfiles/filedetails/?id=123)",
	);
	expect(payload).toContain(OPEN + path);
});

it("renders artwork and stats beside each Workshop item, with a text fallback", async () => {
	const image = "https://images.steamusercontent.com/ugc/123/preview/";
	mockCommunity({
		files: [
			{
				...publishedFile,
				preview_url: image,
				subscriptions: 2400,
				favorited: 70,
				time_updated: 1_700_000_000,
			},
			{
				...publishedFile,
				publishedfileid: "456",
				title: "Another map",
				preview_url: "https://example.com/tracker.png",
			},
		],
	});
	const html = await (
		await fetchWorker("https://example.com/id/Vendicated/myworkshopfiles/")
	).text();
	const { components } = JSON.parse(profilePayload(html)).component;
	expect(components[2].accessory.media.url).toBe(image);
	const text = components[2].components[0].content;
	expect(text).toContain("2.4K subscribers");
	expect(text).toContain("70 favorites");
	expect(text).toContain("Updated <t:1700000000:R>");
	expect(components[4].content).toContain("Another map");
	expect(html).not.toContain("tracker.png");
});

it("separates the full game rating from the sample of latest reviews", async () => {
	mockCommunity({
		reviewers: [true, false].map((voted_up, i) => ({
			author: { steamid: String(i + 1) },
			review: "unquoted",
			voted_up,
		})),
	});
	const html = await (await fetchWorker("https://example.com/app/730/reviews/")).text();
	const { components } = JSON.parse(profilePayload(html)).component;
	expect(components[1].items[0].media.url).toBe("https://shared.fastly.steamstatic.com/red.png");
	expect(components[2].content).toContain("### Very Positive");
	expect(components[2].content).toContain("**83%** positive across **1,000** reviews");
	expect(components[4].content).toContain("Latest 2 reviews • **50%** positive");
	expect(html).not.toContain("unquoted");
});

it("does not link private, banned or unrelated uploads", async () => {
	mockCommunity({
		files: [
			{ ...publishedFile, visibility: 1 },
			{ ...publishedFile, banned: true },
			{ ...publishedFile, creator: "999" },
		],
	});
	const html = await (
		await fetchWorker("https://example.com/id/Vendicated/myworkshopfiles/")
	).text();
	expect(html).not.toContain("The first map");
	expect(html).not.toContain("3 public items");
});

it("does not request a private profile's files", async () => {
	const requests = mockCommunity({ visibility: 1, files: [publishedFile] });
	const html = await (
		await fetchWorker("https://example.com/profiles/765/myworkshopfiles/")
	).text();
	expect(requests).toHaveLength(1);
	expect(html).toContain("Private profile");
	expect(html).not.toContain("The first map");
});

it("matches only the requested review author and strips BBCode", async () => {
	const requests = mockCommunity({
		reviewers: [
			{ author: { steamid: "999" }, review: "wrong author", voted_up: true },
			{
				author: { steamid: "765", playtime_at_review: 65 },
				review: "[b]Try again[/b]",
				voted_up: false,
				votes_up: 15,
			},
		],
	});
	const html = await (
		await fetchWorker("https://example.com/profiles/765/recommended/730/")
	).text();
	const url = requests.find((r) => r.pathname.endsWith("/GetAppReviews/v1/"));
	expect(JSON.parse(url?.searchParams.get("input_json") ?? "")).toMatchObject({
		appid: 730,
		num_per_page: 100,
		languages: ["all"],
	});
	expect(html).toContain("Not recommended • 1h 5m at review time • 15 found helpful");
	expect(JSON.parse(profilePayload(html)).component.components[1].content).toBe("> Try again");
	expect(html).not.toMatch(/wrong author|\[b\]/);
});

it("uses Steam artwork for community tints and skips third-party images", async () => {
	const requests = mockCommunity();
	const game = await (await fetchWorker("https://example.com/app/730/")).text();
	expect(JSON.parse(profilePayload(game)).component.accent_color).toBe(0xff_70_75);
	expect(game).toContain('name="theme-color" content="#ff7075"');
	const group = await (await fetchWorker("https://example.com/groups/test/")).text();
	expect(JSON.parse(profilePayload(group)).component.accent_color).toBe(0x66_c0_f4);
	expect(requests.map((url) => url.href)).not.toContain("https://example.com/img.jpg");
});

it.each([
	["app/730/?tracking=1", "Counter-Strike 2", "A &amp; B"],
	[
		"app/730/reviews/",
		"Counter-Strike 2 :: Reviews",
		"Very Positive • 83% positive • 1,000 reviews",
	],
	["id/Vendicated/recommended/", "Ven :: Reviews", "Browse reviews on Steam"],
	["profiles/765/reviews/", "Ven :: Reviews", "Browse reviews on Steam"],
	["workshop/browse/?appid=730", "Counter-Strike 2 :: Workshop", "A &amp; B"],
	[
		"id/Vendicated/recommended/730/",
		"Ven :: Review for Counter-Strike 2",
		"Read the review on Steam",
	],
	["profiles/765/inventory/", "Ven :: Inventory", "Inventory"],
	["app/730/discussions/0/42/", "Topic :: A &amp; B", "by Ven\nFirst post"],
	["groups/test/discussions/0/42/", "Topic :: A &amp; B", "by Ven\nFirst post"],
	["discussions/forum/0/42/", "Topic :: A &amp; B", "by Ven\nFirst post"],
	["groups/test/", "A &amp; B", "Public group • 1,234 members"],
	["groups/steamworks/announcements/detail/42", "Event", "Event details"],
	[
		"market/listings/730/AK-47%20%7C%20Redline%20%28Field-Tested%29",
		"AK-47 | Redline (Field-Tested)",
		"Counter-Strike 2 • Lowest $8.00 USD • Median $9.00 USD",
	],
	[
		"market/search?q=red%20hat&appid=730",
		"Counter-Strike 2 :: Community Market",
		"Search results for red hat",
	],
])("previews %s through Steam APIs", async (path, title, description) => {
	const destination = "https://steamcommunity.com/" + path;
	const requests = mockCommunity();
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	expect(requests.length).toBeGreaterThan(0);
	expect(requests.map((url) => url.href)).not.toContain(destination);
	expect(html).toContain(`<meta property="og:title" content="${title}">`);
	expect(html).toContain(`<meta property="og:description" content="${description}">`);
	expect(html).toContain(`content="0; url=${destination.replaceAll("&", "&amp;")}"`);
	const payload =
		/<script id="discord:component-embed" type="application\/json">(.*?)<\/script>/.exec(html);
	const { components } = JSON.parse(payload?.[1] ?? "").component;
	expect(components).toContainEqual(
		expect.objectContaining({
			components: [
				expect.objectContaining({
					label: "Open in Steam",
					url: OPEN + path,
				}),
			],
		}),
	);
});

it.each(["app/730/", "groups/test/", "market/listings/730/Example"])(
	"never falls back to HTML for %s",
	async (path) => {
		const fetch = vi.fn(
			async () =>
				new Response('<title>Page title</title><meta property="og:title" content="Not API data">'),
		);
		vi.stubGlobal("fetch", fetch);
		const response = await fetchWorker("https://example.com/" + path);
		expect(response.status).toBe(302);
		expect(response.headers.get("location")).toBe("https://steamcommunity.com/" + path);
		expect(fetch).not.toHaveBeenCalledWith(
			expect.objectContaining({ url: "https://steamcommunity.com/" + path }),
		);
	},
);

it.each([
	"login/",
	"account/",
	"tradeoffer/new/?partner=123&token=test",
	"profiles/nope/",
	"profiles/765/myworkshopfiles/?browsefilter=mysubscriptions",
	"id/Vendicated/myworkshopfiles/?section=favorites",
	"id/Vendicated/myworkshopfiles/?appid=bad",
	"app/730/unknown",
	"/example.net/",
])("redirects %s without making a Steam request", async (path) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker("https://example.com/" + path);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe("https://steamcommunity.com/" + path);
	expect(fetch).not.toHaveBeenCalled();
});

it.each([
	"id/Vendicated/",
	"id/Vendicated/games/",
	"profiles/765/myworkshopfiles/?appid=4000",
	"sharedfiles/filedetails/?id=123",
	"sharedfiles/filedetails/changelog/123",
	"market/search?q=hat%26cap&appid=730",
	"market/listings/730/AK-47%20%7C%20Redline%20%28Field-Tested%29",
])("hands the button destination to the Steam client for %s", async (path) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker(OPEN + path);
	expect(response.status).toBe(200);
	const html = await response.text();
	const destination = "https://steamcommunity.com/" + path.replaceAll("&", "&amp;");
	expect(html).toContain(`href="steam://openurl/${destination}"`);
	expect(html).toContain(`href="${destination}"`);
	expect(html).toContain('document.getElementById("steam").click()');
	expect(html).not.toContain("discord:component-embed");
	expect(fetch).not.toHaveBeenCalled();
});

it.each([
	"",
	"/example.org/",
	"privacy",
	"https://example.org/",
	"login/",
	"tradeoffer/new/",
	"sharedfiles/filedetails/changelog/abc",
])("refuses non-preview launch destinations at %s", async (path) => {
	const response = await fetchWorker(OPEN + path);
	expect(response.status).toBe(404);
	expect(await response.text()).not.toContain("steam://");
});

it.each([preview, "https://example.com/profiles/765/"])(
	"uses the top nine covers by default for %s",
	async (page) => {
		const ids = [620, 42, 70, 2, 10, 8, 52, 730, 440, 999];
		mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, (url) => {
			if (url.pathname !== "/IPlayerService/GetRecentlyPlayedGames/v1/") {
				return new Response(null, { status: 403 });
			}
			return Response.json({
				response: {
					games: ids.map((appid, i) => ({
						appid,
						name: "Game " + i,
						playtime_2weeks: 40 - i,
						playtime_forever: 120,
					})),
				},
			});
		});
		const activity = async () => profilePayload(await (await fetchWorker(page)).text());
		const row = JSON.parse(await activity()).component.components[2];
		expect(row.accessory.media.url).toBe(
			"https://example.com/covers/620,42,70,2,10,8,52,730,440.png",
		);
		expect(row.components[0].content).toContain("10 games");
		expect(row.components[0].content).toContain(
			"[Game 0](https://store.steampowered.com/app/620/) — 40m · 2h total",
		);
		expect(row.components[0].content).not.toContain("Game 3");
		ids.splice(0, 9);
		const single = JSON.parse(await activity()).component.components[2];
		expect(single.accessory.media.url).toBe("https://example.com/covers/999.png");
		expect(single.components[0].content).toContain("40m • 1 game");
	},
);

it.each(["", "0", "01", "2,2", "1,,2", "1,2,3,4,5,6,7,8,9,10", "4294967296", "nope"])(
	"rejects invalid cover IDs %s before fetching",
	async (ids) => {
		const fetch = vi.fn();
		vi.stubGlobal("fetch", fetch);
		expect((await fetchWorker("https://example.com/covers/" + ids + ".png")).status).toBe(400);
		expect(fetch).not.toHaveBeenCalled();
	},
);

it("builds a PNG from public Steam cover assets and skips missing artwork", async () => {
	const calls: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		calls.push(url);
		if (url.hostname === "api.steampowered.com") {
			return Response.json({
				response: {
					store_items: [44, 33, 22].map((id) => ({
						id,
						assets: {
							asset_url_format: "steam/apps/" + id + "/${FILENAME}",
							library_capsule: id === 22 ? undefined : "cover.jpg",
							header: "header.jpg",
						},
					})),
				},
			});
		}
		return url.pathname.includes("/44/") ? new Response("broken") : redPixel();
	});
	const response = await fetchWorker("https://example.com/covers/33,22,44,55.png");
	expect(response.status).toBe(200);
	expect(response.headers.get("content-type")).toBe("image/png");
	expect(response.headers.get("cache-control")).toContain("max-age=300");
	const png = new DataView(await response.arrayBuffer());
	expect(png.getUint32(0)).toBe(0x89_50_4e_47);
	expect(png.getUint32(16)).toBe(204);
	expect(png.getUint32(20)).toBe(204);
	expect(calls[0].pathname).toBe("/IStoreBrowseService/GetItems/v1/");
	expect(JSON.parse(calls[0].searchParams.get("input_json") ?? "").ids).toEqual(
		[33, 22, 44, 55].map((appid) => ({ appid })),
	);
	expect(calls.some((url) => url.searchParams.has("key"))).toBe(false);
	expect(calls.slice(1).map((url) => url.href)).toEqual(
		["33/cover.jpg", "22/header.jpg", "44/cover.jpg"].map(
			(path) => "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/" + path,
		),
	);
});
