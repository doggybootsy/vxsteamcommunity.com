import { beforeEach, expect, it, vi } from "vite-plus/test";
import { componentPayload, fetchWorker, redPixel } from "./worker";

const id = "Cfjy3D2Sd1k";
const maxres = `https://i.ytimg.com/vi/${id}/maxresdefault.jpg`;
const poster = `https://i.ytimg.com/vi/${id}/hqdefault.jpg`;
const base = "https://example.com/@/youtube-cover/";
const url = `${base}${id}/66c0f4.jpg`;
const cacheKey = url + "?v=8-50";

// A solid gray 160×90 JPEG, generated with cjpeg -optimize.
const gray = Uint8Array.from(
	atob(
		"/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIs" +
			"IxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCABaAKABAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAA" +
			"AAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" +
			"AAAAAAAAAAAAAAAAAAAAAAAA/9k=",
	),
	(c) => c.charCodeAt(0),
);

// The same JPEG at YouTube's placeholder size of 120×90. Each removed
// column of eight pixels saves three bytes in this solid gray fixture.
const placeholder = gray.slice(0, -15);
placeholder[97] = 120;
placeholder.set(gray.slice(-2), placeholder.length - 2);

beforeEach(async () => {
	await caches.default.delete(cacheKey);
});

function mockVideo(video: string) {
	const images: Array<string> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		expect(request.url).not.toMatch(/ytbg|tint=/);
		const { pathname } = new URL(request.url);
		if (pathname === "/IPublishedFileService/GetDetails/v1/") {
			const file = {
				result: 1,
				visibility: 0,
				creator: "765",
				file_type: 4,
				youtubevideoid: video,
			};
			return Response.json({ response: { publishedfiledetails: [file] } });
		}
		if (pathname === "/ISteamUser/GetPlayerSummaries/v2/") {
			const player = {
				steamid: "765",
				personaname: "Nova",
				profileurl: "https://steamcommunity.com/profiles/765/",
			};
			return Response.json({ response: { players: [player] } });
		}
		images.push(request.url);
		return new Response(gray, { headers: { "Content-Type": "image/jpeg" } });
	});
	return images;
}

it("samples the original poster once and shares its tint and rendered cover across Steam cards", async () => {
	const video = "Gray_Clip-1";
	const source = `https://i.ytimg.com/vi/${video}/maxresdefault.jpg`;
	const cover = `${base}${video}/8591a4.jpg?v=8-50`;
	const images = mockVideo(video);

	async function checkCard(file: number) {
		const page = await fetchWorker(`https://example.com/sharedfiles/filedetails/?id=${file}`);
		const { component } = JSON.parse(componentPayload(await page.text()));
		expect(component.accent_color).toBe(0x85_91_a4);
		expect(component.components).toContainEqual({ type: 12, items: [{ media: { url: cover } }] });
	}

	await checkCard(101);
	expect(images).toEqual([source]);
	const image = await fetchWorker(cover);
	expect(image.status).toBe(200);
	expect(image.headers.get("content-type")).toBe("image/jpeg");
	expect(new Uint8Array(await image.arrayBuffer())).not.toEqual(gray);
	expect(images).toEqual([source]);
	await checkCard(102);
	expect(images).toEqual([source]);

	// A separately requested logo color must never replace the sampled tint.
	expect((await fetchWorker(`${base}${video}/ff7075.jpg`)).status).toBe(200);
	const count = images.length;
	await checkCard(103);
	expect(images).toHaveLength(count);
});

it("ignores retired color settings on cards and direct covers", async () => {
	const images = mockVideo(id);
	const origin = "https://tunnel.doggybootsy.com";
	const path = "/sharedfiles/filedetails/?id=104&tag=a%20b&tag=c%2Fd";
	const options = "&tint=violet&ytbg=55";
	const media = `${origin}/@/youtube-cover/${id}/8591a4.jpg?v=8-50`;
	const html = await (await fetchWorker(origin + path + options)).text();
	expect(html).toBe(await (await fetchWorker(origin + path)).text());
	const payload = componentPayload(html);
	expect(JSON.parse(payload).component.accent_color).toBe(0x85_91_a4);
	expect(payload).toContain("i_slate_video:");
	expect(payload).toContain(media);
	expect(html).toContain('name="theme-color" content="#8591a4"');
	expect(html).toContain(`property="og:image" content="${media}"`);
	expect(html).toContain(`"url":"${origin}/open${path}"`);
	expect(html).toContain(
		`content="0; url=https://steamcommunity.com${path.replaceAll("&", "&amp;")}"`,
	);

	const cover = await fetchWorker(media);
	const legacy = await fetchWorker(media + options);
	expect(legacy.headers.get("content-type")).toBe("image/jpeg");
	expect(await legacy.arrayBuffer()).toEqual(await cover.arrayBuffer());
	expect(images).toEqual([maxres]);
});

it.each([200, 404, 410, "placeholder"])(
	"prefers maxresdefault and retries hqdefault only when missing (%s)",
	async (status) => {
		const fetch = vi.fn(async (request: Request) => {
			if (request.url === maxres && typeof status === "number" && status !== 200) {
				return new Response(null, { status });
			}
			const bytes = request.url === maxres && status === "placeholder" ? placeholder : gray;
			return new Response(bytes, { headers: { "Content-Type": "image/jpeg" } });
		});
		vi.stubGlobal("fetch", fetch);
		const response = await fetchWorker(url + "?source=chat");
		const requests = fetch.mock.calls.map(([request]) => request);
		expect(requests.map((request) => request.url)).toEqual(
			status === 200 ? [maxres] : [maxres, poster],
		);
		for (const request of requests) {
			expect(request.headers.has("cookie")).toBe(false);
			expect(request.headers.has("x-webapi-key")).toBe(false);
		}
		expect(response.status).toBe(200);
		expect(response.headers.get("content-type")).toBe("image/jpeg");
		expect(response.headers.get("cache-control")).toContain("max-age=3600");
		const jpeg = new Uint8Array(await response.arrayBuffer());
		expect(jpeg.slice(0, 3)).toEqual(Uint8Array.of(255, 216, 255));
		expect(jpeg).not.toEqual(gray);
	},
);

it("shares a cached cover across query strings but keeps different tints separate", async () => {
	const other = `${base}${id}/ff7075.jpg`;
	await caches.default.delete(other + "?v=8-50");
	await caches.default.put(
		cacheKey,
		new Response(gray, { headers: { "Cache-Control": "public, max-age=3600" } }),
	);
	const fetch = vi.fn(async () => new Response(null, { status: 503 }));
	vi.stubGlobal("fetch", fetch);
	for (const request of [url, cacheKey, url + "?source=elsewhere"]) {
		const hit = await fetchWorker(request);
		expect(new Uint8Array(await hit.arrayBuffer())).toEqual(gray);
	}
	expect(fetch).not.toHaveBeenCalled();
	expect((await fetchWorker(other)).status).toBe(302);
	expect(fetch).toHaveBeenCalledTimes(1);
});

it.each([
	() => new Response(null, { status: 429 }),
	() => new Response("broken"),
	redPixel,
	() => new Response(gray, { headers: { "content-length": "1048577" } }),
	() => new Response(null, { status: 302, headers: { location: "https://example.org/redirect" } }),
])("falls back to the clean YouTube poster on upstream failure (%#)", async (get) => {
	const fetch = vi.fn(async (_request: Request) => get());
	vi.stubGlobal("fetch", fetch);
	const response = await fetchWorker(url + "?source=chat");
	expect(fetch).toHaveBeenCalledTimes(1);
	expect(fetch.mock.calls[0][0].url).toBe(maxres);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(poster);
});

it.each([
	"short/66c0f4.jpg",
	`${id}x/66c0f4.jpg`,
	"abcdefghij!/66c0f4.jpg",
	`${id}/66C0F4.jpg`,
	`${id}/123456.jpg`,
	`${id}/66c0f4.png`,
	`${id}/extra/66c0f4.jpg`,
])("rejects malformed IDs, paths and unsupported tints before fetching (%#)", async (path) => {
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	expect((await fetchWorker(base + path)).status).toBe(400);
	expect(fetch).not.toHaveBeenCalled();
});
