import { sleep } from "bun";
import { expect, test } from "bun:test";
import { EventEmitter } from "node:events";
import { watchWorker } from "../watch-worker.ts";

function watch(build) {
	const watcher = new EventEmitter();
	const errors = [];
	const logger = { error: (message) => errors.push(message) };
	watchWorker(build).configureServer({ watcher, config: { root: "/project", logger } });
	return {
		change: (file) => watcher.emit("all", "change", `/project/${file}`),
		errors,
	};
}

test("only Worker inputs trigger rebuilds and bursts of saves are coalesced", async () => {
	let builds = 0;
	const { change } = watch(async () => builds++);
	for (const file of [
		"build/index.js",
		"build/index_bg.wasm",
		"target/out.rs",
		"test/http.test.ts",
	]) {
		change(file);
	}
	await sleep(150);
	expect(builds).toBe(0);
	for (const file of [
		"src/community/user.rs",
		"src/html/open.html",
		"src/html/site.css",
		"src/emoji-ids.json",
		"Cargo.toml",
		"Cargo.lock",
	]) {
		change(file);
		change(file);
		await sleep(150);
	}
	expect(builds).toBe(6);
});

test("edits during compilation wait for Cargo and retry after a failed build", async () => {
	const first = Promise.withResolvers();
	let builds = 0;
	const { change, errors } = watch(async () => {
		if (++builds === 1) {
			await first.promise;
		}
	});
	change("src/lib.rs");
	await sleep(150);
	change("src/community.rs");
	change("src/routes.rs");
	await sleep(150);
	expect(builds).toBe(1);
	first.reject(new Error("invalid syntax"));
	await sleep(0);
	expect(errors).toEqual(["Error: invalid syntax"]);
	expect(builds).toBe(2);
});
