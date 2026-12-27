// worker-build owns Cargo, wasm-bindgen and wasm-opt. Read its progress messages
// without invoking any stage twice. Missing markers only affect the timings.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { appendFileSync } from "node:fs";
import { createInterface } from "node:readline";

const [, , builder, mode] = process.argv;
const args = ["--release"];
if (mode === "--dev") {
	// Keep the same Cargo artifacts. Only skip the final optimizer on local saves.
	args.push("--no-opt");
}
const worker = spawn(builder, [...args, ".", "--locked"]);
let cargo;
let optimizerStart;
let optimizer;
function follow(stream, output) {
	createInterface({ input: stream }).on("line", (line) => {
		output.write(line + "\n");
		const finished = /Finished .+profile .* in ((?:\d+m )?[\d.]+s)/.exec(line);
		if (finished) {
			cargo = finished[1];
		}
		if (line.includes("Optimizing wasm binaries")) {
			optimizerStart = performance.now();
		}
		if (optimizerStart !== undefined && line.includes("Done in")) {
			optimizer = ((performance.now() - optimizerStart) / 1000).toFixed(2) + "s";
			optimizerStart = undefined;
		}
	});
}

follow(worker.stdout, process.stdout);
follow(worker.stderr, process.stderr);
const [status] = await once(worker, "close");
if (status !== 0) {
	process.exit(status ?? 1);
}

const summary = process.env.GITHUB_STEP_SUMMARY;
for (const [stage, duration] of [
	["Cargo", cargo],
	["wasm-opt", optimizer],
]) {
	if (duration) {
		process.stdout.write(`${stage} took ${duration}\n`);
		if (summary) {
			appendFileSync(summary, `- ${stage} took **${duration}**\n`);
		}
	}
}
