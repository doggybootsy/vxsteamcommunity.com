import { expect, it, vi } from "vite-plus/test";
import { componentPayload, fetchWorker, mockProfile, preview, profile, redPixel } from "./worker";

const page = "https://example.com/sharedfiles/filedetails/?id=128";
const cdn = "https://images.steamusercontent.com/ugc/123/";
const avatar = "https://avatars.steamstatic.com/cache-test.jpg";

async function readPage() {
	const response = await fetchWorker(page);
	expect(response.status).toBe(200);
	return response.text();
}

function pixel(policy = "public, max-age=1800") {
	const response = redPixel();
	response.headers.set("Cache-Control", policy);
	return response;
}

function mockFile(image: string, download: (attempt: number) => Response = () => pixel()) {
	const file = { result: 1, visibility: 0, title: "Night sky", creator: "765", preview_url: image };
	const images: Array<string> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const target = new URL(request.url);
		if (target.pathname.endsWith("/GetDetails/v1/")) {
			return Response.json({ response: { publishedfiledetails: [file] } });
		}
		if (target.pathname.endsWith("/GetPlayerSummaries/v2/")) {
			const player = { steamid: "765", personaname: "Nova", profileurl: profile };
			return Response.json({ response: { players: [player] } });
		}
		images.push(request.url);
		return download(images.length);
	});
	return { file, images };
}

it("reuses tint, MIME type and dimensions while still checking file visibility", async () => {
	const image = cdn + "metadata/";
	const { file, images } = mockFile(image);
	for (let i = 0; i < 2; i++) {
		const html = await readPage();
		expect(componentPayload(html)).toContain(image);
		expect(html).toContain('name="theme-color" content="#ff7075"');
		expect(html).toContain('property="og:image:type" content="image/png"');
		expect(html).toContain('property="og:image:width" content="1"');
		expect(html).toContain('property="og:image:height" content="1"');
	}
	expect(images).toEqual([image]);
	file.visibility = 1;
	expect((await fetchWorker(page + "&format=json")).status).toBe(404);
	expect(images).toEqual([image]);
});

it("reuses the same public image across cards and distinguishes exact CDN URLs", async () => {
	const calls = mockProfile(
		{ personaname: "Nova", profileurl: profile, communityvisibilitystate: 3, avatarfull: avatar },
		(url) => (url.href === avatar ? pixel() : new Response(null, { status: 403 })),
	);
	await (await fetchWorker(preview)).text();
	expect(calls.map((url) => url.href)).toContain(avatar);

	const { file, images } = mockFile(avatar);
	expect(await readPage()).toContain('name="theme-color" content="#ff7075"');
	expect(images).toEqual([]);
	file.preview_url = avatar.replace("cache-test", "CACHE-TEST");
	await readPage();
	expect(images).toEqual([file.preview_url]);
});

it("retries failed decodes and keeps the original Open Graph URL", async () => {
	const image = cdn + "retry/";
	const broken = new Response("invalid", {
		headers: { "Content-Type": "image/png", "Cache-Control": "public, max-age=900" },
	});
	const { images } = mockFile(image, (attempt) => (attempt === 1 ? broken : pixel()));
	const first = await readPage();
	expect(first).toContain(`property="og:image" content="${image}"`);
	expect(first).not.toContain("og:image:width");
	expect(await readPage()).toContain('name="theme-color" content="#ff7075"');
	await readPage();
	expect(images).toEqual([image, image]);
});

it.each([
	["private/", "private, max-age=600"],
	["disabled/", "public, max-age=600, no-store"],
	["stale/", "public, max-age=0"],
	["signed/?signature=abc", "public, max-age=600"],
])("skips the local cache for %s", async (path, policy) => {
	const image = cdn + path;
	const { images } = mockFile(image, () => pixel(policy));
	await readPage();
	await readPage();
	expect(images).toEqual([image, image]);
});

it.each([
	["fresh/", 3600, 0, 300],
	["aged/", 120, 115, 5],
] as const)(
	"expires %s at the earlier of the CDN lifetime and five minutes",
	async (path, ttl, age, remaining) => {
		const image = cdn + path;
		const { images } = mockFile(image, () => {
			const response = pixel(`public, max-age=${ttl}`);
			response.headers.set("Age", String(age));
			return response;
		});
		const start = Date.now();
		vi.useFakeTimers({ toFake: ["Date"], now: start });
		try {
			await readPage();
			vi.setSystemTime(start + remaining * 1000 - 1);
			await readPage();
			expect(images).toEqual([image]);
			vi.setSystemTime(start + remaining * 1000);
			await readPage();
			expect(images).toEqual([image, image]);
		} finally {
			vi.useRealTimers();
		}
	},
);

it("reports image cache hits only to the local preview without changing the payload", async () => {
	mockFile(cdn + "diagnostics/");
	const local = page.replace("https://example.com", "http://localhost:5173") + "&format=json";
	const first = await fetchWorker(local);
	expect(JSON.parse(first.headers.get("x-vx-preview")!)).toMatchObject({
		image: "miss",
		compact: false,
		partial: false,
		omittedBlocks: 0,
		omittedImages: 0,
	});
	const hit = await fetchWorker(local);
	expect(JSON.parse(hit.headers.get("x-vx-preview")!).image).toBe("hit");
	expect(await hit.text()).toBe(await first.text());
	const hosted = await fetchWorker(page + "&format=json");
	expect(hosted.headers.has("x-vx-preview")).toBe(false);
});
