import { env } from "cloudflare:workers";
import { expect, it, vi } from "vite-plus/test";
import {
	componentPayload,
	delaySteam,
	fetchWorker,
	mockCommunity,
	mockProfile,
	profile,
	redPixel,
} from "./worker";

const origin = "https://example.com";
const steam = "https://steamcommunity.com";
const file = "/sharedfiles/filedetails/?id=123&ref=chat";
const player = "/profiles/765?ref=chat";
const cdn = "https://images.steamusercontent.com/ugc/123/preview/";

async function redirected(path: string, destination = path) {
	const response = await fetchWorker(origin + path);
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(steam + destination);
	expect(await response.text()).toBe("");
}

it.each([429, 500, 503, 403, 404])(
	"sends visitors to Steam on HTTP %i without exposing upstream details",
	async (status) => {
		const requests: Array<Request> = [];
		vi.stubGlobal("fetch", async (request: Request) => {
			requests.push(request);
			return new Response("sensitive upstream diagnostic", { status });
		});

		await redirected(file);
		await redirected(player);
		await redirected("/id/Someone/?ref=chat");
		expect(requests).toHaveLength(3);
		for (const request of requests) {
			expect(request.redirect).toBe("manual");
			expect(request.headers.get("x-webapi-key")).toBe("test-key");
			expect(new URL(request.url).hostname).toBe("api.steampowered.com");
			expect(request.url).not.toMatch(/test-key|key=|ref=chat/);
		}
	},
);

it("does not disclose a missing secret or make requests with an empty key", async () => {
	Object.assign(env, { STEAM_API_KEY: "" });
	const fetch = vi.fn();
	vi.stubGlobal("fetch", fetch);
	await redirected(file);
	await redirected(player);
	await redirected("/id/Someone/");
	expect(fetch).not.toHaveBeenCalled();
});

it("keeps the normalized Steam destination on a network error or unreadable response", async () => {
	const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
	try {
		vi.stubGlobal("fetch", async () => {
			throw new Error("sensitive test-key upstream diagnostic");
		});
		await redirected(
			"//workshop//filedetails/?id=123///&via=https://example.org/a//b#hidden",
			"/workshop/filedetails/?id=123&via=https://example.org/a//b",
		);
		vi.stubGlobal("fetch", async () => new Response("<html>sensitive response from Steam</html>"));
		await redirected(player);
		expect(JSON.stringify(warn.mock.calls)).not.toMatch(/sensitive|test-key|example.org|765|123/);
	} finally {
		warn.mockRestore();
	}
});

it("does not forward the Web API key across redirects", async () => {
	const calls: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		calls.push(request);
		return Response.redirect("https://example.org/next");
	});
	await redirected(file);
	expect(calls).toHaveLength(1);
	expect(calls[0]?.headers.get("x-webapi-key")).toBe("test-key");
});

it.each([1, 2, 0, undefined])(
	"requires explicit public visibility before using profile details (%s)",
	async (visibility) => {
		const calls = mockProfile({
			personaname: "Ven",
			profileurl: profile,
			communityvisibilitystate: visibility,
			gameextrainfo: "Undisclosed game",
			timecreated: 1_700_000_000,
			loccountrycode: "NZ",
			avatarfull: "https://avatars.steamstatic.com/test.png",
		});
		const html = await (await fetchWorker(origin + player)).text();
		expect(calls).toHaveLength(1);
		expect(componentPayload(html)).toContain(
			visibility === 1 || visibility === 2 ? "Private profile" : "Profile details unavailable",
		);
		expect(html).not.toMatch(
			/Undisclosed|1700000000|🇳🇿|Member since|Recent Activity|myworkshopfiles/,
		);
	},
);

it.each([
	{ publishedfiledetails: [] },
	{ publishedfiledetails: [{ result: 15, visibility: 0, title: "Unavailable" }] },
	{ publishedfiledetails: [{ result: 84, visibility: 0, title: "Unavailable" }] },
	{ publishedfiledetails: [{ result: 1, visibility: 3, title: "Unavailable" }] },
])(
	"never requests secondary data for a file without a confirmed public result",
	async (response) => {
		const fetch = vi.fn(async () => Response.json({ response }));
		vi.stubGlobal("fetch", fetch);
		await redirected(file);
		expect(fetch).toHaveBeenCalledTimes(1);
	},
);

it("aborts a stalled request and a stalled response stream", async () => {
	const signals: Array<AbortSignal> = [];
	const cancel = vi.fn();
	vi.stubGlobal("fetch", async (request: Request, init: RequestInit) => {
		if (init.signal) {
			signals.push(init.signal);
		}
		if (request.url.includes("GetDetails")) {
			return new Promise<Response>(() => {});
		}
		return new Response(
			new ReadableStream({
				start(controller) {
					controller.enqueue(new TextEncoder().encode('{"response":'));
				},
				cancel,
			}),
		);
	});
	await Promise.all([redirected(file), redirected(player)]);
	expect(signals).toHaveLength(2);
	expect(signals.every((signal) => signal.aborted)).toBe(true);
	expect(cancel).toHaveBeenCalledTimes(1);
});

// Cap the test source too, so a regression cannot allocate indefinitely.
function oversized(chunk: number, headers: HeadersInit = {}) {
	const cancel = vi.fn();
	let remaining = 12;
	const pull = vi.fn((controller: ReadableStreamDefaultController<Uint8Array>) => {
		if (--remaining === 0) {
			controller.close();
			return;
		}
		controller.enqueue(new Uint8Array(chunk));
	});
	const response = new Response(new ReadableStream({ pull, cancel }, { highWaterMark: 0 }), {
		headers,
	});
	return { response, pull, cancel };
}

it("rejects an advertised oversized document before pulling any bytes", async () => {
	const { response, pull } = oversized(1, { "content-length": "999999999" });
	vi.stubGlobal("fetch", async () => response);
	await redirected(file);
	expect(pull).not.toHaveBeenCalled();
});

it("stops at the document limit even when Content-Length is wrong", async () => {
	const { response, pull, cancel } = oversized(1024 * 1024, { "content-length": "10" });
	vi.stubGlobal("fetch", async () => response);
	await redirected(player);
	expect(pull).toHaveBeenCalledTimes(3);
	expect(cancel).toHaveBeenCalledTimes(1);
});

function workshop(fields: object, artwork: (request: Request) => Response | Promise<Response>) {
	const calls: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		if (url.pathname.endsWith("/GetDetails/v1/")) {
			const details = { result: 1, visibility: 0, creator: "765", title: "Public mod", ...fields };
			return Response.json({ response: { publishedfiledetails: [details] } });
		}
		if (url.pathname.endsWith("/GetPlayerSummaries/v2/")) {
			return Response.json({
				response: { players: [{ steamid: "765", personaname: "Ven", profileurl: profile }] },
			});
		}
		calls.push(request);
		return artwork(request);
	});
	return calls;
}

async function publicMod() {
	const response = await fetchWorker(origin + file);
	expect(response.status).toBe(200);
	const html = await response.text();
	expect(componentPayload(html)).toContain("Public mod");
	return html;
}

it("skips oversized artwork while preserving the public preview", async () => {
	const { response, cancel, pull } = oversized(1024 * 1024);
	workshop({ preview_url: cdn }, () => response);
	await publicMod();
	expect(pull).toHaveBeenCalledTimes(5);
	expect(cancel).toHaveBeenCalledTimes(1);
});

it("keeps a valid file preview when optional artwork times out", async () => {
	const calls = workshop({ preview_url: cdn }, () => new Promise<Response>(() => {}));
	await publicMod();
	expect(calls).toHaveLength(1);
});

it("does not fetch an untrusted thumbnail or gallery GIF", async () => {
	const url = "https://images.steamusercontent.com.example.org/preview.gif";
	const calls = workshop(
		{ preview_url: url, previews: [{ url, filename: "image.gif", preview_type: 0 }] },
		redPixel,
	);
	const html = await publicMod();
	expect(calls).toHaveLength(0);
	expect(html).not.toContain("example.org");
});

it.each(["http://avatars.steamstatic.com/a", "https://example.org/next", "https://127.0.0.1/a"])(
	"validates each individual artwork redirect before contacting %s",
	async (destination) => {
		const second = "https://shared.fastly.steamstatic.com/art.png";
		const calls = workshop({ preview_url: cdn }, (request) =>
			Response.redirect(request.url === cdn ? second : destination),
		);
		await publicMod();
		expect(calls.map((r) => r.url)).toEqual([cdn, second]);
		for (const request of calls) {
			expect(request.redirect).toBe("manual");
			expect(request.headers.has("x-webapi-key")).toBe(false);
		}
	},
);

it("reads exactly the GIF header even when Steam ignores Range", async () => {
	const cancel = vi.fn();
	const chunks = [new TextEncoder().encode("GIF89a"), new Uint8Array([128, 2, 224, 1, 87, 99])];
	const pull = vi.fn((controller: ReadableStreamDefaultController<Uint8Array>) => {
		const chunk = chunks.shift();
		if (chunk) {
			controller.enqueue(chunk);
		}
	});
	const calls = workshop(
		{ previews: [{ url: cdn, filename: "image.GIF", preview_type: 0 }] },
		() =>
			new Response(new ReadableStream({ pull, cancel }, { highWaterMark: 0 }), {
				status: 200,
				headers: { "content-length": "100000000" },
			}),
	);
	const html = await publicMod();
	expect(calls).toHaveLength(1);
	expect(calls[0]?.headers.get("Range")).toBe("bytes=0-9");
	expect(html).toContain('property="og:image:width" content="640"');
	expect(html).toContain('property="og:image:height" content="480"');
	expect(pull).toHaveBeenCalledTimes(2);
	expect(cancel).toHaveBeenCalledTimes(1);
});

it("stops a stream of empty chunks that never makes progress", async () => {
	const { response, pull, cancel } = oversized(0);
	vi.stubGlobal("fetch", async () => response);
	await redirected(file);
	expect(pull).toHaveBeenCalledTimes(9);
	expect(cancel).toHaveBeenCalledTimes(1);
});

it.each([
	[],
	[{}],
	[{ steamid: "999" }],
	[{}, { steamid: "999" }],
	[{ steamid: "765" }, { steamid: "765" }],
])(
	"rejects a missing, ambiguous or mismatched profile before any inventory fetch (%#)",
	async (...ids) => {
		const players = ids.map((row) => ({
			personaname: "Unverified",
			profileurl: profile,
			communityvisibilitystate: 3,
			...row,
		}));
		const fetch = vi.fn(async () => Response.json({ response: { players } }));
		vi.stubGlobal("fetch", fetch);
		await redirected("/profiles/765/inventory/");
		expect(fetch).toHaveBeenCalledTimes(1);
	},
);

it("uses one short visibility cache lifetime and keeps public files during a creator outage", async () => {
	const requests: Array<Request> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		if (request.url.includes("/GetDetails/")) {
			const item = { result: 1, visibility: 0, creator: "765", title: "Public mod" };
			return Response.json({ response: { publishedfiledetails: [item] } });
		}
		requests.push(request);
		return new Response(null, { status: 500 });
	});
	const html = await publicMod();
	expect(componentPayload(html)).toContain(
		"[Steam user](https://steamcommunity.com/profiles/765/)",
	);
	await redirected(player);
	expect(requests).toHaveLength(2);
	for (const request of requests) {
		expect(request.cf).toMatchObject({ cacheTtlByStatus: { "200-299": 120, "300-599": -1 } });
		expect(request.headers.get("x-webapi-key")).toBe("test-key");
	}
});

it("rejects an invalid creator identifier without creating a link", async () => {
	const item = { result: 1, visibility: 0, creator: "765/other", title: "Bad creator" };
	const fetch = vi.fn(async () => Response.json({ response: { publishedfiledetails: [item] } }));
	vi.stubGlobal("fetch", fetch);
	await redirected(file);
	expect(fetch).toHaveBeenCalledTimes(1);
});

it(
	"enforces the six-second page deadline even when each Steam request meets its own deadline",
	{ timeout: 10_000 },
	async () => {
		mockCommunity({
			forumPage: { success: 1, total_count: 1, topics_html: '<div data-gidforumtopic="42"></div>' },
		});
		const requests = delaySteam(1650);
		await redirected("/groups/test/discussions/");
		expect(requests).toHaveLength(4);
		expect(requests.at(-1)?.aborted).toBe(true);
	},
);
