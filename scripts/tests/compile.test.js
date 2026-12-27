import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

function compile(mode, status = 0) {
	const folder = mkdtempSync(join(tmpdir(), "vx-compile-"));
	const builder = join(folder, "worker-build");
	const summary = join(folder, "summary");
	try {
		writeFileSync(
			builder,
			`#!/bin/sh
echo "$@"
echo 'Finished release profile [optimized] target(s) in 1m 23s' >&2
if [ "$2" != --no-opt ]; then
	echo 'Optimizing wasm binaries' >&2
	echo 'Done in 85s' >&2
fi
exit ${status}
`,
			{ mode: 0o755 },
		);
		writeFileSync(summary, "");
		const command = [join(import.meta.dir, "../compile.js"), builder, mode];
		const result = spawnSync(process.execPath, command, {
			encoding: "utf8",
			env: { GITHUB_STEP_SUMMARY: summary },
		});
		return { ...result, summary: readFileSync(summary, "utf8") };
	} finally {
		rmSync(folder, { recursive: true, force: true });
	}
}

test("reports compiler and optimizer time without a second build", () => {
	const result = compile("");
	expect(result.status).toBe(0);
	expect(result.stdout).toStartWith("--release . --locked\n");
	expect(result.summary).toContain("Cargo took **1m 23s**");
	expect(result.summary).toContain("wasm-opt took");
});

test("local saves skip the optimizer and still report build failures", () => {
	const result = compile("--dev");
	expect(result.status).toBe(0);
	expect(result.stdout).toStartWith("--release --no-opt . --locked\n");
	expect(result.summary).not.toContain("wasm-opt");
	expect(compile("--dev", 8).status).toBe(8);
});
