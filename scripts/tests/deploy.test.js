import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = join(import.meta.dir, "../deploy.sh");

function dryRun({ ci = false, packaged = false, buildStatus = 0 } = {}) {
	const cwd = mkdtempSync(join(tmpdir(), "vx-deploy-"));
	try {
		// Only the two stubs are on PATH. Neither the real CLI nor Cargo can run.
		writeFileSync(join(cwd, "cf"), '#!/bin/sh\nprintf "cf <%s>\\n" "$@"\n', { mode: 0o755 });
		writeFileSync(join(cwd, "bun"), `#!/bin/sh\necho "bun $*"\nexit ${buildStatus}\n`, {
			mode: 0o755,
		});
		if (packaged) {
			const worker = join(cwd, ".cloudflare/output/v1/workers/default");
			mkdirSync(worker, { recursive: true });
			writeFileSync(join(worker, "worker.config.json"), "{}");
		}
		return spawnSync("/bin/sh", [script, "--dry-run", "--message", "Test package"], {
			cwd,
			encoding: "utf8",
			env: { PATH: cwd, WORKERS_CI: ci ? "1" : "" },
		});
	} finally {
		rmSync(cwd, { recursive: true, force: true });
	}
}

const flags = "cf <--dry-run>\ncf <--message>\ncf <Test package>\n";

test("Workers Builds deploys its existing package without a second build", () => {
	const result = dryRun({ ci: true, packaged: true });
	expect(result.status).toBe(0);
	expect(result.stdout).toBe("cf <deploy>\ncf <--prebuilt>\n" + flags);
});

test("missing Workers Builds output fails before starting Cargo or deploying", () => {
	const result = dryRun({ ci: true });
	expect(result.status).toBe(1);
	expect(result.stderr).toContain("bun run build:ci");
	expect(result.stdout).toBe("");
});

test("local deployments build current sources even if an old package exists", () => {
	const result = dryRun({ packaged: true });
	expect(result.status).toBe(0);
	expect(result.stdout).toBe("bun run worker\ncf <deploy>\n" + flags);
});

test("a failed local build stops the deployment", () => {
	const result = dryRun({ buildStatus: 2 });
	expect(result.status).toBe(2);
	expect(result.stdout).toBe("bun run worker\n");
});
