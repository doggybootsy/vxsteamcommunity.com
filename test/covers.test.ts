import { expect, it, vi } from "vite-plus/test";
import { fetchWorker, redPixel } from "./worker";

const covers = "https://example.com/@/covers/";

function wait(ms: number): Promise<void> {
	return new Promise((resolve) => {
		setTimeout(resolve, ms);
	});
}

function catalog(ids: Array<number>) {
	return Response.json({
		response: {
			store_items: ids.map((id) => ({
				id,
				assets: {
					asset_url_format: "steam/apps/" + id + "/${FILENAME}",
					library_capsule: "cover.png",
				},
			})),
		},
	});
}

function bluePixel() {
	return new Response(
		Uint8Array.from(
			atob(
				"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYPgPAAEDAQAIicLsAAAAAElFTkSuQmCC",
			),
			(c) => c.charCodeAt(0),
		),
		{ headers: { "Content-Type": "image/png" } },
	);
}

it("keeps completed covers in activity order when slow downloads exceed the mosaic deadline", async () => {
	const ids = [901, 902, 903, 904, 905, 906, 907, 908, 909];
	const stalled: Array<AbortSignal> = [];
	let active = 0;
	let maximum = 0;
	vi.stubGlobal("fetch", async (request: Request, init: RequestInit) => {
		const url = new URL(request.url);
		if (url.hostname === "api.steampowered.com") {
			// Two waves of stalled requests after the catalog would exceed the outer deadline.
			await wait(1100);
			return catalog([...ids].reverse());
		}
		maximum = Math.max(maximum, ++active);
		if (url.pathname.includes("/902/") || url.pathname.includes("/903/")) {
			// The blue cover completes first, but red should still appear on the left.
			const red = url.pathname.includes("/902/");
			await wait(red ? 50 : 10);
			active--;
			return red ? redPixel() : bluePixel();
		}
		if (init.signal) {
			stalled.push(init.signal);
			init.signal.addEventListener(
				"abort",
				() => {
					active--;
				},
				{ once: true },
			);
		}
		return new Promise<Response>(() => {});
	});
	const partial = await fetchWorker(covers + ids.join(",") + ".png");
	expect(partial.status).toBe(200);
	expect(partial.headers.get("cache-control")).toContain("max-age=300");
	expect(maximum).toBe(4);
	expect(stalled).toHaveLength(7);
	expect(stalled.every((signal) => signal.aborted)).toBe(true);

	vi.stubGlobal("fetch", async (request: Request) => {
		if (request.url.includes("/GetItems/")) {
			return catalog([902, 903]);
		}
		return request.url.includes("/902/") ? redPixel() : bluePixel();
	});
	const complete = await fetchWorker(covers + "902,903.png");
	expect(complete.headers.get("cache-control")).toContain("max-age=86400");
	expect(new Uint8Array(await partial.arrayBuffer())).toEqual(
		new Uint8Array(await complete.arrayBuffer()),
	);
});

it("cancels a cover stream above one MiB without losing other tiles", async () => {
	const cancel = vi.fn();
	const pull = vi.fn((controller: ReadableStreamDefaultController<Uint8Array>) => {
		controller.enqueue(new Uint8Array(512 * 1024));
	});
	vi.stubGlobal("fetch", async (request: Request) => {
		if (request.url.includes("/GetItems/")) {
			return catalog([911, 912]);
		}
		if (request.url.includes("/911/")) {
			return new Response(new ReadableStream({ pull, cancel }, { highWaterMark: 0 }));
		}
		return redPixel();
	});
	const response = await fetchWorker(covers + "911,912.png");
	expect(response.status).toBe(200);
	expect(response.headers.get("content-type")).toBe("image/png");
	expect(response.headers.get("cache-control")).toContain("max-age=300");
	expect(pull).toHaveBeenCalledTimes(3);
	expect(cancel).toHaveBeenCalledTimes(1);
});
