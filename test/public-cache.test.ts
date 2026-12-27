import { expect, it, vi } from "vite-plus/test";
import { componentPayload, fetchWorker, mockCommunity, mockProfile, profile } from "./worker";

const hub = "https://cache.example.com/app/730/";

it.each(["app/730/", "app/730/reviews/", "achievements/730/"])(
	"reuses complete public HTML on the same origin and path for %s",
	async (path) => {
		const calls = mockCommunity({ achievements: [{ localized_name: "First steps" }] });
		const url = "https://cache.example.com/" + path;
		const first = await fetchWorker(url);
		expect(first.headers.get("x-vx-cache")).toBe("miss");
		const html = await first.text();
		const count = calls.length;
		const cached = await caches.default.match(url + "?vx-page=1");
		expect(cached?.headers.get("cache-control")).toContain("max-age=60");
		const hit = await fetchWorker(url);
		expect(hit.headers.get("x-vx-cache")).toBe("hit");
		expect(hit.headers.get("cache-control")).toBe("no-store");
		expect(await hit.text()).toBe(html);
		expect(calls).toHaveLength(count);

		const other = await fetchWorker("https://other.example.com/" + path);
		expect(other.headers.get("x-vx-cache")).toBe("miss");
		expect(await other.text()).toContain("https://other.example.com/open/");
		expect(calls.length).toBeGreaterThan(count);
	},
);

it("bypasses the public cache for JSON, tracking queries and non-GET requests", async () => {
	const calls = mockCommunity();
	const html = await (await fetchWorker(hub)).text();
	const count = calls.length;
	const json = await fetchWorker(hub + "?format=json");
	expect(json.headers.has("x-vx-cache")).toBe(false);
	expect(await json.text()).toBe(componentPayload(html));
	const tracked = await fetchWorker(hub + "?tag=x%20y");
	expect(tracked.headers.has("x-vx-cache")).toBe(false);
	expect(await tracked.text()).toContain("?tag=x%20y");
	const post = await fetchWorker(hub, { method: "POST" });
	expect(post.headers.has("x-vx-cache")).toBe(false);
	expect(calls.length).toBeGreaterThan(count);
});

it("does not cache missing or incomplete previews during a Steam outage", async () => {
	vi.stubGlobal("fetch", async () => new Response(null, { status: 503 }));
	expect((await fetchWorker(hub)).status).toBe(302);
	mockCommunity({ storeStatus: 429 });
	const partial = await fetchWorker(hub);
	expect(partial.headers.has("x-vx-cache")).toBe(false);
	expect(await partial.text()).toContain("App 730");
	mockCommunity();
	const complete = await fetchWorker(hub);
	expect(complete.headers.get("x-vx-cache")).toBe("miss");
	expect(await complete.text()).toContain("Counter-Strike 2");
});

it("rechecks profile visibility on repeated requests", async () => {
	const page = "https://cache.example.com/profiles/765/";
	mockProfile({ personaname: "Sam", profileurl: profile, communityvisibilitystate: 3 });
	const first = await fetchWorker(page);
	expect(first.headers.has("x-vx-cache")).toBe(false);
	expect(await first.text()).not.toContain("Private profile");
	const calls = mockProfile({
		personaname: "Sam",
		profileurl: profile,
		communityvisibilitystate: 1,
	});
	expect(await (await fetchWorker(page)).text()).toContain("Private profile");
	expect(calls).toHaveLength(1);
});
