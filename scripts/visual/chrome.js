// Use Chrome's built-in DevTools protocol so CI can run the same check
// without installing a browser driver or downloading a second browser.
import { sleep, spawn, which } from "bun";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

function browserPath() {
	for (const name of [
		process.env.CHROME_BIN,
		"google-chrome",
		"chromium",
		"chromium-browser",
		"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
		"/Applications/Helium.app/Contents/MacOS/Helium",
	]) {
		if (name && which(name)) {
			return name;
		}
	}
	throw new Error("Set CHROME_BIN to a Chrome or Chromium executable.");
}

async function openTab(profile, chrome) {
	const portFile = join(profile, "DevToolsActivePort");
	let port;
	for (let attempt = 0; attempt < 200 && chrome.exitCode === null; attempt++) {
		if (!port) {
			const text = await readFile(portFile, "utf8").catch(() => "");
			port = Number.parseInt(text, 10);
		}
		if (port) {
			const response = await fetch(`http://127.0.0.1:${port}/json/list`);
			const tab = (await response.json()).find((entry) => entry.type === "page");
			if (tab) {
				const socket = new WebSocket(tab.webSocketDebuggerUrl);
				await once(socket, "open", { signal: AbortSignal.timeout(5000) });
				return socket;
			}
		}
		await sleep(50);
	}
	throw new Error(port ? "Chrome did not open a tab." : "Chrome did not start DevTools.");
}

function commands(socket) {
	let sequence = 0;
	return async (method, params = {}) => {
		const id = ++sequence;
		const { promise, resolve, reject } = Promise.withResolvers();
		function receive(event) {
			const message = JSON.parse(event.data);
			if (message.id === id) {
				if (message.error) {
					reject(new Error(`${method} failed. ${message.error.message}`));
				} else {
					resolve(message.result);
				}
			}
		}
		const timer = setTimeout(() => reject(new Error(`${method} timed out`)), 10_000);
		socket.addEventListener("message", receive);
		try {
			socket.send(JSON.stringify({ id, method, params }));
			return await promise;
		} finally {
			clearTimeout(timer);
			socket.removeEventListener("message", receive);
		}
	};
}

export async function withChrome(url, check) {
	const binary = browserPath();
	const profile = await mkdtemp(join(tmpdir(), "vx-visual-"));
	let chrome;
	let socket;
	try {
		chrome = spawn(
			[
				binary,
				"--headless",
				"--hide-scrollbars",
				"--log-level=3",
				"--disable-gpu",
				"--use-mock-keychain",
				"--disable-default-apps",
				"--no-first-run",
				"--no-default-browser-check",
				"--disable-background-networking",
				"--disable-component-update",
				"--disable-extensions",
				"--disable-sync",
				"--no-proxy-server",
				"--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
				"--remote-debugging-port=0",
				`--user-data-dir=${profile}`,
				"about:blank",
			],
			{ env: { PATH: process.env.PATH, HOME: profile }, stderr: "inherit" },
		);
		socket = await openTab(profile, chrome);
		const send = commands(socket);
		const { errorText } = await send("Page.navigate", { url });
		if (errorText) {
			throw new Error(`Cannot load the local preview. ${errorText}`);
		}
		await check(send);
	} finally {
		socket?.close();
		chrome?.kill();
		await chrome?.exited;
		await rm(profile, { recursive: true, force: true, maxRetries: 3 });
	}
}
