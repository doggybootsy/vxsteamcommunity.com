import { renderEmoji, renderMarkdown } from "./markdown.js";

const byId = (id) => document.getElementById(id);
const pathInput = byId("path");
const stage = byId("stage");
const json = byId("json");
const status = byId("status");

function element(tag, className, ...children) {
	const node = document.createElement(tag);
	node.className = className;
	node.append(...children);
	return node;
}

function media(item, origin, thumbnail = false) {
	const url = URL.parse(item.media?.url);
	const local =
		url?.origin === origin && /^\/@\/(covers|game-icons|youtube-cover)\//.test(url.pathname);
	const steam =
		url?.protocol === "https:" && /\.(steamstatic|steamusercontent)\.com$/.test(url.hostname);
	const poster = url?.origin === "https://i.ytimg.com" || url?.origin === "https://img.youtube.com";
	const unavailable = element("span", "unavailable", "Media unavailable");
	if (!url || url.username || url.password || !(local || steam || poster)) {
		return unavailable;
	}
	const video = !thumbnail && steam && /\.(mov|webm|mp4)$/i.test(url.pathname);
	const node = element(video ? "video" : "img", thumbnail ? "thumbnail" : "media");
	if (video) {
		node.controls = true;
		node.playsInline = true;
		node.preload = "metadata";
	} else {
		node.alt = item.description ?? "";
	}
	node.addEventListener("error", () => node.replaceWith(unavailable), { once: true });
	node.src = url.href;
	return node;
}

function linkButton(item) {
	const url = URL.parse(item.url);
	const button = element("a", "action");
	if (item.emoji) {
		button.append(renderEmoji(item.emoji));
	}
	button.append(item.label ?? "", byId("external").content.cloneNode(true));
	if (!item.disabled && (url?.protocol === "https:" || url?.protocol === "http:")) {
		button.href = url.href;
		button.target = "_blank";
		button.rel = "noopener noreferrer";
	} else {
		button.setAttribute("aria-disabled", "true");
	}
	return button;
}

function renderCard(component, origin) {
	let count = 0;
	function render(item) {
		if (++count > 40) {
			throw new Error("This preview exceeds Discord’s component limit.");
		}
		switch (item.type) {
			case 17: {
				const card = element("article", "card stack", ...item.components.map(render));
				card.dataset.previewCard = "";
				if (Number.isInteger(item.accent_color)) {
					card.style.setProperty("--accent", "#" + item.accent_color.toString(16).padStart(6, "0"));
				}
				return card;
			}
			case 9:
				return element(
					"section",
					"section",
					element("div", "stack", ...item.components.map(render)),
					render(item.accessory),
				);
			case 10:
				return element("div", "markdown", renderMarkdown(item.content));
			case 11:
				return media(item, origin, true);
			case 12:
				return element("div", "gallery", ...item.items.map((entry) => media(entry, origin)));
			case 14:
				return element(
					"div",
					[
						"separator",
						item.spacing === 2 ? "large" : "",
						item.divider === false ? "empty" : "",
					].join(" "),
				);
			case 1:
				return element("div", "actions", ...item.components.map(render));
			case 2:
				return linkButton(item);
			default:
				throw new Error("Unknown component type " + item.type);
		}
	}
	return { card: render(component), count };
}

function steamPath(input) {
	const url = URL.parse(input, "https://steamcommunity.com");
	const allowed = [
		"steamcommunity.com",
		"www.steamcommunity.com",
		"vxsteamcommunity.com",
		"tunnel.doggybootsy.com",
		"localhost",
		"127.0.0.1",
		"[::1]",
	];
	if (
		!url ||
		!allowed.includes(url.hostname) ||
		!["https:", "http:"].includes(url.protocol) ||
		url.username ||
		url.password
	) {
		throw new Error("Enter a Steam Community link, VX link or route path.");
	}
	return url.pathname.replace(/^\/+/, "/") + url.search;
}

function showJSON(visible) {
	byId("toggle").setAttribute("aria-pressed", String(visible));
	stage.hidden = visible;
	json.hidden = !visible;
}

function showMetrics(headers, bytes, mediaTime) {
	const rows = [
		["Worker request", headers.get("X-Preview-Ms") + " ms"],
		["Media and fonts", mediaTime + " ms"],
		["Payload", bytes.toLocaleString() + " of 3,000 bytes"],
	];
	const report = headers.get("X-VX-Preview");
	if (report) {
		const info = JSON.parse(report);
		const omissions = [];
		if (!info.icons) {
			omissions.push("optional icons");
		}
		if (info.omittedImages) {
			omissions.push(info.omittedImages === 1 ? "1 image" : info.omittedImages + " images");
		}
		if (info.omittedBlocks) {
			omissions.push(
				info.omittedBlocks === 1 ? "1 text block" : info.omittedBlocks + " text blocks",
			);
		}
		if (info.partial) {
			omissions.push("profile details timed out");
		}
		rows.push(
			["Image cache", { hit: "Hit", miss: "Miss", bypass: "Bypassed" }[info.image]],
			["Card layout", info.compact ? "Compact" : "Full"],
			["Omitted", omissions.join(" · ") || "None"],
		);
	}
	byId("metrics").replaceChildren(
		...rows.map(([label, value]) =>
			element("div", "", element("dt", "", label), element("dd", "", value)),
		),
	);
	byId("diagnostics").hidden = false;
}

function loaded(node) {
	const video = node.localName === "video";
	if (video ? node.readyState > 0 : node.complete) {
		return Promise.resolve();
	}
	return new Promise((resolve) => {
		node.addEventListener(video ? "loadedmetadata" : "load", resolve, { once: true });
		node.addEventListener("error", resolve, { once: true });
	});
}

// An offscreen WebKit view can wait for the same layout a person sees.
let current;
async function preview(input) {
	current?.abort();
	const request = new AbortController();
	current = request;
	window.__previewReady = false;
	window.__previewError = "";
	stage.replaceChildren();
	json.textContent = "";
	showJSON(false);
	byId("toggle").disabled = true;
	byId("limits").textContent = "";
	byId("diagnostics").hidden = true;
	status.textContent = "Loading preview…";
	try {
		const path = steamPath(input);
		pathInput.value = path;
		if (location.hash.slice(1) !== path) {
			history.replaceState(null, "", "#" + path);
		}
		for (const link of document.querySelectorAll("nav a")) {
			link.setAttribute("aria-current", String(link.hash === location.hash));
		}

		const response = await fetch("/api/preview?" + new URLSearchParams({ path }), {
			signal: request.signal,
		});
		const raw = await response.text();
		if (request.signal.aborted) {
			return;
		}
		const payload = JSON.parse(raw);
		if (!response.ok) {
			throw new Error(payload.message || "Unable to load preview.");
		}
		const origin = response.headers.get("X-Preview-Origin");
		byId("source").textContent = new URL(origin).host;
		const mediaStart = performance.now();
		const { card, count } = renderCard(payload.component, origin);
		const size = new TextEncoder().encode(raw).length;
		byId("limits").textContent = count + "/40 components · " + size + "/3000 bytes";
		json.textContent = JSON.stringify(payload, null, 2);
		byId("toggle").disabled = false;
		stage.append(card);
		status.textContent = "";
		const assets = Array.from(card.querySelectorAll("img,video"));
		const ready = Promise.all([document.fonts.ready, ...assets.map(loaded)]);
		await Promise.race([
			ready,
			new Promise((resolve) => {
				setTimeout(resolve, 8000);
			}),
		]);
		if (request.signal.aborted) {
			return;
		}
		const missing = assets.filter((node) =>
			node.localName === "video" ? !node.readyState : !node.naturalWidth,
		);
		if (missing.length || card.querySelector(".unavailable")) {
			status.textContent = "Some media could not load. The preview may be incomplete.";
		}
		showMetrics(response.headers, size, Math.round(performance.now() - mediaStart));
		window.__previewReady = true;
	} catch (error) {
		if (request.signal.aborted) {
			return;
		}
		window.__previewError = error.message;
		status.textContent = error.message;
	}
}

document.querySelector("form").addEventListener("submit", (event) => {
	event.preventDefault();
	void preview(pathInput.value.trim());
});
for (const mode of ["desktop", "mobile"]) {
	byId(mode).addEventListener("click", () => {
		stage.classList.toggle("mobile", mode === "mobile");
		byId("desktop").setAttribute("aria-pressed", String(mode === "desktop"));
		byId("mobile").setAttribute("aria-pressed", String(mode === "mobile"));
		showJSON(false);
	});
}
byId("toggle").addEventListener("click", () => showJSON(json.hidden));
function fromURL() {
	void preview(location.hash.slice(1) || document.querySelector("nav a").hash.slice(1));
}
window.addEventListener("hashchange", fromURL);
fromURL();
