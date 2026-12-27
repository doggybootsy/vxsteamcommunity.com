import { expect, it } from "vite-plus/test";
import {
	componentPayload,
	expectHeading,
	fetchWorker,
	mockProfile,
	preview,
	profile,
} from "./worker";

const origin = "https://example.com";

async function documentAt(path: string, status = 200) {
	const response = await fetchWorker(origin + path);
	expect(response.status).toBe(status);
	expect(response.headers.get("content-type")).toMatch(/^text\/html\b/);
	const html = await response.text();

	// Check the response bytes before a browser merges duplicate document tags.
	expect(html.match(/<!doctype html>/gi)).toHaveLength(1);
	const tags = html.matchAll(/<(\/?(?:html|head|title|body|main))(?=[\s>])/gi);
	expect(Array.from(tags, ([, tag]) => tag.toLowerCase())).toEqual([
		"html",
		"head",
		"title",
		"/title",
		"/head",
		"body",
		"main",
		"/main",
		"/body",
		"/html",
	]);
	const colors = html.match(/<meta\b[^>]*name="theme-color"[^>]*>/gi);
	expect(colors).toHaveLength(1);
	expect(colors?.[0]).toMatch(/content="#[a-f\d]{6}"/i);
	const footer = html.match(/<footer>([\s\S]*?)<\/footer>/i)?.[1] ?? "";
	const links = Array.from(footer.matchAll(/<a\s[^>]*href="([^"]+)"/gi), ([, href]) => href);
	expect(links).toEqual(
		expect.arrayContaining([
			"https://github.com/doggybootsy/vxsteamcommunity.com",
			"https://github.com/sponsors/doggybootsy",
			"/privacy",
		]),
	);
	return html;
}

it.each([
	["/", 200],
	["/privacy", 200],
	["/privacy/2026-23-12", 200],
	["/open/unsupported", 404],
	["/@/unknown", 404],
	["/privacy/1999-01-01", 503],
] as const)("serves one script-free HTML document at %s", async (path, status) => {
	const html = await documentAt(path, status);
	expect(html).not.toMatch(/<script\b|http-equiv="refresh"|discord:component-embed|\{\{\w+\}\}/i);
	if (status >= 400) {
		expect(html).toContain(`Error ${status}`);
		expect(html).toContain('name="robots" content="noindex"');
	}
});

it("keeps the privacy policy restrictions on archived pages", async () => {
	const response = await fetchWorker(origin + "/privacy/2026-23-12");
	expect(response.headers.get("content-security-policy")).toContain("default-src 'none'");
	expect(response.headers.get("cache-control")).toBe("no-store");
	expect(await response.text()).toContain("Created at December 23, 2026");
});

it("keeps the launch script separate from embeds and preserves literal URL values", async () => {
	const html = await documentAt("/open/app/730/?tag={{tint}}&via={{title}}");
	const destination = "https://steamcommunity.com/app/730/?tag={{tint}}&amp;via={{title}}";
	expect(html).toContain(`href="steam://openurl/${destination}"`);
	expect(html).toContain(`href="${destination}"`);
	expect(html.match(/<script\b/gi)).toHaveLength(1);
	expect(html).not.toMatch(/discord:component-embed|http-equiv="refresh"/i);
});

it("treats template markers in Steam names and redirect URLs as literal data", async () => {
	const markers = "{{title}} {{content}} {{tint}} {{meta}} {{payload}}";
	const name = `${markers} </title><script>demo</script> & "Co"`;
	const escaped = `${markers} &lt;/title&gt;&lt;script&gt;demo&lt;/script&gt; &amp; &quot;Co&quot;`;
	mockProfile({ personaname: name, profileurl: profile, communityvisibilitystate: 1 });
	const path = "/profiles/765/?via={{payload}}&ref={{content}}";
	const html = await documentAt(path);
	expect(html).toContain(`<title>${escaped}</title>`);
	expect(html).toContain(`property="og:title" content="${escaped}"`);
	const destination =
		"https://steamcommunity.com/profiles/765/?via={{payload}}&amp;ref={{content}}";
	expect(html).toContain(`content="0; url=${destination}"`);
	expect(html).toContain(`href="${destination}"`);

	expect(html.match(/<script\b/gi)).toHaveLength(1);
	const payload = componentPayload(html);
	expect(payload).not.toContain("<");
	expectHeading(payload, `[${name}](https://steamcommunity.com/profiles/765/)`, "Private profile");
	const json = await fetchWorker(origin + path + "&format=json");
	expect(await json.text()).toBe(payload);
});

it("keeps JSON preview errors separate from browser error pages", async () => {
	mockProfile(null);
	const response = await fetchWorker(preview + "?format=json");
	expect(response.status).toBe(404);
	expect(response.headers.get("content-type")).toMatch(/^application\/json\b/);
	expect(await response.json()).toEqual({ message: "Preview unavailable" });
});
