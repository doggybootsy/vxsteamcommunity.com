import { cloudflareTest } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vite-plus";

export default defineConfig({
	plugins: [
		cloudflareTest({
			config: true,
			miniflare: { assets: { directory: "test/assets", binding: "ASSETS" } },
		}),
	],
});
