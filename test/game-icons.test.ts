import { beforeEach, expect, it, vi } from "vite-plus/test";
import { fetchWorker } from "./worker";

const origin = "https://example.com/@/game-icons/";
const id = "1340140";
const community = "1e6797161669dde07c9aabbd80f13a593da465b4";
const client = "0ae8fac9ecbfc6e735384728de7a563ad5256b3e";
const cdn = "https://shared.fastly.steamstatic.com/community_assets/images/apps/" + id + "/";
const url = origin + id + ".png";
const store = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
const storeItem = { id: Number(id), success: 1, assets: { community_icon: community } };
const meta = "https://api.steamcmd.net/v1/info/" + id;
const ico = cdn + client + ".ico";

beforeEach(async () => {
	await caches.default.delete(url);
});

function metadata(icon = community, clienticon = client) {
	return Response.json({
		status: "success",
		data: { [id]: { appid: id, common: { icon, clienticon } } },
	});
}

function catalog() {
	return Response.json({
		response: {
			store_items: [
				{ ...storeItem, id: 730, assets: { community_icon: "f".repeat(40) } },
				storeItem,
			],
		},
	});
}

function mockIcon({
	getCatalog = catalog,
	getMetadata = metadata,
	getIcon = () => new Response(bitmap(32)),
} = {}) {
	const calls: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		calls.push(request);
		if (request.url.startsWith(store + "?")) {
			return getCatalog();
		}
		if (request.url === meta) {
			return getMetadata();
		}
		if (request.url === ico) {
			return getIcon();
		}
		throw new Error("Unexpected icon request");
	});
	return calls;
}

// A single RGBA bitmap in an ICO. Only the center pixel is opaque.
function bitmap(side: number, alpha = 255) {
	const maskRow = Math.ceil(side / 32) * 4;
	const frameSize = 40 + side * side * 4 + maskRow * side;
	const bytes = new Uint8Array(22 + frameSize);
	const view = new DataView(bytes.buffer);
	bytes.set([0, 0, 1, 0, 1, 0, side, side, 0, 0, 1, 0, 32, 0]);
	view.setUint32(14, frameSize, true);
	view.setUint32(18, 22, true);
	view.setUint32(22, 40, true);
	view.setUint32(26, side, true);
	view.setUint32(30, side * 2, true);
	view.setUint16(34, 1, true);
	view.setUint16(36, 32, true);
	const center = side / 2;
	bytes[62 + (center * side + center) * 4 + 3] = alpha;
	return bytes;
}

it.each([16, 32, 64])(
	"serves a %ipx Steam client icon as a native-size PNG without forwarding credentials or query data",
	async (side) => {
		const calls = mockIcon({ getIcon: () => new Response(bitmap(side)) });
		const response = await fetchWorker(url + "?source=chat");
		const urls = calls.map((request) => request.url);
		expect(urls).toHaveLength(3);
		expect(urls).toContain(meta);
		expect(urls.at(-1)).toBe(ico);
		const target = new URL(urls.find((href) => href.startsWith(store)) ?? "");
		expect([...target.searchParams.keys()]).toEqual(["input_json"]);
		expect(JSON.parse(target.searchParams.get("input_json") ?? "")).toMatchObject({
			ids: [{ appid: Number(id) }],
			data_request: { include_assets: true },
		});
		for (const request of calls) {
			expect(request.headers.has("cookie")).toBe(false);
			expect(request.headers.has("x-webapi-key")).toBe(false);
			expect(request.url).not.toMatch(/test-key|source=chat/);
		}
		expect(response.status).toBe(200);
		expect(response.headers.get("content-type")).toBe("image/png");
		expect(response.headers.get("cache-control")).toContain("max-age=86400");
		const png = new Uint8Array(await response.arrayBuffer());
		expect(png.slice(0, 8)).toEqual(Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10));
		expect(png.slice(16, 26)).toEqual(Uint8Array.of(0, 0, 0, side, 0, 0, 0, side, 8, 6));
	},
);

it("uses a smaller frame in the same file when the 256px ICO entry cannot be decoded", async () => {
	// CS2 has unsupported PNG entries alongside a usable 128px bitmap.
	const small = bitmap(128);
	const bytes = new Uint8Array(small.length + 16 + 8);
	const view = new DataView(bytes.buffer);
	bytes.set(small.subarray(0, 22));
	bytes[4] = 2;
	bytes[6] = bytes[7] = 0; // ICO encodes 256 as zero.
	view.setUint32(14, 8, true);
	view.setUint32(18, 38, true);
	bytes.set(small.subarray(6, 22), 22);
	view.setUint32(34, 46, true);
	bytes.set([137, 80, 78, 71, 13, 10, 26, 10], 38); // truncated PNG
	bytes.set(small.subarray(22), 46);

	const calls = mockIcon({ getIcon: () => new Response(bytes) });
	const response = await fetchWorker(url);
	expect(calls).toHaveLength(3);
	expect(response.status).toBe(200);
	expect(response.headers.get("content-type")).toBe("image/png");
	const png = new DataView(await response.arrayBuffer());
	expect([png.getUint32(16), png.getUint32(20)]).toEqual([128, 128]);
});

it("starts both metadata requests before either one finishes", async () => {
	const started = new Set<string>();
	const both = Promise.withResolvers<void>();
	vi.stubGlobal("fetch", async (request: Request) => {
		if (request.url === ico) {
			return new Response(bitmap(32));
		}
		started.add(new URL(request.url).hostname);
		if (started.size === 2) {
			both.resolve();
		}
		await both.promise;
		return request.url === meta ? metadata() : catalog();
	});
	expect((await fetchWorker(url)).status).toBe(200);
});

it("serves the cached icon across query strings without any upstream requests", async () => {
	const bytes = Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10);
	const response = new Response(bytes, {
		headers: { "Cache-Control": "public, max-age=86400", "Content-Type": "image/png" },
	});
	await caches.default.put(url, response);
	const calls = mockIcon();
	const hit = await fetchWorker(url + "?source=elsewhere");
	expect(new Uint8Array(await hit.arrayBuffer())).toEqual(bytes);
	expect(calls).toHaveLength(0);
});

it.each([
	{ ...storeItem, id: 730 },
	{ ...storeItem, success: 2 },
	{ ...storeItem, assets: {} },
	{ ...storeItem, assets: { community_icon: "../" + "a".repeat(37) } },
])("rejects missing or unverified Store icons before fetching artwork (%#)", async (item) => {
	const calls = mockIcon({
		getCatalog: () => Response.json({ response: { store_items: [item] } }),
	});
	const response = await fetchWorker(url);
	expect(response.status).toBe(404);
	expect(response.headers.has("location")).toBe(false);
	expect(calls.every(({ url }) => url.startsWith(store + "?") || url === meta)).toBe(true);
});

it("distinguishes a failed Store request from a missing icon", async () => {
	mockIcon({ getCatalog: () => new Response(null, { status: 429 }) });
	const response = await fetchWorker(url);
	expect(response.status).toBe(502);
	expect(response.headers.has("location")).toBe(false);
});

it("cancels a pending mirror lookup when Steam has no icon", async () => {
	const started = Promise.withResolvers<void>();
	let cancelled = false;
	vi.stubGlobal("fetch", async (request: Request, init: RequestInit) => {
		if (request.url === meta) {
			started.resolve();
			return new Promise<Response>((_, reject) => {
				init.signal?.addEventListener("abort", () => {
					cancelled = true;
					reject(new Error("Cancelled"));
				});
			});
		}
		await started.promise;
		return Response.json({ response: { store_items: [] } });
	});
	expect((await fetchWorker(url)).status).toBe(404);
	expect(cancelled).toBe(true);
});

it.each([
	() => metadata("f".repeat(40)),
	() => metadata(community, "https://example.org/icon"),
	() => new Response(null, { status: 429 }),
	() =>
		Response.json({
			status: "success",
			data: { 730: { common: { icon: community, clienticon: client } } },
		}),
	() => new Response(null, { headers: { "content-length": "600000" } }),
])("falls back to the original JPEG on unavailable or mismatched metadata (%#)", async (get) => {
	const calls = mockIcon({ getMetadata: get });
	const response = await fetchWorker(url);
	expect(calls).toHaveLength(2);
	expect(calls.map((request) => request.url)).toContain(meta);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(cdn + community + ".jpg");
});

it.each([
	() => new Response("broken"),
	() => new Response(bitmap(32, 0)),
	() => new Response(null, { headers: { "content-length": "1048577" } }),
	() => new Response(null, { status: 302, headers: { location: "https://example.org/redirect" } }),
])("rejects invalid, oversized and off-CDN icons (%#)", async (get) => {
	const calls = mockIcon({ getIcon: get });
	const response = await fetchWorker(url);
	expect(calls).toHaveLength(3);
	expect(calls.at(-1)?.url).toBe(ico);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(cdn + community + ".jpg");
});

it.each(["", "0", "0001", "4294967296", "-1", "1%2Fx", "1/xyz", id + "/" + community])(
	"rejects invalid icon paths (%#)",
	async (path) => {
		const fetch = vi.fn();
		vi.stubGlobal("fetch", fetch);
		expect((await fetchWorker(origin + path + ".png")).status).toBe(400);
		expect(fetch).not.toHaveBeenCalled();
	},
);
