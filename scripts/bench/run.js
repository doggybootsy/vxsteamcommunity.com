// Measure batches from Node because the Worker clock doesn't advance during CPU work.
import { readFileSync } from "node:fs";
import { Miniflare } from "miniflare";

const runtime = new Miniflare({
	cf: false,
	enableDevRegistry: false,
	workers: [
		{
			config: {
				name: "preview-benchmark",
				compatibilityDate: "2026-12-17",
				env: { STEAM_API_KEY: { type: "text", value: "mock" } },
				manifest: {
					mainModule: "scripts/bench/worker.js",
					modules: {
						"scripts/bench/worker.js": {
							type: "esm",
							contents: readFileSync("scripts/bench/worker.js", "utf8"),
						},
						"build/index.js": { type: "esm", contents: readFileSync("build/index.js", "utf8") },
						"build/index_bg.wasm": { type: "wasm", contents: readFileSync("build/index_bg.wasm") },
					},
				},
			},
		},
	],
});

async function batch(name, count, prime = false) {
	const start = performance.now();
	const response = await runtime.dispatchFetch(
		`https://bench/${name}?count=${count}${prime ? "&prime" : ""}`,
	);
	const result = await response.text();
	if (!response.ok) {
		throw new Error(result);
	}
	return (performance.now() - start) / count;
}

try {
	await runtime.ready;
	for (const [name, count] of Object.entries({
		short: 200,
		long: 25,
		profile: 200,
		games: 40,
		reviews: 40,
		public: 20,
		"art-cold": 5,
		"art-warm": 30,
		"youtube-cold": 2,
		"youtube-warm": 10,
	})) {
		await batch(name, Math.ceil(count / 2), true);
		const samples = [];
		for (let i = 0; i < 5; i++) {
			samples.push(await batch(name, count));
		}
		const median = samples.sort((a, b) => a - b)[2];
		process.stdout.write(`${name.padEnd(14)} ${median.toFixed(3)} ms/request\n`);
	}
	const stalled = await batch("stalled", 1);
	process.stdout.write(
		`stalled        ${stalled.toFixed(0)} ms (one public profile, simulated 1600 ms friends lookup)\n`,
	);
} finally {
	await runtime.dispose();
}
