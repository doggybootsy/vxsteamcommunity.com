import { bindings, defineConfig } from "cf/config";

export default defineConfig({
	worker: {
		name: "vxsteamcommunity-com",
		compatibilityDate: "2026-12-17",
		// Generated from src/lib.rs by `bun run worker`
		entrypoint: "./build/index.js",
		observability: {
			enabled: true,
			redactQueryString: true,
			logs: { enabled: true },
			traces: { enabled: true, headSamplingRate: 0.05 },
			issues: { enabled: true },
		},
		env: {
			ASSETS: bindings.assets(),
			STEAM_API_KEY: bindings.secret(),
		},
	},
});
