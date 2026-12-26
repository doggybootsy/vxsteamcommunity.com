import { env } from "cloudflare:workers";
import { expect, it, vi } from "vite-plus/test";
import {
	OPEN,
	fetchWorker,
	componentPayload,
	expectHeading,
	mockCommunity,
	mockProfile,
	preview,
	profile,
	redPixel,
} from "./worker";

import emojiIds from "../src/emoji-ids.json";

const emojis: Record<string, string> = emojiIds;
function inlineEmoji(name: string) {
	const key = emojis[`i_${name}`] ? `i_${name}` : name;
	return emojis[key] ? `<:${key}:${emojis[key]}> ` : "";
}

const ITEM_URL = "https://example.com/sharedfiles/filedetails/?id=123";

const item = {
	result: 1,
	visibility: 0,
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

function mockSteam(details: object, personaname = "doggy"): void {
	vi.stubGlobal("fetch", async ({ url, cf }: Request) => {
		expect(cf).toEqual({ cacheEverything: true, cacheTtlByStatus: expect.any(Object) });

		return url.includes("GetPlayerSummaries")
			? Response.json({
					response: {
						players: [
							{
								steamid: "765",
								personaname,
								profileurl: "https://steamcommunity.com/id/doggy/",
							},
						],
					},
				})
			: Response.json({ response: { publishedfiledetails: [details] } });
	});
}

it("serves the homepage", async () => {
	const response = await fetchWorker("https://example.com/");
	expect(response.status).toBe(200);
	const html = await response.text();
	expect(html).toContain("<title>vxsteamcommunity.com</title>");
	expect(html).toContain('href="/privacy"');
});

it("serves the privacy manifest and raw Markdown from the asset root", async () => {
	const manifest = await env.ASSETS.fetch("https://example.com/privacy/info");
	expect(manifest.status).toBe(200);
	const { latest: date, policies } = await manifest.json<{
		latest: string;
		policies: Array<string>;
	}>();
	expect(date).toBe("2026-24-12");
	expect(policies).toContain(date);

	const policy = await env.ASSETS.fetch("https://example.com/privacy/" + date + ".md?v=1");
	expect(policy.status).toBe(200);
	expect(await policy.text()).toContain("## Test section");

	const archived = await env.ASSETS.fetch("https://example.com/privacy/2026-23-12.md");
	expect(archived.status).toBe(200);
	expect(await archived.text()).toContain("## Archived policy");
});

it.each([
	"/public",
	"/public/",
	"/public/privacy/info",
	"/public/privacy/2026-24-12.md?v=1",
	"/public/missing.txt",
	"/public/src/lib.rs",
])("uses the normal Steam redirect for %s", async (path) => {
	const response = await fetchWorker("https://example.com" + path);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe("https://steamcommunity.com" + path);
});

it.each(["/privacy", "/privacy/"])("serves %s locally without contacting Steam", async (path) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker("https://example.com" + path);
	expect(response.status).toBe(200);
	const html = await response.text();
	expect(html).toContain("<title>Privacy policy · 2026-24-12 · vxsteamcommunity.com</title>");
	expect(html).toContain("<h1>Privacy Policy</h1>");
	expect(html).toContain("<strong>Last updated December 24, 2026</strong>");
	expect(html).toContain("<h2>Test section</h2>");
	expect(html).toContain("<li><strong>Bold</strong></li>");
	expect(html).toContain('<a href="/">Home</a>');
	expect(html).toContain('<a href="/privacy/2026-23-12.md">December 23, 2026</a>');
	expect(html).not.toContain('href="/privacy/2026-24-12.md"');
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
		`-# ${inlineEmoji("red_tools")}Workshop item by [doggy](https://steamcommunity.com/id/doggy/) for **Garry's Mod**`,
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

it.each([
	{ visibility: 1 },
	{ visibility: undefined },
	{ banned: true },
	{ publishedfileid: "987" },
])("skips author and artwork requests for inaccessible files %j", async (overrides) => {
	const fetch = vi.fn(async () =>
		Response.json({ response: { publishedfiledetails: [{ ...item, ...overrides }] } }),
	);
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker(ITEM_URL);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(
		"https://steamcommunity.com/sharedfiles/filedetails/?id=123",
	);
	expect(fetch).toHaveBeenCalledTimes(1);
	expect(await response.text()).not.toContain(item.title);
});

it("lets Steam handle an item that is missing from the API", async () => {
	mockSteam({ result: 9 });
	const response = await fetchWorker(ITEM_URL);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(
		"https://steamcommunity.com/sharedfiles/filedetails/?id=123",
	);
});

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
	const card = JSON.parse(componentPayload(html)).component;
	expect(card.accent_color).toBe(0xff_70_75);
	expect(html).toContain('name="theme-color" content="#ff7075"');
	expect(card.components[0].accessory.media.url).toContain("/items/730/animated.gif");
	expect(card.components[0].accessory).not.toHaveProperty("description");
	const heading: string = card.components[0].components[0].content;
	expect(heading).toBe(
		[
			`## 🇩🇪 [Ven](${profile})`,
			`-# ${inlineEmoji("red_user")}Vendicated`,
			`-# ${inlineEmoji("red_trophy")}Level 30 • ${inlineEmoji("red_medal")}2 badges • ${inlineEmoji("red_friends")}1 friend`,
			`-# ${inlineEmoji("red_gridsquare")}4 games • ${inlineEmoji("red_clock")}1,003h played`,
		].join("\n"),
	);
	expect(html).not.toMatch(/Online|not-displayed/);
	expect(card.components[1].content).toBe(String.raw`> Hello \*Steam\*`);
	expect(html).not.toContain("Featured badge");
	const activity = card.components[3];
	expect(activity.accessory.media.url).toBe("https://example.com/@/covers/3,2,4,1.png");
	expect(activity.accessory).not.toHaveProperty("description");
	expect(activity.components[0].content).toContain(
		[
			"**Recent activity**",
			"-# Last two weeks • 3h 40m • 4 games",
			"[First](https://store.steampowered.com/app/3/) — 2h 15m · 1,000h total",
			"[Second](https://store.steampowered.com/app/2/) — 1h",
			"[Third](https://store.steampowered.com/app/4/) — 20m",
		].join("\n"),
	);
	expect(html).not.toContain("Fourth");
	expect(card.components[4].type).toBe(12);
	expect(card.components[4].items[0].media.url).toContain("/items/730/background.jpg");
	expect(card.components[6].content).toContain(
		`${inlineEmoji("red_calendar")}Member since <t:1700000000:D>`,
	);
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

it("samples the public avatar even when an old link specifies a color", async () => {
	const avatar = "https://avatars.steamstatic.com/ven.jpg";
	const calls = mockProfile(
		{ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3, avatarfull: avatar },
		(url) => (url.href === avatar ? redPixel() : new Response(null, { status: 403 })),
	);
	const response = await fetchWorker("http://localhost/profiles/765/?tint=mint");
	const html = await response.text();
	const payload = componentPayload(html);
	expect(JSON.parse(payload).component.accent_color).toBe(0xff_70_75);
	expect(payload).toContain(avatar);
	expect(html).not.toContain("tint=");
	expect(calls.map((url) => url.href)).toContain(avatar);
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
	expect(JSON.parse(componentPayload(html)).component.components[0].content).toContain(
		`-# ${inlineEmoji("sky_lock")}Private profile`,
	);
	expect(html).not.toMatch(/Hidden game|Member since|Offline|myworkshopfiles/);
	expect(JSON.parse(componentPayload(html)).component.components[1].components).toHaveLength(1);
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
	expect(JSON.parse(componentPayload(html)).component.accent_color).toBe(0x66_c0_f4);
	expect(html).toContain("Playing **Portal 2**");
	expect(html).not.toMatch(/Recent activity|Level 0|0 badges/);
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
	expect(html).not.toMatch(/42m|0m played|friends|Recent activity/);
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
	expect(JSON.parse(componentPayload(html)).component.components[0].content).toContain("Ven");
});

it("renders a custom Steam profile and redirects to Steam", async () => {
	const avatar = "https://avatars.steamstatic.com/example.jpg";
	mockProfile({
		personaname: "Ven & Co",
		communityvisibilitystate: 3,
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

it("opens Steam for unknown profile names", async () => {
	mockProfile(null);
	const response = await fetchWorker(preview);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(profile);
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
	const parts: Array<{ content?: string }> = JSON.parse(componentPayload(html)).component
		.components;
	const content = parts.map((part) => part.content).join("\n");
	expect(content).toContain('A & B "Mod"');
	expect(content).toContain("**It's “good”** &unknown; &quot; </script>");
	expect(html).toContain('<meta property="og:title" content="A &amp; B &quot;Mod&quot;">');
});

it("preserves literal punctuation in shared artwork titles and creator links", async () => {
	mockSteam({ ...item, file_type: 3, title: "Hey. Welcome to the tea &lt;3" }, "Creator | &lt;3");
	const html = await (
		await fetchWorker("https://example.com/sharedfiles/filedetails/?id=850498968&a")
	).text();
	const payload = componentPayload(html);
	const heading = JSON.parse(payload).component.components[0].components[0].content;
	expect(heading).toContain(
		"## [Hey. Welcome to the tea <3](https://steamcommunity.com/sharedfiles/filedetails/?id=850498968)",
	);
	expect(heading).toContain("by [Creator | <3](https://steamcommunity.com/id/doggy/)");
	expect(payload).toContain(String.raw`tea \u003c3`);
	expect(html).toContain('property="og:title" content="Hey. Welcome to the tea &lt;3"');
});

it("keeps hearts and punctuation in profile links", async () => {
	mockProfile({
		personaname: "Player_one | <3 #2",
		profileurl: profile,
		communityvisibilitystate: 3,
	});
	const html = await (await fetchWorker(preview)).text();
	expect(JSON.parse(componentPayload(html)).component.components[0].content).toContain(
		`## [Player_one | <3 #2](${profile})`,
	);
});

it("supports the Workshop alias and displays shared screenshots without subscriber counts", async () => {
	mockSteam({ ...item, title: "", file_type: 5, views: 1234 });
	const html = await (await fetchWorker("https://example.com/workshop/filedetails/?id=123")).text();
	expect(html).toContain(
		'content="0; url=https://steamcommunity.com/workshop/filedetails/?id=123"',
	);
	expect(html).toContain('<meta property="og:title" content="Screenshot">');
	expect(html).toContain('<meta name="twitter:data2" content="1,234">');
	const header = JSON.parse(componentPayload(html)).component.components[0];
	expect(header.accessory.media.url).toBe("https://example.com/@/game-icons/4000.png");
	expect(header.components[0].content).toContain(`-# ${inlineEmoji("red_camera")}Screenshot by `);
	expect(header.components[1].content).toContain(`${inlineEmoji("red_eye")}1.2K views`);
	expect(html).not.toContain("subscribers");
	expect(html).not.toContain("Changelog");
});

it.each([
	["app/730/images/", "red_paintpalette", "Counter-Strike 2"],
	["app/730/discussions/", "red_forum", "Counter-Strike 2"],
	["app/730/discussions/0/42/", "sky_chat", "Discussion in A & B"],
	["market/search?q=hat&appid=730", "red_magnifyingglass", "Search results for hat"],
	[
		"market/listings/730/AK-47%20%7C%20Redline%20%28Field-Tested%29",
		"sky_shop",
		"Counter-Strike 2",
	],
])("shows the default icon on %s", async (path, key, label) => {
	mockCommunity();
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const card = JSON.parse(componentPayload(html)).component;
	expect(JSON.stringify(card)).toContain(inlineEmoji(key) + label);
});

it("shows the friends icon next to the count when the list is public", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, () =>
		Response.json({ friendslist: { friends: [] } }),
	);
	const html = await (await fetchWorker(preview + "friends/")).text();
	expectHeading(componentPayload(html), "Ven’s Friends", inlineEmoji("sky_friends") + "0 friends");
});

it("omits the subtitle when Steam withholds the friend count", async () => {
	mockCommunity();
	const html = await (await fetchWorker(preview + "friends/")).text();
	expectHeading(componentPayload(html), "Ven’s Friends");
});

it("keeps profile actions clean with duplicate slashes, a query and an anchor", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 });
	const html = await (
		await fetchWorker("https://example.com//id///Vendicated///?ref=foo#inventory")
	).text();
	const payload = componentPayload(html);
	expect(payload).toContain(OPEN + "id/Vendicated/games/");
	expect(payload).not.toMatch(/ref=foo|#inventory/);
});

it("handles a slash after a shared file ID without rewriting other query values", async () => {
	mockSteam(item);
	const html = await (
		await fetchWorker("https://example.com/sharedfiles//filedetails///?src=a//b&id=123/#comments")
	).text();
	expect(componentPayload(html)).toContain(OPEN + "sharedfiles/filedetails/?src=a//b&id=123");
});

it("keeps the file ID when a long tracking query would overflow the card", async () => {
	mockSteam(item);
	const query = "tracking=" + "x".repeat(3500);
	const html = await (await fetchWorker(ITEM_URL + "&" + query)).text();
	const payload = componentPayload(html);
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

it("uses Steam artwork for community tints and skips third-party images", async () => {
	const requests = mockCommunity();
	const game = await (await fetchWorker("https://example.com/app/730/")).text();
	expect(JSON.parse(componentPayload(game)).component.accent_color).toBe(0xff_70_75);
	expect(game).toContain('name="theme-color" content="#ff7075"');
	const group = await (await fetchWorker("https://example.com/groups/test/")).text();
	expect(JSON.parse(componentPayload(group)).component.accent_color).toBe(0x66_c0_f4);
	expect(requests.map((url) => url.href)).not.toContain("https://example.com/img.jpg");
});

it.each([
	["app/730/?tracking=1", "Counter-Strike 2", "A &amp; B"],
	[
		"app/730/reviews/",
		"Reviews for Counter-Strike 2",
		"Very Positive • 83% positive • 1,000 reviews",
	],
	["id/Vendicated/recommended/", "Ven’s Reviews", "Browse reviews on Steam"],
	["profiles/765/reviews/", "Ven’s Reviews", "Browse reviews on Steam"],
	["workshop/browse/?appid=730", "Workshop for Counter-Strike 2", "No public items found"],
	[
		"id/Vendicated/recommended/730/",
		"Ven’s review of Counter-Strike 2",
		"Read the review on Steam",
	],
	[
		"profiles/765/inventory/",
		"Ven’s Inventory",
		"Steam Community inventory is private or unavailable",
	],
	["app/730/discussions/0/42/", "Topic in A &amp; B", "by Ven\nFirst post"],
	["groups/test/discussions/0/42/", "Topic in A &amp; B", "by Ven\nFirst post"],
	["discussions/forum/0/42/", "Topic in Steam", "by Ven\nFirst post"],
	["groups/test/", "A &amp; B", "Public group • 1,234 members"],
	["groups/steamworks/announcements/detail/42", "Event", "Event details"],
	[
		"market/listings/730/AK-47%20%7C%20Redline%20%28Field-Tested%29",
		"AK-47 | Redline (Field-Tested)",
		"Counter-Strike 2 • Lowest $8.00 USD • Median $9.00 USD",
	],
	[
		"market/search?q=red%20hat&appid=730",
		"Community Market for Counter-Strike 2",
		"Search results for red hat\nSteam is rate limiting Market requests. Try again later.",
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
	"workshop/browse/?appid=730&browsefilter=mysubscriptions",
	"workshop/browse/?appid=730&section=private",
	"profiles/765/gamecards/730/?border=2",
	"profiles/765/badges/0/",
	"profiles/765/inventory/?appid=%2B730",
	"app/730/unknown",
	"covers/730,0.png",
	"game-icons/620/invalid.png",
	"/example.net/",
])("redirects %s without making a Steam request", async (path) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker("https://example.com/" + path);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe("https://steamcommunity.com/" + path);
	expect(fetch).not.toHaveBeenCalled();
});

const legacyImages = [
	["covers/730,620.png", "covers/730,620.png"],
	["game-icons/620.png", "game-icons/620.png"],
	["game-icons/620/25a5a16b2423bf7487ac5340b5b0948cef48c5f8.png", "game-icons/620.png"],
];
const imageCutoff = Date.parse("2027-01-09T21:30:00Z");

it.each(legacyImages)("redirects %s only until the legacy image cutoff", async (old, current) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	const url = `https://example.com/${old}?v=2&name=a%2Bb%20c`;
	vi.useFakeTimers({ toFake: ["Date"], now: imageCutoff - 1 });
	try {
		const redirect = await fetchWorker(url);
		expect(redirect.status).toBe(307);
		expect(redirect.headers.get("location")).toBe(
			`https://example.com/@/${current}?v=2&name=a%2Bb%20c`,
		);
		expect(redirect.headers.get("cache-control")).toBe("no-store");

		for (const now of [imageCutoff, imageCutoff + 86_400_000]) {
			vi.setSystemTime(now);
			const expired = await fetchWorker(url);
			expect(expired.status).toBe(410);
			expect(expired.headers.has("location")).toBe(false);
		}
		expect(fetch).not.toHaveBeenCalled();
	} finally {
		vi.useRealTimers();
	}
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

it.each(["/@", "/@/", "/@/unknown", "/@/app/730"])(
	"returns a local 404 for unsupported VX paths like %s",
	async (path) => {
		const fetch = vi.fn();
		vi.stubGlobal("fetch", fetch);
		const response = await fetchWorker("https://example.com" + path);
		expect(response.status).toBe(404);
		expect(response.headers.has("location")).toBe(false);
		expect(fetch).not.toHaveBeenCalled();
	},
);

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
		const activity = async () => componentPayload(await (await fetchWorker(page)).text());
		const row = JSON.parse(await activity()).component.components[2];
		expect(row.accessory.media.url).toBe(
			"https://example.com/@/covers/620,42,70,2,10,8,52,730,440.png",
		);
		expect(row.components[0].content).toContain("10 games");
		expect(row.components[0].content).toContain(
			"[Game 0](https://store.steampowered.com/app/620/) — 40m · 2h total",
		);
		expect(row.components[0].content).not.toContain("Game 3");
		ids.splice(0, 9);
		const single = JSON.parse(await activity()).component.components[2];
		expect(single.accessory.media.url).toBe("https://example.com/@/covers/999.png");
		expect(single.components[0].content).toContain("40m • 1 game");
	},
);

it.each(["", "0", "01", "2,2", "1,,2", "1,2,3,4,5,6,7,8,9,10", "4294967296", "nope"])(
	"rejects invalid cover IDs %s before fetching",
	async (ids) => {
		const fetch = vi.fn();
		vi.stubGlobal("fetch", fetch);
		expect((await fetchWorker("https://example.com/@/covers/" + ids + ".png")).status).toBe(400);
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
	const response = await fetchWorker("https://example.com/@/covers/33,22,44,55.png");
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
