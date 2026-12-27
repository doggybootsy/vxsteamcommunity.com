import workersLint from "@cloudflare/oxlint-config/vite-plus";
import { cloudflare } from "@cloudflare/vite-plugin";
import { defineConfig } from "vite-plus";
import { watchWorker } from "./scripts/watch-worker.ts";

export default defineConfig({
	plugins: [cloudflare(), watchWorker()],
	server: {
		allowedHosts: ["tunnel.doggybootsy.com"],
	},
	fmt: { useTabs: true },
	lint: {
		extends: [workersLint],
		env: workersLint.env,
		ignorePatterns: workersLint.ignorePatterns,
		options: { typeAware: true, typeCheck: true },
	},
});
