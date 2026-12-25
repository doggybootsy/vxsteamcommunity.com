import { expect, it, vi } from "vite-plus/test";
import { OPEN, componentPayload, delaySteam, fetchWorker, profile } from "./worker";

// Steam's signed-out profile has an aggregate count and class/asset pairs.
// The item title and type come from the public class hover, not the user.
const showcase = `
<script>g_rgProfileData = {"steamid":"765","url":"${profile}"}; const unused = 1;</script>
<div class="showcase_slot item_showcase_item" data-economy-item="classinfo/730/991/80">
	<a href="${profile}inventory/#730_2_123">
		<img class="item_image" src="https://community.fastly.steamstatic.com/economy/image/card-small/96fx96f">
	</a>
</div>
<a class="showcase_stat item_count_stat" href="${profile}inventory/">
	<div class="value">1,234</div>
	<div class="label">Items Owned</div>
</a>`;

const hover = `<script>BuildHover( 'item', {"appid":"730","classid":"991","instanceid":"80","name":"Light &amp; Rail","type":"Restricted Pistol","icon_url":"card-large"} );</script>`;

function mockInventory(
	status: number,
	profilePage = showcase,
	hoverPage = hover,
	data: object = {},
) {
	const requests: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		if (url.pathname === "/ISteamUser/ResolveVanityURL/v1/") {
			return Response.json({ response: { success: 1, steamid: "765" } });
		}
		if (url.pathname === "/ISteamUser/GetPlayerSummaries/v2/") {
			const player = { personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 };
			return Response.json({ response: { players: [{ steamid: "765", ...player }] } });
		}
		requests.push(url);
		expect(url.searchParams.has("key")).toBe(false);
		expect(request.headers.has("cookie")).toBe(false);
		if (url.pathname === "/api/appdetails") {
			return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
		}
		expect(url.origin).toBe("https://steamcommunity.com");
		if (url.pathname.startsWith("/inventory/765/")) {
			return Response.json(data, { status });
		}
		if (url.pathname === "/profiles/765/") {
			return new Response(profilePage);
		}
		if (url.pathname === "/economy/itemclasshover/730/991/80") {
			return new Response(hoverPage);
		}
		throw new Error("Unexpected inventory request");
	});
	return requests;
}

async function inventory(query = "") {
	const path = "id/Vendicated/inventory" + query;
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const payload = componentPayload(html);
	expect(payload).toContain(OPEN + path);
	return payload;
}

it("shows public profile items when Steam rate limits inventory requests", async () => {
	const requests = mockInventory(429);
	const payload = await inventory();
	expect(requests.map((url) => url.pathname + url.search)).toEqual([
		"/inventory/765/753/6?l=english&count=12",
		"/profiles/765/?l=english",
		"/economy/itemclasshover/730/991/80?content_only=1&l=english",
	]);
	expect(payload).toContain("1,234 items owned • Profile showcase");
	expect(payload).toContain(
		"[Light & Rail](https://steamcommunity.com/profiles/765/inventory/#730_2_123)",
	);
	expect(payload).toContain("Restricted Pistol");
	expect(payload).toContain("/economy/image/card-large/128fx128f");
	expect(payload).not.toContain("Steam Community items");
});

it("keeps the requested game and context without counting other inventories", async () => {
	mockInventory(503);
	const payload = await inventory("?appid=730");
	expect(payload).toContain("Counter-Strike 2 • Context 2 • Profile showcase");
	expect(payload).toContain("Light & Rail");
	expect(payload).not.toContain("1,234");
});

it.each(["?appid=753", "?appid=730&contextid=4"])(
	"omits unrelated showcase entries and counts for %s",
	async (query) => {
		const requests = mockInventory(429);
		const payload = await inventory(query);
		expect(payload).toContain("rate limited");
		expect(payload).not.toMatch(/Light & Rail|1,234|showcase/i);
		expect(requests.some((url) => url.pathname.includes("itemclasshover"))).toBe(false);
	},
);

it.each([401, 403, 404, 200])(
	"does not replace a denied inventory with a showcase (%i)",
	async (status) => {
		const requests = mockInventory(status, showcase, hover, {
			success: 0,
			total_inventory_count: 0,
		});
		const payload = await inventory();
		expect(requests).toHaveLength(1);
		expect(payload).toContain("Steam Community inventory is private or unavailable");
		expect(payload).not.toMatch(/0 Steam Community items|showcase/i);
	},
);

it("keeps a confirmed empty inventory instead of substituting featured items", async () => {
	const requests = mockInventory(200, showcase, hover, { success: 1, total_inventory_count: 0 });
	const payload = await inventory();
	expect(requests).toHaveLength(1);
	expect(payload).toContain("0 Steam Community items");
});

it("rejects unrelated profiles even if their showcase has matching item data", async () => {
	const requests = mockInventory(502, showcase.replace('"765"', '"999"'));
	const payload = await inventory();
	expect(requests).toHaveLength(2);
	expect(payload).toContain("temporarily unavailable");
	expect(payload).not.toMatch(/1,234|showcase|Light & Rail/i);
});

it("ignores another owner's inventory links and aggregate count", async () => {
	const unrelated = showcase.replaceAll(
		profile + "inventory/",
		"https://steamcommunity.com/id/other/inventory/",
	);
	const requests = mockInventory(429, unrelated);
	const payload = await inventory();
	expect(requests).toHaveLength(2);
	expect(payload).not.toMatch(/1,234|showcase|Light & Rail/i);
});

it("keeps third-party artwork out of a public showcase", async () => {
	mockInventory(503, showcase.replace("community.fastly.steamstatic.com", "example.org"), "");
	const payload = await inventory();
	expect(payload).toContain("Featured item");
	expect(payload).not.toMatch(/example\.org|card-small/);
});

it("keeps a public asset link and its artwork when hover metadata does not match", async () => {
	mockInventory(503, showcase, hover.replace('"991"', '"999"'));
	const payload = await inventory();
	expect(payload).toContain(
		"[Featured item](https://steamcommunity.com/profiles/765/inventory/#730_2_123)",
	);
	expect(payload).toContain("/economy/image/card-small/128fx128f");
	expect(payload).not.toMatch(/Light & Rail|card-large/);
});

it("keeps verified showcase rows if the optional item hover stalls", async () => {
	mockInventory(429);
	const respond = globalThis.fetch;
	const aborted = vi.fn();
	vi.stubGlobal("fetch", async (request: Request, init: RequestInit) => {
		if (request.url.includes("itemclasshover")) {
			init.signal?.addEventListener("abort", aborted);
			return new Promise<Response>(() => {});
		}
		return respond(request, init);
	});
	const payload = await inventory();
	expect(aborted).toHaveBeenCalledTimes(1);
	expect(payload).toContain("1,234 items owned • Profile showcase");
	expect(payload).toContain(
		"[Featured item](https://steamcommunity.com/profiles/765/inventory/#730_2_123)",
	);
	expect(payload).toContain("/economy/image/card-small/128fx128f");
});

it(
	"shares the remaining time across vanity, profile, inventory, showcase and hover",
	{ timeout: 10_000 },
	async () => {
		mockInventory(429);
		// Four responses leave less than the optional hover's own 800ms budget.
		const requests = delaySteam(1340);
		const payload = await inventory();
		expect(requests).toHaveLength(5);
		expect(requests.at(-1)?.aborted).toBe(true);
		expect(payload).toContain("1,234 items owned • Profile showcase");
		expect(payload).toContain("Featured item");
	},
);
