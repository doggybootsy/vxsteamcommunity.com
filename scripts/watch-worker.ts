import { spawn } from "node:child_process";
import { once } from "node:events";
import { relative } from "node:path";
import type { Plugin } from "vite-plus";

async function buildWorker(root: string) {
	const worker = spawn("bun", ["run", "worker", "--dev"], { cwd: root, stdio: "inherit" });
	await once(worker, "close");
	if (worker.exitCode !== 0) {
		throw new Error("Worker build failed. Save a source file to retry.");
	}
}

// Vite already reloads the generated JS and Wasm. Only watch their inputs here.
export function watchWorker(build = buildWorker): Plugin {
	return {
		name: "watch-rust-worker",
		apply: "serve",
		configureServer({ watcher, config }) {
			let timer: ReturnType<typeof setTimeout>;
			let running = false;
			let dirty = false;

			// One follow-up build covers all edits made while Cargo was running.
			async function rebuild() {
				if (running) {
					return;
				}
				running = true;
				while (dirty) {
					dirty = false;
					try {
						await build(config.root);
					} catch (error) {
						config.logger.error(String(error));
					}
				}
				running = false;
			}

			watcher.on("all", (_event, file) => {
				const path = relative(config.root, file);
				if (!/^(Cargo\.(toml|lock)|src\/.+\.(rs|html|css|json))$/.test(path)) {
					return;
				}
				dirty = true;
				clearTimeout(timer);
				timer = setTimeout(() => void rebuild(), 100);
			});
		},
	};
}
