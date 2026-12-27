import { mkdir, writeFile } from "node:fs/promises";
import { startServer } from "../preview/server.js";
import { withChrome } from "./chrome.js";
import { startFixture } from "./fixture.js";

// This function runs inside the preview tab. Check the layout directly so
// differences in platform fonts and antialiasing don't break CI.
async function inspect(mode) {
	for (let i = 0; i < 100 && !window.__previewReady; i++) {
		if (window.__previewError) {
			throw new Error(window.__previewError);
		}
		await new Promise((resolve) => {
			setTimeout(resolve, 50);
		});
	}
	if (!window.__previewReady) {
		throw new Error("The preview did not finish loading.");
	}
	document.getElementById(mode).click();
	const card = document.querySelector("[data-preview-card]");
	const rect = card.getBoundingClientRect();
	const bounds = (selector) => card.querySelector(selector).getBoundingClientRect();
	const mobile = mode === "mobile";
	const failures = [];
	function check(ok, description) {
		if (!ok) {
			failures.push(`${mode} — ${description}`);
		}
	}

	const panel = document.getElementById("diagnostics");
	panel.open = true;
	const metrics = panel.innerText;
	check(
		!panel.hidden && metrics.includes("Hit") && metrics.includes("Compact"),
		"Missing cache or layout diagnostics",
	);
	check(
		metrics.includes("optional icons") && metrics.includes("1 image"),
		"Missing layout omissions",
	);
	check(document.documentElement.scrollWidth <= innerWidth, "Page overflows horizontally");
	check(rect.width === (mobile ? 354 : 600), `Unexpected card width ${rect.width}px`);
	check(card.scrollWidth <= card.clientWidth, "Card content is clipped");
	check(
		getComputedStyle(card, "::before").backgroundColor === "rgb(102, 192, 244)",
		"Missing Steam blue accent",
	);
	const title = bounds("h2");
	const thumb = bounds(".thumbnail");
	check(thumb.width === 85 && thumb.height === 85, "Thumbnail changed size");
	check(title.right + 15 <= thumb.left, "Title runs into the thumbnail");
	check(mobile ? title.height > 26 : title.height === 26, "Unexpected title wrapping");
	check(
		[...card.querySelectorAll("img")].every((image) => image.naturalWidth > 0),
		"An image did not load",
	);
	const left = bounds(".gallery > :first-child");
	const right = bounds(".gallery > :last-child");
	check(left.top === right.top && right.left - left.right === 4, "Gallery lost its two columns");
	check(left.width === right.width && left.width > 100, "Gallery tiles have unexpected widths");
	const first = bounds(".action:first-child");
	const last = bounds(".action:last-child");
	check(mobile ? last.top >= first.bottom : last.top === first.top, "Unexpected button wrapping");
	check(last.bottom < rect.bottom && last.right < rect.right, "Last button is clipped");

	const { x, y, width, height } = rect;
	return {
		failures,
		clip: { x: x - 10, y: y - 10, width: width + 20, height: height + 20, scale: 1 },
	};
}

const fixture = startFixture();
const server = startServer(fixture.url.href, 0);
try {
	await mkdir("target/visual", { recursive: true });
	await withChrome(`${server.url}#/sharedfiles/filedetails/?id=1`, async (send) => {
		const failures = [];
		for (const [mode, width] of [
			["desktop", 1200],
			["mobile", 390],
		]) {
			await send("Emulation.setDeviceMetricsOverride", {
				width,
				height: 1000,
				deviceScaleFactor: 1,
				mobile: mode === "mobile",
			});
			const { result, exceptionDetails } = await send("Runtime.evaluate", {
				expression: `(${inspect})(${JSON.stringify(mode)})`,
				awaitPromise: true,
				returnByValue: true,
			});
			if (exceptionDetails) {
				throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
			}
			failures.push(...result.value.failures);
			const { data } = await send("Page.captureScreenshot", {
				clip: result.value.clip,
				captureBeyondViewport: true,
			});
			const path = `target/visual/${mode}.png`;
			await writeFile(path, Buffer.from(data, "base64"));
			process.stdout.write(`${path}\n`);
		}
		if (failures.length) {
			throw new Error(failures.join("\n"));
		}
	});
} finally {
	server.stop(true);
	fixture.stop(true);
}
