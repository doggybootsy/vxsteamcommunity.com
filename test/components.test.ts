import { expect, it, vi } from "vite-plus/test";
import { OPEN, componentPayload, fetchWorker, mockCommunity, redPixel } from "./worker";

const path = "sharedfiles/filedetails/?id=3675139385";
const url = "https://example.com/" + path;
const primary =
	"https://images.steamusercontent.com/ugc/17104394808522913427/A82336C7FA30F7AA00DF5FD7A9E9C043A2EA4B30/";
const second = "https://images.steamusercontent.com/ugc/123/other/";
const resize = "?imw=256&imh=256&ima=fit&impolicy=Letterbox&imcolor=%23000000&letterbox=true";

function mockFile(fields: object, image = redPixel, store?: (request: Request) => Response) {
	const images: Array<string> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const target = new URL(request.url);
		if (target.pathname.endsWith("/GetDetails/v1/")) {
			const file = {
				result: 1,
				visibility: 0,
				creator: "765",
				title: "Under the stars",
				preview_url: primary,
				time_created: 1_700_000_000,
				...fields,
			};
			return Response.json({ response: { publishedfiledetails: [file] } });
		}
		if (target.pathname.endsWith("/GetPlayerSummaries/v2/")) {
			const player = {
				personaname: "Nova",
				profileurl: "https://steamcommunity.com/profiles/765/",
			};
			return Response.json({ response: { players: [{ steamid: "765", ...player }] } });
		}
		if (target.pathname === "/IStoreBrowseService/GetItems/v1/" && store) {
			return store(request);
		}
		images.push(request.url);
		return image();
	});
	return images;
}

type Component = {
	type: number;
	components?: Array<Component>;
	accessory?: Component;
};

function count(node: Component): number {
	const children = node.components?.reduce((sum, child) => sum + count(child), 0) ?? 0;
	return 1 + children + (node.accessory ? count(node.accessory) : 0);
}

it.each([3, 5])(
	"places the full image below the formatted description for file type %i",
	async (type) => {
		const images = mockFile({
			file_type: type,
			app_name: "Outer Wilds",
			file_description: "[b]Look up![/b]\n" + "sky ".repeat(100) + "stars",
			preview_url: primary + resize + "#small",
			previews: [{ url: second, preview_type: 0 }],
			favorited: 1,
			time_updated: 1_700_000_000,
		});
		const html = await (await fetchWorker(url)).text();
		const payload = componentPayload(html);
		const { components } = JSON.parse(payload).component;
		expect(images).toEqual([primary]);
		expect(components).toMatchObject([
			{ type: 10 },
			{ type: 10 },
			{ type: 14 },
			{ type: 10 },
			{ type: 12 },
			{ type: 14 },
			{ type: 10 },
			{ type: 1 },
		]);
		expect(components[0].content).toContain("## [Under the stars]");
		expect(components[0].content).toContain("by [Nova]");
		expect(components[0].content).toContain("for **Outer Wilds**");
		expect(components[1].content).toContain(type === 3 ? "Artwork" : "Screenshot");
		expect(components[3].content).toBe("**Look up!**\n" + "sky ".repeat(100) + "stars");
		expect(components[4]).toEqual({ type: 12, items: [{ media: { url: primary } }] });
		expect(components[6].content).toContain("Posted");
		expect(payload).not.toContain("accessory");
		expect(payload).toContain("1 favorite");
		expect(payload).not.toContain("1 favorites");
		expect(payload).toContain("Posted");
		expect(payload).not.toContain("Updated");
		expect(html).not.toContain("article:modified_time");
		expect(html).toContain(`property="og:image" content="${primary}"`);
		expect(html).toContain(`name="twitter:image" content="${primary}"`);
		expect(html).toContain('name="twitter:card" content="summary_large_image"');
		expect(html).not.toContain("imw=");
		expect(html).not.toContain("Letterbox");
		expect(html).not.toContain(second);
		expect(payload).toContain(OPEN + path);
	},
);

const icon = "1e6797161669dde07c9aabbd80f13a593da465b4";
const appid = 1_340_140;
const storeItem = { id: appid, success: 1, assets: { community_icon: icon } };

it.each([
	{ file_type: 3, consumer_appid: appid },
	{ file_type: 5, consumer_app_id: appid },
])(
	"uses the game's top-right icon and keeps the full image below the description (%#)",
	async (fields) => {
		const requests: Array<Request> = [];
		mockFile({ ...fields, file_description: "My artwork" }, redPixel, (request) => {
			requests.push(request);
			return Response.json({
				response: {
					store_items: [
						{ ...storeItem, id: 730, assets: { community_icon: "f".repeat(40) } },
						storeItem,
					],
				},
			});
		});
		const html = await (await fetchWorker(url)).text();
		expect(requests).toHaveLength(1);
		expect(requests[0].headers.has("x-webapi-key")).toBe(false);
		const target = new URL(requests[0].url);
		expect(target.hostname).toBe("api.steampowered.com");
		expect(JSON.parse(target.searchParams.get("input_json") ?? "")).toMatchObject({
			ids: [{ appid }],
			data_request: { include_assets: true },
		});
		const { components } = JSON.parse(componentPayload(html)).component;
		expect(components[0]).toMatchObject({
			type: 9,
			components: [
				{ type: 10, content: expect.stringContaining("## [Under the stars]") },
				{ type: 10 },
			],
			accessory: {
				type: 11,
				media: {
					url: `https://example.com/game-icons/${appid}/${icon}.png`,
				},
			},
		});
		expect(components[2].content).toBe("My artwork");
		expect(components[3]).toEqual({ type: 12, items: [{ media: { url: primary } }] });
		expect(html).toContain(`property="og:image" content="${primary}"`);
		expect(html).toContain(`name="twitter:image" content="${primary}"`);
	},
);

it.each([
	{ ...storeItem, id: 730 },
	{ ...storeItem, success: 2 },
	{ ...storeItem, assets: {} },
	{ ...storeItem, assets: { community_icon: "../" + "a".repeat(37) } },
	null,
])("keeps the main artwork when Steam cannot supply a valid game icon (%#)", async (entry) => {
	mockFile({ file_type: 3, consumer_appid: appid }, redPixel, () =>
		entry
			? Response.json({ response: { store_items: [entry] } })
			: new Response(null, { status: 429 }),
	);
	const payload = componentPayload(await (await fetchWorker(url)).text());
	expect(payload).not.toContain("accessory");
	expect(JSON.parse(payload).component.components[2]).toEqual({
		type: 12,
		items: [{ media: { url: primary } }],
	});
});

it("uses the first trusted image when artwork lacks a primary preview and tint sampling fails", async () => {
	const images = mockFile(
		{
			file_type: 3,
			preview_url: "",
			previews: [
				{ url: "https://example.com/tracker.jpg", preview_type: 0 },
				{ url: primary, preview_type: 1 },
				{ url: second, preview_type: 0 },
			],
		},
		() => new Response(null, { status: 429 }),
	);
	const html = await (await fetchWorker(url)).text();
	expect(images).toEqual([second]);
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[2]).toEqual({ type: 12, items: [{ media: { url: second } }] });
	expect(html).toContain(`property="og:image" content="${second}"`);
	expect(html).not.toContain("og:image:width");
	expect(html).not.toContain("tracker.jpg");
});

it("keeps the full artwork below the text when the payload requires a shorter description", async () => {
	mockFile({ file_type: 3, file_description: "界".repeat(1500) });
	const payload = componentPayload(await (await fetchWorker(url)).text());
	const { components } = JSON.parse(payload).component;
	expect(components[3].content).toMatch(/^界+…$/);
	expect(components[4]).toEqual({ type: 12, items: [{ media: { url: primary } }] });
	expect(payload).not.toContain("accessory");
});

// Three red pixels in a single row.
const wide = () =>
	new Response(
		Uint8Array.from(
			atob(
				"iVBORw0KGgoAAAANSUhEUgAAAAMAAAABCAIAAACUgoPjAAAADUlEQVR4nGP4z8AAQQAR+AL+4+XvtgAAAABJRU5ErkJggg==",
			),
			(c) => c.charCodeAt(0),
		),
		{ headers: { "Content-Type": "image/png" } },
	);

it("preserves the normal gallery and large Twitter card for wide mod previews", async () => {
	mockFile({ file_type: 0, previews: [{ url: second, preview_type: 0 }] }, wide);
	const html = await (await fetchWorker(url)).text();
	const payload = componentPayload(html);
	expect(JSON.parse(payload).component.components[0]).toMatchObject({
		type: 9,
		accessory: { type: 11, media: { url: primary } },
	});
	expect(payload).toContain(second + "?imw=1280&imh=720");
	expect(html).toContain('name="twitter:card" content="summary_large_image"');
	expect(html).toContain(`property="og:image" content="${primary}"`);
});

it("allows exactly 40 components including the container, thumbnail and all nested buttons", async () => {
	mockFile({ file_type: 9, file_description: Array(15).fill("x").join("[hr]") });
	const payload = componentPayload(await (await fetchWorker(url)).text());
	expect(count(JSON.parse(payload).component)).toBe(40);
});

it.each([15, 20, 80])(
	"retries with preserved paragraphs when %i rules or sections overflow the component budget",
	async (sections) => {
		const titles = Array.from({ length: sections }, (_, i) => "Line " + i);
		// The extra Changelog button on mods brings 15 sections to 41 components.
		mockFile({ file_type: 0, file_description: titles.join("[HR]") });
		const payload = componentPayload(await (await fetchWorker(url)).text());
		expect(count(JSON.parse(payload).component)).toBeLessThanOrEqual(40);
		expect(payload).toContain("Line 0");
		expect(payload).toContain(titles.at(-1));
		expect(payload).toContain("Changelog");
	},
);

it("counts UTF-8 bytes after script escaping and keeps usable description text", async () => {
	mockFile({ file_type: 9, file_description: "🌙界</script>".repeat(250) });
	const html = await (await fetchWorker(url)).text();
	const payload = componentPayload(html);
	expect(payload).toContain(String.raw`🌙界\u003c/script>`);
	expect(payload).not.toContain("</script>");
	expect(payload).not.toContain("�");
	expect(payload).toContain("…");
	expect(payload).toContain(OPEN + path);
});

it("retains the item ID while compacting a button that would exceed 512 characters", async () => {
	mockFile({ file_type: 3 });
	const html = await (await fetchWorker(url + "&tracking=" + "x".repeat(600))).text();
	const payload = componentPayload(html);
	expect(payload).toContain(OPEN + path);
	expect(payload).not.toContain("tracking");
});

it("drops media URLs above 2,048 characters while keeping the file preview", async () => {
	const oversized = primary + "a".repeat(2050);
	const requests = mockFile({
		file_type: 5,
		preview_url: oversized,
		file_description: "Keep this text",
	});
	const payload = componentPayload(await (await fetchWorker(url)).text());
	expect(requests).toHaveLength(0);
	expect(payload).toContain("Keep this text");
	expect(payload).not.toContain(oversized);
	expect(payload).toContain("Under the stars");
	expect(payload).toContain(OPEN + path);
});

it("preserves necessary long query values in a Markdown link instead of an invalid button", async () => {
	mockCommunity();
	const query = "market/search?q=" + "x".repeat(600);
	const payload = componentPayload(
		await (await fetchWorker("https://example.com/" + query)).text(),
	);
	expect(payload).toContain(`[Open in Steam](${OPEN}${query})`);
});

it("falls back to the original Open Graph image when no escaped component payload fits", async () => {
	mockFile({ file_type: 3, title: "Night sky <3", tags: [{ tag: "<".repeat(600) }] });
	const html = await (await fetchWorker(url)).text();
	expect(html).not.toContain("discord:component-embed");
	expect(html).toContain('property="og:title" content="Night sky &lt;');
	expect(html).toContain(`property="og:image" content="${primary}"`);
	expect(html).toContain('name="twitter:card" content="summary_large_image"');
	expect(html).toContain("https://steamcommunity.com/" + path);
});

const youtube = "Cfjy3D2Sd1k";
const poster = `https://img.youtube.com/vi/${youtube}/0.jpg`;
const watch = `https://www.youtube.com/watch?v=${youtube}`;
const videoUrl = "https://example.com/sharedfiles/filedetails/?id=2976991916";

it.each([
	{ file_type: 4, youtubevideoid: youtube, preview_url: "" },
	{ file_type: 14, preview_url: poster },
])(
	"shows a single Steam video card with a literal title separator and a YouTube button (%#)",
	async (fields) => {
		const title = "The Perfect Girl | Makise Kurisu - Steins;Gate [Edit/AMV]";
		const calls = mockFile({ ...fields, title, file_description: "Video description" });
		const html = await (await fetchWorker(videoUrl)).text();
		const payload = componentPayload(html);
		const { components } = JSON.parse(payload).component;
		expect(components[0].content).toContain(`## [${title}](`);
		expect(payload).toContain(watch);
		expect(payload).not.toMatch(/Share with video|share=discord|paired=1/);
		expect(payload).toContain("Video description");
		expect(payload).toContain(`https://i.ytimg.com/vi/${youtube}/hqdefault.jpg`);
		expect(html).not.toContain('property="og:video"');
		expect(calls).toEqual([]);
	},
);

it.each(["share=discord", "paired=1"])(
	"keeps the regular video preview for an old %s link",
	async (query) => {
		mockFile({ file_type: 4, preview_url: poster, file_description: "Video description" });
		const html = await (await fetchWorker(videoUrl + "&" + query)).text();
		expect(html).toContain('http-equiv="refresh"');
		expect(html).not.toContain("Copy both links");
		const payload = componentPayload(html);
		expect(payload).toContain("Video description");
		expect(payload).toContain(watch);
		expect(payload).not.toContain("Share with video");
	},
);

it.each([1, 2, 3])("redirects hidden videos (visibility %i)", async (visibility) => {
	mockFile({ file_type: 4, preview_url: poster, visibility });
	const response = await fetchWorker(videoUrl);
	expect(response.status).toBe(302);
	expect(await response.text()).not.toContain(youtube);
});

it.each([
	["mp4", "video/mp4"],
	["WEBM", "video/webm"],
	["mov", "video/quicktime"],
])("places a public %s file directly in the gallery", async (extension, mime) => {
	const file = "https://video.fastly.steamstatic.com/media/demo." + extension + "?a=1&b=2";
	const calls = mockFile({ file_type: 4, file_url: file });
	const html = await (await fetchWorker(videoUrl)).text();
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components).toContainEqual({ type: 12, items: [{ media: { url: file } }] });
	expect(html).toContain(`property="og:video:type" content="${mime}"`);
	expect(html).toContain(`property="og:video" content="${file.replace("&", "&amp;")}"`);
	expect(calls).toEqual([primary]);
});

it("doesn't turn arbitrary URLs, query parameters or invalid IDs into playable videos", async () => {
	const calls = mockFile({
		file_type: 4,
		youtubevideoid: "bad?abc/xyz",
		preview_url: "https://img.youtube.com.example.org/vi/" + youtube + "/0.jpg",
		file_url: "https://steamstatic.com.evil.test/tracker.mp4",
	});
	const html = await (await fetchWorker(videoUrl + "&youtube=" + youtube)).text();
	expect(componentPayload(html)).not.toMatch(/ytimg|Share with video|tracker.mp4/);
	expect(html).not.toContain('property="og:video"');
	expect(calls).toEqual([]);
});
