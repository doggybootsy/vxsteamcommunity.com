import { expect, it, vi } from "vite-plus/test";
import {
	OPEN,
	fetchWorker,
	componentPayload,
	expectHeading,
	mockCommunity,
	profile,
	redPixel,
} from "./worker";

function mockInventory(inventory: object) {
	const requests: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		if (url.hostname === "api.steampowered.com") {
			const player = {
				steamid: "765",
				personaname: "Ven",
				profileurl: profile,
				communityvisibilitystate: 3,
			};
			return Response.json({ response: { players: [player] } });
		}
		if (url.hostname === "store.steampowered.com") {
			return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
		}
		requests.push(request);
		return Response.json(inventory);
	});
	return requests;
}

it("links distinct public Community items by asset, class and instance", async () => {
	const asset = { appid: 753, contextid: "6", assetid: "42", classid: "11", instanceid: "0" };
	const card = { appid: 753, classid: "11", instanceid: "0", name: "A &amp; B", type: "Card" };
	const requests = mockInventory({
		success: 1,
		total_inventory_count: 1300,
		assets: [
			{ ...asset, assetid: "41", contextid: "1" },
			asset,
			{ ...asset, assetid: "43" },
			{ ...asset, assetid: "44", instanceid: "2" },
		],
		descriptions: [
			{ ...card, name: "Other", instanceid: "2", icon_url: "https://example.com/tracker" },
			{ ...card, icon_url: "icon-_123" },
			{ ...card, classid: "12", name: "Unowned item" },
		],
	});
	const html = await (await fetchWorker("https://example.com/profiles/765/inventory/")).text();
	expect(requests).toHaveLength(1);
	expect(requests[0].url).toBe("https://steamcommunity.com/inventory/765/753/6?l=english&count=12");
	expect(requests[0].headers.has("cookie")).toBe(false);
	const payload = componentPayload(html);
	expectHeading(payload, "Ven’s Inventory", "1,300 Steam Community items");
	const { components } = JSON.parse(payload).component;
	expect(components[2].accessory.media.url).toBe(
		"https://community.fastly.steamstatic.com/economy/image/icon-_123/128fx128f",
	);
	expect(components[2].components[0].content).toContain(
		"[A & B](https://steamcommunity.com/profiles/765/inventory/#753_6_42)",
	);
	expect(components[4].content).toContain(
		"[Other](https://steamcommunity.com/profiles/765/inventory/#753_6_44)",
	);
	expect(payload).not.toMatch(/Unowned item|tracker|#753_6_4[13]/);
	expect(payload).toContain(OPEN + "profiles/765/inventory/");
});

it("uses the Market name and large icon for incomplete inventory descriptions", async () => {
	const asset = { appid: 753, classid: "11", instanceid: "0" };
	mockInventory({
		success: 1,
		total_inventory_count: 1,
		assets: [{ ...asset, contextid: "6", assetid: "42" }],
		descriptions: [
			{
				...asset,
				name: null,
				market_name: "Card &amp; Frame",
				type: null,
				icon_url: null,
				icon_url_large: "card-large",
			},
		],
	});
	const html = await (await fetchWorker("https://example.com/profiles/765/inventory/")).text();
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[2].accessory.media.url).toBe(
		"https://community.fastly.steamstatic.com/economy/image/card-large/128fx128f",
	);
	expect(components[2].components[0].content).toContain(
		"[Card & Frame](https://steamcommunity.com/profiles/765/inventory/#753_6_42)",
	);
});

it.each([0, 1])(
	"only reports zero Community items for a successful response (%i)",
	async (success) => {
		mockInventory({ success, total_inventory_count: 0 });
		const html = await (await fetchWorker("https://example.com/profiles/765/inventory/")).text();
		expect(componentPayload(html).includes("0 Steam Community items")).toBe(success === 1);
	},
);

it("skips inventory lookup when the profile is private", async () => {
	const requests = mockCommunity({ visibility: 1 });
	const html = await (await fetchWorker("https://example.com/id/Vendicated/inventory/")).text();
	expect(componentPayload(html)).toContain("Private profile");
	expect(requests.some((url) => url.pathname.startsWith("/inventory/"))).toBe(false);
});

it.each([
	["appid=730", 730, "2"],
	["appid=570", 570, "2"],
	["appid=440", 440, "2"],
	["appid=252490", 252_490, "2"],
	["appid=123&contextid=9", 123, "9"],
])("scopes public inventory previews and links to %s", async (query, appid, contextid) => {
	const asset = { appid, contextid, assetid: "21", classid: "1", instanceid: "0" };
	const description = { appid, classid: "1", instanceid: "0", name: "Sword" };
	const requests = mockInventory({
		success: 1,
		total_inventory_count: 1,
		assets: [{ ...asset, contextid: "6", assetid: "17" }, asset],
		descriptions: [{ ...description, appid: 753, name: "Wrong app" }, description],
	});
	const path = "profiles/765/inventory/?" + query;
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const inventory = requests.find((req) => req.url.includes("/inventory/"));
	expect(inventory?.url).toBe(
		`https://steamcommunity.com/inventory/765/${appid}/${contextid}?l=english&count=12`,
	);
	const payload = componentPayload(html);
	const game = appid === 730 ? "Counter-Strike 2" : `App ${appid}`;
	expect(payload).toContain(`${game} • Context ${contextid} • 1 item`);
	expect(payload).toContain(
		`[Sword](https://steamcommunity.com/profiles/765/inventory/#${appid}_${contextid}_21)`,
	);
	expect(payload).not.toMatch(/Steam Community items|Wrong app|_17/);
	expect(payload).toContain(OPEN + path);
});

it.each(["appid=123", "appid=0", "appid=730&contextid=0", "appid=bad"])(
	"redirects unsupported inventory filters without a lookup for %s",
	async (query) => {
		const fetch = vi.fn();
		vi.stubGlobal("fetch", fetch);
		const path = "profiles/765/inventory/?" + query;
		const response = await fetchWorker("https://example.com/" + path);
		expect(response.status).toBe(302);
		expect(response.headers.get("location")).toBe("https://steamcommunity.com/" + path);
		expect(fetch).not.toHaveBeenCalled();
	},
);

function mockListing(description: object, prices: object) {
	const requests: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		requests.push(request);
		switch (url.pathname) {
			case "/api/appdetails":
				return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
			case "/market/actions":
				return Response.json({ data: description });
			case "/market/priceoverview/":
				return Response.json(prices);
			default:
				return redPixel();
		}
	});
	return requests;
}

it("fetches exact Market metadata, USD prices and daily volume independently", async () => {
	const hash = "AK-47 | A & B (Field-Tested)";
	const requests = mockListing(
		{
			appid: 730,
			market_hash_name: hash,
			market_name: "AK-47 | A &amp; B (Field-Tested)",
			type: "Rifle",
			icon_url: "rifle123",
			tags: [{ category: "Rarity", localized_tag_name: "Classified" }],
		},
		{ success: true, lowest_price: "$3.00", median_price: "$5.00", volume: "1,200" },
	);
	const path = "market/listings/730/" + encodeURIComponent(hash);
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const action = requests.find((req) => req.url.includes("/market/actions"));
	const params = new URL(action?.url ?? "").searchParams;
	expect(params.get("q")).toBe("QueryDescription");
	expect(JSON.parse(params.get("qp") ?? "")).toEqual([730, hash, null]);
	expect(action?.headers.get("x-valve-request-type")).toBe("queryAction");
	expect(requests.every((r) => !r.url.includes("test-key") && !r.headers.has("cookie"))).toBe(true);
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[0].accessory.media.url).toBe(
		"https://community.fastly.steamstatic.com/economy/image/rifle123/128fx128f",
	);
	expect(components[0].components[0].content).toContain("Rifle • Classified");
	expect(components[2].content).toContain(
		"Lowest $3.00 USD • Median $5.00 USD • 1,200 sold in 24h",
	);
});

it("shows a Market group with a missing group name, large artwork and numeric volume", async () => {
	mockListing(
		{
			appid: 730,
			market_bucket_group_id: "G123",
			market_bucket_group_name: null,
			market_name: "Red &amp; Blue",
			icon_url: "small",
			icon_url_large: "large",
			tags: null,
		},
		{ success: true, volume: 1234, lowest_price: "$2.00" },
	);
	const html = await (await fetchWorker("https://example.com/market/listings/730/G123")).text();
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[0].components[0].content).toContain("Red & Blue");
	expect(components[0].accessory.media.url).toBe(
		"https://community.fastly.steamstatic.com/economy/image/large/512fx512f",
	);
	expect(components[2].content).toContain("Lowest $2.00 USD • 1,234 sold in 24h");
});

it("uses Market group metadata when price history is unavailable", async () => {
	mockListing(
		{ appid: 730, market_bucket_group_id: "G123", market_bucket_group_name: "All Hats" },
		{ success: false },
	);
	const html = await (await fetchWorker("https://example.com/market/listings/730/G123")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("All Hats");
	expect(payload).not.toMatch(/Lowest|Median|sold in 24h/);
});

it.each([
	[440, "Item"],
	[730, "Other"],
])("discards unrelated Market metadata from app %i for %s", async (appid, hash) => {
	mockListing(
		{ appid, market_hash_name: hash, market_name: "Wrong item", icon_url: "wrong123" },
		{ success: true, lowest_price: "$2.00" },
	);
	const html = await (await fetchWorker("https://example.com/market/listings/730/Item")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Lowest $2.00 USD");
	expect(payload).not.toMatch(/Wrong item|wrong123/);
});

function mockMarket(results: Array<object>, total = results.length) {
	const requests: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		if (url.origin + url.pathname === "https://store.steampowered.com/api/appdetails") {
			return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
		}
		requests.push(request);
		return Response.json({ data: { total_count: total, results } });
	});
	return requests;
}

const marketItem = {
	strHash: "Hat #1 / (Blue)",
	cSellOrders: 1800,
	strMinSellSubtotal: "$0.25",
	asset_description: { appid: 730, market_name: "Blue Hat", icon_url: "abcd-_123" },
};

it.each([
	["market/app/730", 730, undefined],
	["market/search?q=blue%26red", undefined, "blue&red"],
	["market/search?q=blue+hat&appid=730", 730, "blue hat"],
])("shows public Market listings on %s", async (path, appid, query) => {
	const requests = mockMarket([marketItem], 1200);
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	expect(requests).toHaveLength(1);
	const request = requests[0];
	const url = new URL(request.url);
	expect(url.origin + url.pathname).toBe("https://steamcommunity.com/market/actions");
	expect(url.searchParams.get("q")).toBe("Search");
	expect(request.headers.get("x-valve-request-type")).toBe("queryAction");
	expect(request.headers.has("cookie")).toBe(false);
	expect(request.url).not.toContain("test-key");
	const [input] = JSON.parse(url.searchParams.get("qp") ?? "");
	expect(input).toMatchObject({ count: 3, start: 0 });
	expect(input.appid).toBe(appid);
	expect(input.strQuery).toBe(query);
	const payload = componentPayload(html);
	const { components } = JSON.parse(payload).component;
	expect(components[0].content).toContain(appid ? "Counter-Strike 2" : "Steam Community Market");
	expect(components[0].content).toContain("1,200 items" + (query ? ` for “${query}”` : ""));
	expect(components[2].accessory.media.url).toBe(
		"https://community.fastly.steamstatic.com/economy/image/abcd-_123/128fx128f",
	);
	const text = components[2].components[0].content;
	expect(text).toContain(
		"[Blue Hat](https://steamcommunity.com/market/listings/730/Hat%20%231%20%2F%20%28Blue%29)",
	);
	expect(text).toContain("From $0.25 • 1,800 listings");
	expect(payload).toContain(OPEN + path);
});

it("skips unrelated listings and uses group names and IDs for grouped Market items", async () => {
	mockMarket([
		{ ...marketItem, asset_description: { appid: 440, market_name: "Other game" } },
		{ ...marketItem, strHash: ".." },
		{
			...marketItem,
			strHash: "G123",
			cSellOrders: 0,
			asset_description: {
				...marketItem.asset_description,
				market_bucket_group_name: "All Hats",
				icon_url: "https://example.com/tracker.png",
			},
		},
	]);
	const html = await (await fetchWorker("https://example.com/market/app/730")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("[All Hats](https://steamcommunity.com/market/listings/730/G123)");
	expect(payload).toContain("0 listings");
	expect(payload).not.toMatch(/Other game|Blue Hat|tracker|\$0\.25/);
});

it("uses matching game and asset metadata when the Store and Market names are missing", async () => {
	mockMarket([
		{
			strHash: "G123",
			app: { appid: 440, strName: "Team Fortress 2" },
			asset_description: {
				appid: 440,
				market_bucket_group_name: null,
				market_name: null,
				name: "Blue Hat",
				icon_url: "https://example.com/tracker",
				icon_url_large: "hat_large",
			},
		},
	]);
	const html = await (await fetchWorker("https://example.com/market/app/440")).text();
	const { components } = JSON.parse(componentPayload(html)).component;
	expectHeading(componentPayload(html), "Community Market", "Team Fortress 2");
	expect(components[2].components[0].content).toContain(
		"[Blue Hat](https://steamcommunity.com/market/listings/440/G123)",
	);
	expect(components[2].accessory.media.url).toBe(
		"https://community.fastly.steamstatic.com/economy/image/hat_large/128fx128f",
	);
});

it("retains a complete listing link when encoded Market names exceed Discord's budget", async () => {
	const hashes = ["青", "赤", "緑"].map((color) => color.repeat(100));
	mockMarket(hashes.map((strHash) => ({ ...marketItem, strHash })));
	const html = await (await fetchWorker("https://example.com/market/app/730")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("3 items");
	expect(payload).toContain(
		`[Blue Hat](https://steamcommunity.com/market/listings/730/${encodeURIComponent(hashes[0])})`,
	);
	expect(payload).toContain(OPEN + "market/app/730");
});

it("distinguishes an empty Market search from an unavailable search", async () => {
	mockMarket([]);
	const html = await (await fetchWorker("https://example.com/market/search?q=missing")).text();
	expect(componentPayload(html)).toContain("No items found for “missing”");
});

it("opens the selected inventory in Steam and the browser", async () => {
	const path = "profiles/765/inventory/?appid=730";
	const destination = "https://steamcommunity.com/" + path + "#730_2";
	const open = await (await fetchWorker(OPEN + path)).text();
	expect(open).toContain(`href="steam://openurl/${destination}"`);
	mockInventory({ success: 1, total_inventory_count: 0 });
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	expect(html).toContain(`content="0; url=${destination}"`);
});

it("drops oversized listing artwork before the listing title, price or launch URL", async () => {
	const hash = "剣".repeat(185);
	mockListing(
		{
			appid: 730,
			market_hash_name: hash,
			market_name: "Ancient sword",
			icon_url_large: "a".repeat(1024),
		},
		{ success: true, lowest_price: "$10.00" },
	);
	const path = "market/listings/730/" + encodeURIComponent(hash);
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Ancient sword");
	expect(payload).toContain("Lowest $10.00 USD");
	expect(payload).toContain(OPEN + path);
	expect(payload).not.toContain("/economy/image/");
	expect(html).toContain('property="og:image"');
});

it("keeps available pricing when item descriptions are rate-limited", async () => {
	vi.stubGlobal("fetch", async (request: Request) =>
		request.url.includes("/priceoverview/")
			? Response.json({ success: true, median_price: "$1.25" })
			: new Response(null, { status: 429 }),
	);
	const html = await (
		await fetchWorker("https://example.com/market/listings/730/Blue%20Hat")
	).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Blue Hat");
	expect(payload).toContain("Median $1.25 USD");
	expect(payload).not.toMatch(/Lowest|sold in 24h/);
});

it.each([
	[{ success: true }, true],
	[{ success: true, lowest_price: " ", median_price: null, volume: "unknown" }, true],
	[{ success: true, volume: 0 }, false],
] as const)(
	"distinguishes empty price data from zero sales during a rate limit (%#)",
	async (prices, empty) => {
		vi.stubGlobal("fetch", async (request: Request) =>
			request.url.includes("/priceoverview/")
				? Response.json(prices)
				: new Response(null, { status: 429 }),
		);
		const html = await (await fetchWorker("https://example.com/market/listings/730/Hat")).text();
		const payload = componentPayload(html);
		expect(payload.includes("rate limiting")).toBe(empty);
		expect(payload.includes("0 sold in 24h")).toBe(!empty);
		expect(payload).not.toMatch(/Lowest|Median/);
	},
);

it("keeps a Market search destination without claiming an empty result on HTTP 429", async () => {
	vi.stubGlobal("fetch", async () => new Response(null, { status: 429 }));
	const html = await (await fetchWorker("https://example.com/market/search?q=blue+hat")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Search results for blue hat");
	expect(payload).toContain("Steam is rate limiting Market requests. Try again later.");
	expect(payload).not.toContain("No items found");
	expect(payload).toContain(OPEN + "market/search?q=blue+hat");
});

it("uses recent sales on Market home, with actual sale prices and distinct variants", async () => {
	const sale = {
		appid: 730,
		strSoldPrice: "$3.00",
		description: { ...marketItem.asset_description, market_hash_name: "Blue Hat" },
	};
	const requests: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		requests.push(new URL(request.url));
		return Response.json({ data: { eResult: 1, rgSales: [sale, sale] } });
	});
	const payload = componentPayload(await (await fetchWorker("https://example.com/market/")).text());
	expect(requests).toHaveLength(1);
	expect(requests[0].searchParams.get("q")).toBe("QueryRecentSales");
	expect(requests[0].searchParams.get("qp")).toBe("[]");
	expect(payload).toContain("Recent sales");
	expect(payload).toContain("Sold for $3.00");
	expect(payload.match(/market\/listings\/730\/Blue%20Hat/g)).toHaveLength(1);
	expect(payload).not.toContain("From $3.00");
	expect(payload).toContain(OPEN + "market/");
});

it("links grouped search results to the group and skips a malformed neighbor", async () => {
	mockMarket([
		{ cSellOrders: { invalid: true } },
		{
			...marketItem,
			strHash: "AK-47 | Redline (Field-Tested)",
			asset_description: {
				appid: 730,
				market_bucket_group_name: "AK-47 | Redline",
				market_bucket_group_id: "G1807209A023004",
			},
		},
	]);
	const path = "market/search?q=Redline&appid=730";
	const payload = componentPayload(await (await fetchWorker("https://example.com/" + path)).text());
	expect(payload).toContain("https://steamcommunity.com/market/listings/730/G1807209A023004");
	expect(payload).not.toContain("Field-Tested");
	expect(payload).toContain(OPEN + path);
});

it.each([
	[{ data: null }, "Steam returned no Market data."],
	[{ data: { eResult: 84, total_count: 0, results: [] } }, "rate limiting"],
	[{ data: { eResult: 2, total_count: 0, results: [] } }, "temporarily unavailable"],
	[{ data: { total_count: 0 } }, "unexpected Market response"],
	[{ data: { total_count: 1, results: [{}] } }, "unexpected Market response"],
])("does not claim a failed Market search is empty (%#)", async (body, message) => {
	vi.stubGlobal("fetch", async () => Response.json(body));
	const html = await (await fetchWorker("https://example.com/market/search?q=red")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Search results for red");
	expect(payload).toContain(message);
	expect(payload).not.toContain("No items found");
});

const group = "G18FD0320B8043003";
const order = "8564351696217783986";
const groupPath = "market/listings/730/" + group;
const detailPath = groupPath + "?appid=730&detail=" + order;
const knife = {
	appid: 730,
	market_bucket_group_id: group,
	market_bucket_group_name: "★ Huntsman Knife | Gamma Doppler",
	market_name: "★ Huntsman Knife | Gamma Doppler (Factory New)",
	type: "★ Covert Knife",
	icon_url: "knife",
};
const selected = {
	listingid: order,
	description: knife,
	strSubtotal: "$235.46",
	eCurrency: 1,
	asset: {
		appid: 730,
		asset_properties: [
			{ propertyid: 1, int_value: "733" },
			{ propertyid: 2, float_value: 0.024990035220980644 },
		],
	},
};
const other = {
	...selected,
	listingid: "8564351696217783987",
	strSubtotal: "$999.99",
	description: { ...knife, market_name: "Other variant" },
};

function mockOrders(listings: Array<object>, loader?: object) {
	const requests: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		requests.push(url);
		switch (url.pathname) {
			case "/market/actions":
				return Response.json({ data: { eResult: 1, total_count: 263, listings } });
			case "/market/priceoverview/":
				return Response.json({ success: true, median_price: "$215.01", volume: "12" });
			case "/api/appdetails":
				return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
			case "/" + groupPath: {
				const data = JSON.stringify({ loaderData: [null, JSON.stringify(loader)] });
				return new Response(`<script type="application/json" id="valve-ssr-data">${data}</script>`);
			}
			default:
				return redPixel();
		}
	});
	return requests;
}

it("previews a real Market group without claiming the first seller's price or wear", async () => {
	const requests = mockOrders([other, selected]);
	const html = await (await fetchWorker("https://example.com/" + groupPath)).text();
	const action = requests.find((r) => r.pathname === "/market/actions");
	expect(action?.searchParams.get("q")).toBe("QueryListingsForItem");
	expect(JSON.parse(action?.searchParams.get("qp") ?? "")[0]).toMatchObject({
		appid: 730,
		strItemName: group,
	});
	const payload = componentPayload(html);
	expect(html).toContain(`property="og:title" content="${knife.market_bucket_group_name}"`);
	expect(payload).toContain("263 listings");
	expect(payload).toContain("Median $215.01 USD • 12 sold in 24h");
	expect(payload).not.toMatch(/Wear|Pattern|Factory New|Other variant|999\.99|235\.46/);
	expect(payload).toContain(OPEN + groupPath);
});

it.each([groupPath, detailPath])(
	"keeps only group data when a seller has no group name (%#)",
	async (path) => {
		const sample = {
			...other,
			description: {
				...other.description,
				market_bucket_group_name: null,
				name: "Seller item",
				type: "Seller type",
				tags: [{ category: "Quality", localized_tag_name: "Seller quality" }],
			},
		};
		mockOrders([sample]);
		const html = await (await fetchWorker("https://example.com/" + path)).text();
		const payload = componentPayload(html);
		expect(html).toContain('property="og:title" content="Community Market"');
		expect(payload).toContain("Counter-Strike 2");
		expect(payload).toContain("263 listings");
		expect(payload).toContain("Median $215.01 USD");
		expect(payload).toContain("/economy/image/knife/");
		expect(payload.includes("Selected listing unavailable")).toBe(path === detailPath);
		expect(html).not.toMatch(/Other variant|Seller (?:item|type|quality)|999\.99/);
	},
);

it("reports each failed lookup once with its own operation and reason", async () => {
	const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
	try {
		mockOrders([{ invalid: "sensitive" }], {
			appid: 730,
			success: true,
			initialSelectedListing: other,
		});
		const html = await (await fetchWorker("https://example.com/" + detailPath)).text();
		expect(componentPayload(html)).toContain("Selected listing unavailable");
		const messages = warn.mock.calls
			.flat()
			.filter((line) => String(line).startsWith("Steam Market "));
		expect(messages).toEqual([
			"Steam Market QueryListingsForItem: Malformed",
			"Steam Market SelectedListing: Mismatch",
		]);
	} finally {
		warn.mockRestore();
	}
});

it("selects the exact 64-bit listing and preserves its query in every destination", async () => {
	const requests = mockOrders([other, selected]);
	const html = await (await fetchWorker("https://example.com/" + detailPath)).text();
	const payload = componentPayload(html);
	const { components } = JSON.parse(payload).component;
	expect(components).toMatchObject([{ type: 9 }, { type: 14 }, { type: 10 }, { type: 1 }]);
	const heading: string = components[0].components[0].content;
	expectHeading(payload, "★ Huntsman Knife | Gamma Doppler", "Counter-Strike 2");
	expect(heading.split("\n")[2]).toContain("Factory New • Covert Knife");
	expect(payload).toContain("Wear 0.024990 • Pattern 733");
	expect(payload).not.toContain("Market overview");
	expect(html).toContain(`property="og:title" content="${knife.market_name}"`);
	expect(components[2].content).toContain("**Asking $235.46 USD**");
	expect(payload).not.toMatch(/999\.99|Other variant/);
	expect(payload).toContain(OPEN + detailPath);
	expect(html).toContain("https://steamcommunity.com/" + detailPath.replace("&", "&amp;"));
	expect(requests.some((r) => r.pathname === "/" + groupPath)).toBe(false);
});

it("uses verified Steam order metadata when the selected listing moved off the first page", async () => {
	mockOrders([other], { appid: 730, success: true, initialSelectedListing: selected });
	const html = await (await fetchWorker("https://example.com/" + detailPath)).text();
	expect(componentPayload(html)).toContain("Asking $235.46 USD");
});

it.each(["€0.00", "0,00€"])(
	"keeps the selected item without a placeholder price of %s",
	async (price) => {
		mockOrders([other], {
			appid: 730,
			success: true,
			initialSelectedListing: { ...selected, strSubtotal: price, eCurrency: 3 },
		});
		const payload = componentPayload(
			await (await fetchWorker("https://example.com/" + detailPath)).text(),
		);
		expect(payload).toContain("Wear 0.024990 • Pattern 733");
		expect(payload).toContain("Price unavailable for this listing");
		expect(payload).toContain("Median $215.01 USD");
		expect(payload).not.toContain("Asking");
		expect(payload).not.toContain(price);
	},
);

it.each([
	other,
	{ ...selected, description: { ...knife, appid: 440 } },
	{ ...selected, description: { ...knife, market_bucket_group_id: "G111" } },
])("never substitutes another listing for a missing Market detail (%#)", async (invalid) => {
	mockOrders([invalid, other], { appid: 730, success: true, initialSelectedListing: invalid });
	const html = await (await fetchWorker("https://example.com/" + detailPath)).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Selected listing unavailable");
	expect(payload).toContain("Median $215.01 USD");
	expect(payload).not.toMatch(/Wear|Pattern|Asking|235\.46|999\.99|Other variant/);
	expect(payload).toContain(OPEN + detailPath);
});

it("checks the public page once without retrying a throttled action or inventing offers", async () => {
	const requests: Array<string> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		requests.push(new URL(request.url).pathname);
		return new Response(null, { status: 429 });
	});
	const html = await (await fetchWorker("https://example.com/" + detailPath)).text();
	const payload = componentPayload(html);
	expect(requests).toHaveLength(4);
	expect(requests.filter((r) => r === "/market/actions")).toHaveLength(1);
	expect(requests).toContain("/" + groupPath);
	expect(payload).toContain("Selected listing unavailable");
	expect(payload).toContain("Steam is rate limiting Market requests.");
	expect(payload).not.toMatch(/Median|Lowest|Asking/);
	expect(payload).toContain(OPEN + detailPath);
});

it.each([
	["/market/", "recentsales", "success", 1, true],
	["/market/", "recentsales", "success", 84, false],
	["/market/", "recentsales", "error", 1, false],
	["/market/", "recommendations", "success", 1, false],
	["/market/search", "recentsales", "success", 1, false],
] as const)(
	"checks the public Market snapshot before showing it during a rate limit (%#)",
	async (route, key, status, eResult, valid) => {
		const sale = {
			appid: 730,
			description: { appid: 730, market_hash_name: "Blue Hat", market_name: "Blue Hat" },
			strSoldPrice: "$3.00",
		};
		const queryData = JSON.stringify({
			queries: [
				{
					queryKey: ["unrelated"],
					state: { status: "success", data: { eResult: 1, rgSales: [] } },
				},
				{ queryKey: ["market", key], state: { status, data: { eResult, rgSales: [sale] } } },
			],
		});
		const data = JSON.stringify({ route, renderContext: { queryData } });
		const calls: Array<string> = [];
		vi.stubGlobal("fetch", async (request: Request) => {
			const target = new URL(request.url);
			calls.push(target.pathname);
			if (target.pathname === "/market/actions") {
				return new Response(null, { status: 429 });
			}
			return new Response(
				`<title>Unverified</title><script type="application/json" id="valve-ssr-data" nonce="test">${data}</script>`,
			);
		});
		const payload = componentPayload(
			await (await fetchWorker("https://example.com/market/")).text(),
		);
		expect(calls).toEqual(["/market/actions", "/market/"]);
		expect(payload.includes("Sold for $3.00")).toBe(valid);
		expect(payload.includes("Blue Hat")).toBe(valid);
		expect(payload.includes("rate limiting")).toBe(!valid);
		expect(payload).not.toContain("Unverified");
	},
);

// Public Valve SSR data has nested JSON strings for both the loader and the
// query cache. Never use another search's count, seller or item as the group.
function fallbackPage(query: object, status = "success", eResult = 1, offers = [selected]) {
	const queries = [
		{
			queryKey: ["market_item_search", query],
			state: {
				status,
				data: {
					pageParams: [0],
					pages: [{ eResult, start: 0, total_count: 263, listings: offers }],
				},
			},
		},
	];
	const data = JSON.stringify({
		route: "/market/listings/:appid/:name/:bucket?",
		loaderData: [
			"{}",
			"true",
			JSON.stringify({ success: true, appid: 730, initialSelectedListing: null }),
		],
		renderContext: { queryData: JSON.stringify({ queries }) },
	});
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		switch (url.pathname) {
			case "/market/actions":
				return new Response(null, { status: 429 });
			case "/market/priceoverview/":
				return Response.json({ success: true, median_price: "$215.01", volume: "12" });
			case "/api/appdetails":
				return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
			case "/" + groupPath:
				return new Response(
					`<title>Unverified</title><script type="application/json" id="valve-ssr-data" nonce="test">${data}</script>`,
				);
			default:
				return redPixel();
		}
	});
}

const query = {
	appid: 730,
	strItemName: group,
	filters: {},
	accessoryFilters: {},
	propertyFilters: {},
};

it.each([groupPath, detailPath])(
	"recovers the knife from Steam’s page when the listing action fails (%#)",
	async (path) => {
		fallbackPage(query);
		const html = await (await fetchWorker("https://example.com/" + path)).text();
		const payload = componentPayload(html);
		const { components } = JSON.parse(payload).component;
		const text: string = components[0].components[0].content;
		expect(text).toContain("Huntsman Knife");
		expect(text).toContain("263 listings");
		expect(components[2].content).toContain("Median $215.01 USD • 12 sold in 24h");
		expect(components[0].accessory.media.url).toContain("/economy/image/knife/");
		expect(text.includes("Pattern 733")).toBe(path === detailPath);
		const prices: string = components[2].content;
		expect(prices.includes("Asking $235.46 USD")).toBe(path === detailPath);
		expect(text.includes("Factory New")).toBe(path === detailPath);
		expect(text).not.toContain(group);
		expect(payload).toContain(OPEN + path);
	},
);

it.each([
	[{ ...query, appid: 440 }, "success", 1],
	[{ ...query, strItemName: "G123" }, "success", 1],
	[{ ...query, filters: { quality: 1 } }, "success", 1],
	[query, "error", 1],
	[query, "success", 84],
] as const)(
	"rejects an unrelated, filtered or unsuccessful Market snapshot (%#)",
	async (input, status, code) => {
		fallbackPage(input, status, code);
		const html = await (await fetchWorker("https://example.com/" + groupPath)).text();
		const payload = componentPayload(html);
		expect(html).toContain('property="og:title" content="Community Market"');
		expect(payload).toContain("Median $215.01 USD");
		expect(payload).not.toMatch(/Huntsman|Unverified|263 listings|Pattern|Asking/);
		expect(payload).toContain(OPEN + groupPath);
	},
);
