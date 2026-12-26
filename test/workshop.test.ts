import { expect, it, vi } from "vite-plus/test";
import { OPEN, fetchWorker, componentPayload, expectHeading, mockCommunity } from "./worker";

const publishedFile = {
	result: 1,
	publishedfileid: "123",
	creator: "765",
	title: "The first map",
	visibility: 0,
	app_name: "Counter-Strike 2",
	consumer_appid: 730,
};

it.each([
	["workshop/", 0, 0, "Steam Workshop"],
	["workshop/browse/?appid=730", 730, 0, "Workshop for Counter-Strike 2"],
	["app/730/workshop/", 730, 0, "Workshop for Counter-Strike 2"],
	["app/730/images/", 730, 2, "Artwork for Counter-Strike 2"],
	["app/730/videos/", 730, 3, "Videos for Counter-Strike 2"],
	["app/730/screenshots/", 730, 4, "Screenshots for Counter-Strike 2"],
	["app/730/guides/", 730, 10, "Guides for Counter-Strike 2"],
])("previews trending public creations on %s", async (path, appid, filetype, title) => {
	const image = "https://images.steamusercontent.com/ugc/123/preview/";
	const requests = mockCommunity({
		files: [
			{
				...publishedFile,
				title: filetype === 4 ? "" : "First &amp; second",
				preview_url: image,
				subscriptions: 1200,
				views: 2500,
			},
			{ ...publishedFile, visibility: 1, title: "Friends only" },
			{ ...publishedFile, banned: true, title: "Removed" },
		],
	});
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const request = requests.find((r) => r.pathname.endsWith("/QueryFiles/v1/"));
	expect(JSON.parse(request?.searchParams.get("input_json") ?? "")).toMatchObject({
		appid,
		filetype,
		query_type: 3,
		days: 7,
		numperpage: 3,
		return_details: true,
	});
	expect(html).toContain(`<meta property="og:title" content="${title}">`);
	const payload = componentPayload(html);
	expect(payload).toContain("Trending this week");
	expect(payload).toContain(filetype === 4 ? "[Screenshot]" : "[First & second]");
	expect(payload).toContain("https://steamcommunity.com/sharedfiles/filedetails/?id=123");
	expect(payload).toContain(filetype === 0 ? "1.2K subscribers" : "2.5K views");
	expect(payload).toContain(filetype === 2 || filetype === 4 ? image + "?imw=256&imh=256" : image);
	expect(payload).toContain(OPEN + path);
	expect(html).not.toMatch(/Friends only|Removed/);
	if (!appid) {
		expect(html).toContain(
			'property="og:description" content="Trending this week • First &amp; second"',
		);
		expect(html).toContain(`property="og:image" content="${image}"`);
		expect(payload).toContain("Counter-Strike 2");
		expect(requests).toHaveLength(1);
	}
});

it.each([
	["mostrecent", 1, "Most recent"],
	["toprated", 0, "Top rated"],
	["lastupdated", 21, "Recently updated"],
	["mostsubscribed", 9, "Most subscribed"],
	["trend", 3, "Trending over 30 days"],
])("honors Workshop sorting by %s", async (sort, queryType, heading) => {
	const requests = mockCommunity({ files: [publishedFile] });
	const path = "workshop/browse/?appid=730&browsefilter=" + sort + "&days=30";
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const request = requests.find((r) => r.pathname.endsWith("/QueryFiles/v1/"));
	const params = JSON.parse(request?.searchParams.get("input_json") ?? "");
	expect(params.query_type).toBe(queryType);
	expect(params.days).toBe(sort === "trend" ? 30 : undefined);
	expect(componentPayload(html)).toContain(heading);
});

it("keeps the public Workshop query, collection type, page and tag filters together", async () => {
	const requests = mockCommunity({ files: [publishedFile] });
	const path =
		"workshop/browse/?appid=730&section=collections&searchtext=red+%26+blue&p=2&requiredtags%5B%5D=Maps&excludedtags%5B%5D=Desert";
	const html = await (
		await fetchWorker("https://example.com/" + path + "&tracking=" + "x".repeat(3500))
	).text();
	const request = requests.find((r) => r.pathname.endsWith("/QueryFiles/v1/"));
	expect(JSON.parse(request?.searchParams.get("input_json") ?? "")).toMatchObject({
		appid: 730,
		filetype: 1,
		query_type: 12,
		search_text: "red & blue",
		page: 2,
		numperpage: 30,
		requiredtags: ["Maps"],
		excludedtags: ["Desert"],
	});
	const payload = componentPayload(html);
	expect(payload).toContain("Search for red & blue • Maps • Page 2");
	expectHeading(payload, "Collection", "Counter-Strike 2");
	expect(payload).toContain(OPEN + path);
	expect(payload).not.toContain("tracking");
});

it("keeps scoped Workshop items if the game has been removed from the store", async () => {
	vi.stubGlobal("fetch", async (request: Request) => {
		if (request.url.includes("QueryFiles")) {
			return Response.json({ response: { total: 1, publishedfiledetails: [publishedFile] } });
		}
		return new Response(null, { status: 429 });
	});
	const html = await (await fetchWorker("https://example.com/app/730/workshop/")).text();
	expectHeading(componentPayload(html), "Workshop", "Counter-Strike 2");
	expect(componentPayload(html)).toContain("The first map");
});

it("keeps the game preview when no public submissions match the app", async () => {
	mockCommunity({
		files: [
			{ ...publishedFile, consumer_appid: 4000 },
			{ ...publishedFile, visibility: undefined },
			{ ...publishedFile, result: 9 },
		],
	});
	const html = await (await fetchWorker("https://example.com/app/730/workshop/")).text();
	expect(html).toContain('<meta property="og:description" content="A &amp; B">');
	expect(html).not.toMatch(/The first map|Trending this week/);
});

it("keeps Workshop filters and ignores unrelated query fields and anchors", async () => {
	const requests = mockCommunity({ files: [publishedFile] });
	const path =
		"id//Vendicated///myworkshopfiles//?tracking=x&section=guides&appid=730&p=2&foo=bar#123";
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const api = requests.find((request) => request.pathname.endsWith("/GetUserFiles/v1/"));
	expect(JSON.parse(api?.searchParams.get("input_json") ?? "")).toMatchObject({
		appid: 730,
		filetype: 10,
		page: 2,
	});
	expect(componentPayload(html)).toContain("The first map");
	expect(html).toContain(
		"https://steamcommunity.com/id/Vendicated/myworkshopfiles/?tracking=x&amp;section=guides",
	);
});

it("shows public change notes for the requested file and page", async () => {
	const path = "sharedfiles/filedetails/changelog/123";
	const notes = [1, 2, 3, 4]
		.map(
			(i) => `
		<div class="detailBox workshopAnnouncement changeLogCtn">
			<div class="changelog author">by <a>Alice &amp; Bob</a></div>
			<p id="170000000${i}">Update ${i} <b>fixed</b> <br>issue
				<span hidden>draft</span><span style="display: none">hidden text</span>
				<script>private()</script></p>
			<div class="commentsLink changeLog">Discuss this update</div>
		</div>`,
		)
		.join("");
	vi.stubGlobal("fetch", async (request: Request) => {
		expect(request.url).toBe("https://steamcommunity.com/" + path + "?l=english&p=2");
		return new Response(`
			<div class="workshopItemTitle">Cool &amp; new</div>
			<div class="sharedfiles_tabs_ctn"><a class="sectionTab active changelog"
				href="https://steamcommunity.com/${path}">Change Notes</a></div>
			<div class="workshopBrowsePagingInfo">Showing 11-20 of 1,234 entries</div>
			<div id="profileBlock">${notes}</div>`);
	});
	const html = await (
		await fetchWorker("https://example.com/" + path + "?p=2&tracking=demo")
	).text();
	const payload = componentPayload(html);
	expectHeading(payload, "Change notes", "Cool & new");
	expect(payload).toContain("1,234 updates • Page 2");
	expect(payload).toContain("Alice & Bob");
	expect(payload).toContain("Update 3 fixed issue");
	expect(payload).toContain(OPEN + path + "?p=2&tracking=demo");
	expect(JSON.parse(payload).component.components[2].content).toContain("<t:1700000001:f>");
	expect(payload).not.toMatch(/Update 4|private|draft|hidden text|Discuss this/);
});

it("redirects missing or unrelated changelogs without copying the page title", async () => {
	vi.stubGlobal(
		"fetch",
		async () =>
			new Response(`<div class="workshopItemTitle">Unrelated item</div>
		<div class="sharedfiles_tabs_ctn"><a class="sectionTab active changelog"
		href="https://steamcommunity.com/sharedfiles/filedetails/changelog/456">Other file</a></div>`),
	);
	const response = await fetchWorker("https://example.com/sharedfiles/filedetails/changelog/123");
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(
		"https://steamcommunity.com/sharedfiles/filedetails/changelog/123",
	);
});

it.each([
	["id/Vendicated/myworkshopfiles", 0, 0, "Workshop"],
	["profiles/765/myworkshopfiles/?appid=730", 730, 0, "Workshop for Counter-Strike 2"],
	[
		"profiles/765/myworkshopfiles/?section=guides&appid=730",
		730,
		10,
		"Guides for Counter-Strike 2",
	],
	["id/Vendicated/myworkshopfiles/?section=collections", 0, 1, "Collection"],
	["id/Vendicated/images/", 0, 2, "Artwork"],
	["profiles/765/videos/", 0, 3, "Videos"],
	["profiles/765/screenshots/", 0, 4, "Screenshots"],
])("links public submissions on %s", async (path, appid, filetype, section) => {
	const requests = mockCommunity({ files: [publishedFile] });
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const url = requests.find((r) => r.pathname.endsWith("/GetUserFiles/v1/"));
	expect(JSON.parse(url?.searchParams.get("input_json") ?? "")).toMatchObject({
		steamid: "765",
		appid,
		filetype,
		numperpage: 3,
		type: "myfiles",
	});
	expect(html).toContain(`<meta property="og:title" content="Ven’s ${section}">`);
	const payload = componentPayload(html);
	expectHeading(payload, `Ven’s ${section}`, "1 public item");
	expect(payload).toContain(
		"[The first map](https://steamcommunity.com/sharedfiles/filedetails/?id=123)",
	);
	expect(payload).toContain(OPEN + path);
});

it("renders artwork and stats beside each Workshop item, with a text fallback", async () => {
	const image = "https://images.steamusercontent.com/ugc/123/preview/";
	mockCommunity({
		files: [
			{
				...publishedFile,
				preview_url: image,
				subscriptions: 2400,
				favorited: 70,
				time_updated: 1_700_000_000,
			},
			{
				...publishedFile,
				publishedfileid: "456",
				title: "Another map",
				preview_url: "https://example.com/tracker.png",
			},
		],
	});
	const html = await (
		await fetchWorker("https://example.com/id/Vendicated/myworkshopfiles/")
	).text();
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[2].accessory.media.url).toBe(image);
	const text = components[2].components[0].content;
	expect(text).toContain("2.4K subscribers");
	expect(text).toContain("70 favorites");
	expect(text).toContain("Updated <t:1700000000:R>");
	expect(components[4].content).toContain("Another map");
	expect(html).not.toContain("tracker.png");
});

it("does not link private, banned or unrelated uploads", async () => {
	mockCommunity({
		files: [
			{ ...publishedFile, visibility: 1 },
			{ ...publishedFile, banned: true },
			{ ...publishedFile, creator: "999" },
		],
	});
	const html = await (
		await fetchWorker("https://example.com/id/Vendicated/myworkshopfiles/")
	).text();
	expect(html).not.toContain("The first map");
	expect(html).not.toContain("3 public items");
});

it("does not request a private profile's files", async () => {
	const requests = mockCommunity({ visibility: 1, files: [publishedFile] });
	const html = await (
		await fetchWorker("https://example.com/profiles/765/myworkshopfiles/")
	).text();
	expect(requests).toHaveLength(1);
	expect(html).toContain("Private profile");
	expect(html).not.toContain("The first map");
});
