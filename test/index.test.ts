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

	return exports.default.fetch(url);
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
