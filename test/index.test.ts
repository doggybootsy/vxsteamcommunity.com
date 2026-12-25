import { env, exports } from "cloudflare:workers";
import { afterEach, beforeEach, expect, it, vi } from "vite-plus/test";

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
	expect(await response.text()).toContain("<title>vxsteamcommunity.com</title>");
});

it("renders a link preview page for workshop items", async () => {
	mockSteam(item);

	const response = await fetchWorker(ITEM_URL);
	const html = await response.text();

	expect(response.status).toBe(200);
	expect(response.headers.get("content-type")).toBe("text/html; charset=utf-8");
	expect(html).toContain('<meta property="og:title" content="Cool &lt;Mod&gt;">');
	expect(html).toContain('<meta name="twitter:data2" content="1,234,567">');
	expect(html).toContain(`<meta property="og:url" content="${ITEM_URL}">`);

	const payload =
		/<script id="discord:component-embed" type="application\/json">(.*?)<\/script>/.exec(html);
	expect(JSON.parse(payload?.[1] ?? "")).toMatchObject({ component: { type: 17 } });
	expect(payload?.[1]).toContain(String.raw`**bold** \u003c/script>`);
});

it("responds with a 404 when Steam doesn't have the item", async () => {
	mockSteam({ result: 9 });

	const response = await fetchWorker(ITEM_URL);
	expect(response.status).toBe(404);
});

const profile = "https://steamcommunity.com/id/Vendicated/";
const preview = "https://example.com/id/Vendicated/";

function mockProfile(player: object | null): void {
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		expect(url.searchParams.get("key")).toBe("test-key");
		if (url.pathname === "/ISteamUser/ResolveVanityURL/v1/") {
			expect(url.searchParams.get("vanityurl")).toBe("Vendicated");
			return Response.json({ response: player ? { success: 1, steamid: "765" } : { success: 42 } });
		}
		expect(url.pathname).toBe("/ISteamUser/GetPlayerSummaries/v2/");
		expect(url.searchParams.get("steamids")).toBe("765");
		return Response.json({ response: { players: [player] } });
	});
}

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
	expect(header.components[0].content).toBe(
		`## [Ven & Co](${profile})\nPlaying **Portal 2**\n-# Member since <t:1700000000:D>`,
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

it("supports the Workshop alias and displays shared screenshots without subscriber counts", async () => {
	mockSteam({ ...item, title: "", file_type: 5, views: 1234 });
	const html = await (await fetchWorker("https://example.com/workshop/filedetails/?id=123")).text();
	expect(html).toContain(
		'content="0; url=https://steamcommunity.com/workshop/filedetails/?id=123"',
	);
	expect(html).toContain('<meta property="og:title" content="Screenshot">');
	expect(html).toContain('<meta name="twitter:data2" content="1,234">');
	expect(html).not.toContain("subscribers");
	expect(html).not.toContain("Changelog");
});

const groupResponse = `<?xml version="1.0"?><memberList>
	<groupID64>103582791432902485</groupID64>
	<groupDetails><groupName><![CDATA[A & B]]></groupName>
	<headline>Public group</headline><memberCount>1234</memberCount>
	<avatarFull>https://example.com/img.jpg</avatarFull></groupDetails>
</memberList>`;

function mockCommunity() {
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
			case "https://store.steampowered.com/api/appdetails":
				expect(params.get("appids")).toBe("730");
				return Response.json({
					730: {
						success: true,
						data: {
							name: "Counter-Strike 2",
							short_description: "A & B",
							header_image: "https://example.com/img.jpg",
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
					response: { players: [{ personaname: "Ven", profileurl: profile }] },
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
	["app/730/?tracking=1", "Counter-Strike 2", "A &amp; B"],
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
	const components = JSON.parse(payload?.[1] ?? "").component.components;
	expect(components).toContainEqual(
		expect.objectContaining({ components: [expect.objectContaining({ url: destination })] }),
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
