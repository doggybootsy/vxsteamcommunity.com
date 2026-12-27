import { serve } from "bun";
import { afterAll, beforeEach, expect, test } from "bun:test";
import { startServer, workerOrigin } from "./server.js";

const payload = String.raw`{"component":{"type":17,"components":[{"type":10,"content":"Hi \u003c3"}]}}`;
const calls = [];
const diagnostics = JSON.stringify({ image: "hit", compact: true });
const worker = serve({
	hostname: "127.0.0.1",
	port: 0,
	fetch(request) {
		calls.push(request);
		switch (new URL(request.url).pathname) {
			case "/app/8":
				return new Response(payload, {
					headers: { "Content-Type": "application/json", "X-VX-Preview": diagnostics },
				});
			case "/app/1":
				return Response.redirect(new URL("/app/2", request.url));
			case "/app/3":
				return new Response("<html>Steam</html>", { headers: { "Content-Type": "text/html" } });
			case "/app/4":
				return Response.json({ message: "private" }, { status: 404 });
			case "/app/5":
				return Response.json({ message: "Open Graph" }, { status: 422 });
			case "/app/6":
				return Response.json({ component: { type: 17, components: ["x".repeat(3000)] } });
			case "/app/7":
				return Response.json({ secret: "private" });
			default:
				return new Response(payload, {
					headers: { "Content-Type": "application/json; charset=utf-8" },
				});
		}
	},
});
const server = startServer(worker.url.href, 0);
beforeEach(() => {
	calls.length = 0;
});
afterAll(() => {
	server.stop(true);
	worker.stop(true);
});

function preview(path, options) {
	const url = new URL("/api/preview", server.url);
	url.searchParams.set("path", path);
	return fetch(url, options);
}

test("serves the local viewer and keeps its request URLs private", async () => {
	const page = await fetch(server.url);
	expect(page.headers.get("content-type")).toContain("text/html");
	expect(page.headers.get("referrer-policy")).toBe("no-referrer");
	expect(page.headers.get("content-security-policy")).toContain("frame-ancestors 'none'");
	expect(page.headers.get("content-security-policy")).toContain(`img-src ${worker.url.origin}`);
	for (const asset of ["/markdown.js", "/preview.js", "/preview.css"]) {
		const response = await fetch(new URL(asset, server.url));
		expect(response.status).toBe(200);
		expect(response.headers.get("content-type")).toContain(
			asset.endsWith(".css") ? "text/css" : "javascript",
		);
	}
	expect(calls).toHaveLength(0);
});

test("limits the configured Worker to local development or a known VX origin", () => {
	for (const origin of [
		"http://localhost:5173",
		"http://[::1]:5173",
		"https://tunnel.doggybootsy.com",
		"https://vxsteamcommunity.com",
	]) {
		expect(workerOrigin(origin)).toBe(origin);
	}
	for (const origin of [
		"file:///",
		"https://vxsteamcommunity.com.example.com",
		"http://vxsteamcommunity.com",
		"http://localhost@attacker.invalid",
		"https://user@vxsteamcommunity.com",
		"http://127.0.0.1:5173/secrets",
	]) {
		expect(() => workerOrigin(origin)).toThrow();
	}
});

test("returns exact component bytes and preserves raw path and query without credentials", async () => {
	const path = "/market/listings/730/A%20%7C%20B?tag=1&tag=2&detail=8564351696217783986";
	const response = await preview(path, { headers: { Authorization: "secret", Cookie: "a=b" } });
	expect(response.status).toBe(200);
	expect(response.headers.get("x-preview-origin")).toBe(worker.url.origin);
	expect(await response.text()).toBe(payload);
	expect(calls).toHaveLength(1);
	expect(calls[0].url).toBe(worker.url.origin + path + "&format=json");
	expect(calls[0].headers.has("authorization")).toBe(false);
	expect(calls[0].headers.has("cookie")).toBe(false);
});

test("passes local diagnostics separately from the original payload", async () => {
	const response = await preview("/app/8");
	expect(response.headers.get("X-VX-Preview")).toBe(diagnostics);
	expect(response.headers.get("X-Preview-Ms")).toMatch(/^\d+$/);
	expect(await response.text()).toBe(payload);
});

test("adds the debug parameter exactly once", async () => {
	await preview("/app/730");
	await preview("/app/730?format=json");
	expect(calls.map((request) => request.url)).toEqual(
		Array(2).fill(worker.url.origin + "/app/730?format=json"),
	);
});

test("rejects alternate destinations and non-preview paths before making a request", async () => {
	for (const path of [
		"https://example.com/app/1",
		"//example.com/app/1",
		String.raw`/\example.com/app/1`,
		"/app/../.dev.vars",
		"/open/app/1",
		"/api/preview",
		"/src/lib.rs",
		"/public/app/1",
	]) {
		expect((await preview(path)).status).toBe(400);
	}
	expect(calls).toHaveLength(0);
});

test("restricts requests to the local preview UI", async () => {
	for (const headers of [
		{ Host: "untrusted.invalid" },
		{ Origin: "https://untrusted.invalid" },
		{ "Sec-Fetch-Site": "cross-site" },
	]) {
		expect((await preview("/app/730", { headers })).status).toBe(403);
	}
	expect((await preview("/app/730", { method: "POST" })).status).toBe(405);
	expect((await fetch(new URL("/server.js", server.url))).status).toBe(404);
	expect(calls).toHaveLength(0);
});

test("never follows redirects and rejects non-JSON, oversized or unrelated responses", async () => {
	for (const [app, status] of [
		[1, 404],
		[3, 502],
		[4, 404],
		[5, 422],
		[6, 502],
		[7, 502],
	]) {
		const res = await preview(`/app/${app}`);
		expect(res.status).toBe(status);
		expect(await res.text()).not.toContain("private");
	}
	expect(calls).toHaveLength(6);
});
