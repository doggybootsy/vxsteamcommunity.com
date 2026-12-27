import { file, serve } from "bun";
import { parseArgs } from "node:util";

const assets = new Map([
	["/", "index.html"],
	["/preview.js", "preview.js"],
	["/markdown.js", "markdown.js"],
	["/preview.css", "preview.css"],
]);

const steamMedia = "https://*.steamstatic.com https://*.steamusercontent.com";

export function workerOrigin(value) {
	const url = new URL(value);
	const local = ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname);
	const hosted = ["https://vxsteamcommunity.com", "https://tunnel.doggybootsy.com"].includes(
		url.origin,
	);
	if (
		!(hosted || (local && ["http:", "https:"].includes(url.protocol))) ||
		url.href !== url.origin + "/"
	) {
		throw new Error(
			"Use a local Worker origin, https://tunnel.doggybootsy.com or https://vxsteamcommunity.com.",
		);
	}
	return url.origin;
}

// Allow only preview route families, never the dev server's assets or arbitrary URLs.
const route =
	/^\/(?:sharedfiles|workshop|app|stats|achievements|profiles|id|groups|gid|games|ogg|discussions|market)(?:\/|$)/;
function previewUrl(origin, path) {
	if (
		!path.startsWith("/") ||
		path.startsWith("//") ||
		path.length > 8192 ||
		/[\\#\r\n\t]/.test(path)
	) {
		return null;
	}
	const url = URL.parse(path, origin);
	if (!url || url.origin !== origin || url.username || url.password || !route.test(url.pathname)) {
		return null;
	}
	// Preserve raw query values so the JSON matches the actual embed, including button URLs.
	if (!url.search.slice(1).split("&").includes("format=json")) {
		url.search += (url.search ? "&" : "?") + "format=json";
	}
	return url;
}

function error(status, message) {
	return Response.json({ message }, { status, headers: { "Cache-Control": "no-store" } });
}

async function preview(origin, path) {
	const url = previewUrl(origin, path);
	if (!url) {
		return error(400, "Enter a supported Steam Community path starting with /.");
	}

	const started = performance.now();
	const signal = AbortSignal.timeout(9000);
	try {
		const response = await fetch(url, { redirect: "manual", signal });
		if (
			!response.ok ||
			!response.headers.get("content-type")?.startsWith("application/json") ||
			!response.body
		) {
			await response.body?.cancel();
			if (response.status === 422) {
				return error(422, "Only Open Graph fits the Discord limits for this page.");
			}
			if (response.status === 404 || (response.status >= 300 && response.status < 400)) {
				return error(404, "No public preview is available for that link.");
			}
			return error(
				502,
				"The Worker did not return a component. Check that it supports ?format=json.",
			);
		}

		// Enforce the same size limit on the decoded stream as on the inline JSON.
		const bytes = new Uint8Array(3000);
		let size = 0;
		for await (const chunk of response.body) {
			if (size + chunk.length > bytes.length) {
				return error(502, "The preview exceeds 3,000 bytes.");
			}
			bytes.set(chunk, size);
			size += chunk.length;
		}
		const payload = bytes.subarray(0, size);
		const component = JSON.parse(new TextDecoder().decode(payload))?.component;
		if (component?.type !== 17 || !Array.isArray(component.components)) {
			return error(502, "The Worker returned an invalid component.");
		}
		const headers = new Headers({
			"Content-Type": "application/json; charset=utf-8",
			"Cache-Control": "no-store",
			"X-Preview-Origin": origin,
			"X-Preview-Ms": String(Math.round(performance.now() - started)),
		});
		// Only the loopback Worker supplies layout and cache diagnostics.
		const report = response.headers.get("X-VX-Preview");
		if (
			report &&
			report.length <= 512 &&
			["localhost", "127.0.0.1", "[::1]"].includes(url.hostname)
		) {
			headers.set("X-VX-Preview", report);
		}
		return new Response(payload, { headers });
	} catch {
		if (signal.aborted) {
			return error(504, "The preview timed out. Try again.");
		}
		return error(502, "Could not load preview JSON. Check the Worker and --origin.");
	}
}

export function startServer(upstream, port) {
	const origin = workerOrigin(upstream);
	const csp = [
		"default-src 'self'",
		"frame-ancestors 'none'",
		"base-uri 'none'",
		"form-action 'none'",
		"style-src 'self' 'unsafe-inline'",
		`img-src ${origin} ${steamMedia} https://cdn.discordapp.com https://i.ytimg.com https://img.youtube.com`,
		`media-src ${steamMedia}`,
	].join("; ");
	return serve({
		hostname: "127.0.0.1",
		port,
		fetch(request, server) {
			const host = request.headers.get("host");
			if (host !== `127.0.0.1:${server.port}` && host !== `localhost:${server.port}`) {
				return error(403, "Local requests only.");
			}
			if (request.method !== "GET") {
				return error(405, "Only GET is supported.");
			}
			const url = new URL(request.url);
			if (url.pathname === "/api/preview") {
				const from = request.headers.get("origin");
				const site = request.headers.get("sec-fetch-site");
				if (
					(from && from !== `http://${host}`) ||
					(site && site !== "same-origin" && site !== "none")
				) {
					return error(403, "Use the local preview page.");
				}
				return preview(origin, url.searchParams.get("path") ?? "");
			}
			const asset = assets.get(url.pathname);
			if (!asset) {
				return error(404, "Page not found.");
			}
			return new Response(file(`${import.meta.dir}/${asset}`), {
				headers: {
					"Cache-Control": "no-store",
					"Content-Security-Policy": csp,
					"Referrer-Policy": "no-referrer",
					"X-Content-Type-Options": "nosniff",
				},
			});
		},
	});
}

if (import.meta.main) {
	const { values } = parseArgs({
		options: {
			origin: { type: "string", default: "http://127.0.0.1:5173" },
			port: { type: "string", default: "4178" },
		},
	});
	const port = Number(values.port);
	if (!Number.isInteger(port) || port < 1 || port > 65_535) {
		throw new Error("Invalid --port.");
	}
	const server = startServer(values.origin, port);
	process.stdout.write(`Preview at ${server.url} using ${values.origin}\n`);
}
