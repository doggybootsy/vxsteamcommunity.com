import { env } from "cloudflare:workers";
import { expect, it, vi } from "vite-plus/test";
import {
	OPEN,
	fetchWorker,
	componentPayload,
	expectHeading,
	groupResponse,
	mockCommunity,
	redPixel,
} from "./worker";

it.each([
	["app/730/discussions/0/42/", "103582791432902485"],
	["groups/test/discussions/0/42/", "103582791432902485"],
	["gid/103582791433666425/discussions/0/42/", "103582791433666425"],
	["discussions/forum/0/42/", "103582791433530667"],
])("shows the author, original post and activity on %s", async (path, steamid) => {
	const requests = mockCommunity({ topicFlags: { sticky: true, locked: true } });
	const payload = componentPayload(await (await fetchWorker("https://example.com/" + path)).text());
	const topic = requests.find((r) => r.pathname.endsWith("/GetTopicDetails/v1/"));
	expect(topic?.searchParams.has("key")).toBe(false);
	expect(JSON.parse(topic?.searchParams.get("input_json") ?? "").steamid).toBe(steamid);
	expect(payload).toContain("[Ven](https://steamcommunity.com/profiles/76561197960265729/)");
	expect(payload).toContain("https://avatars.fastly.steamstatic.com/ven.jpg");
	expect(payload).toContain("> First post");
	expect(payload).toContain("1,234 replies • Pinned • Locked");
	expect(JSON.parse(payload).component.components[0].components[0].content).toContain(
		"<t:1700000000:d>",
	);
	expect(JSON.parse(payload).component.components[2].content).toContain(
		"Latest reply <t:1700000100:R>",
	);
	expect(payload).toContain(OPEN + path);
});

it.each([
	{ publicForum: false },
	{ forumDetails: { clanidowner: 4_009_259 } },
	{ forumDetails: { gidfeature: "17" } },
	{ forumDetails: { forumtype: "Other" } },
	{ topicFlags: { deleted: true } },
	{ topicFlags: { expired: true } },
	{ topicFlags: { merged: true } },
	{ topicFlags: { moved: true } },
])("skips unavailable posts without looking up their authors %j", async (options) => {
	const requests = mockCommunity(options);
	const response = await fetchWorker("https://example.com/app/730/discussions/0/42/");
	expect(response.status).toBe(302);
	expect(requests.some((r) => r.pathname.endsWith("/GetPlayerSummaries/v2/"))).toBe(false);
});

it("keeps a long post below its own heading and leaves room for the latest reply", async () => {
	mockCommunity({ topicFlags: { full_text: "word ".repeat(300) } });
	const html = await (await fetchWorker("https://example.com/app/730/discussions/0/42/")).text();
	const payload = componentPayload(html);
	expectHeading(payload, "Topic", "Discussion in A & B");
	const { components } = JSON.parse(payload).component;
	expect(components[1].content).toMatch(/^> word .+…$/);
	expect(components[1].content.length).toBeLessThanOrEqual(502);
	expect(components[2].content).toContain("Latest reply");
});

it("quotes each paragraph of a discussion without leaking embedded media", async () => {
	mockCommunity({
		topicFlags: {
			full_text:
				"[p]First[/p][p]Second[/p]\n[img]\nhttps://example.com/hidden.png\n[/img]\n**Third**",
		},
	});
	const html = await (await fetchWorker("https://example.com/app/730/discussions/0/42/")).text();
	const payload = componentPayload(html);
	const { components } = JSON.parse(payload).component;
	expect(components[1].content).toBe("> First\n> Second\n> \\*\\*Third\\*\\*");
	expect(html).not.toContain("hidden.png");
});

it("keeps the discussion preview if the author or full post is unavailable", async () => {
	mockCommunity({
		authorLookup: false,
		topicFlags: { full_text: "", textpreview: "Post excerpt" },
	});
	const html = await (await fetchWorker("https://example.com/app/730/discussions/0/42/")).text();
	expect(componentPayload(html)).toContain("Post excerpt");
	expect(html).not.toContain("Ven");
});

it("scopes the discussions and batches author lookups for a game subforum", async () => {
	const requests = mockCommunity({ forumPage });
	const path = "app/730/discussions/17/";
	const payload = componentPayload(await (await fetchWorker("https://example.com/" + path)).text());
	expect(payload).toContain("Troubleshooting • 1,234 topics");
	expect(payload).toContain("https://steamcommunity.com/app/730/discussions/17/42/");
	const post = JSON.parse(payload).component.components[4].components[0].content;
	expect(post).toContain("-# by Ven\n-# 1 reply\n> New map");
	expect(payload).toContain("by Ana");
	const authors = requests.filter((r) => r.pathname.endsWith("/GetPlayerSummaries/v2/"));
	expect(authors).toHaveLength(1);
	expect(authors[0]?.searchParams.get("steamids")).toBe("76561197960265729,76561197960265730");
	expect(payload).toContain(OPEN + path);
});

const forumPage = {
	success: 1,
	total_count: 1234,
	topics_html: ["44", "44", "bad", "41", "42", "43"]
		.map((id) => `<div data-gidforumtopic="${id}">Untrusted title</div>`)
		.join(""),
};

it.each([
	[
		"groups/test/discussions/",
		"A & B",
		"103582791432902485",
		"3381077",
		"0",
		"General Discussions",
	],
	[
		"groups/test/discussions/17/",
		"A & B",
		"103582791432902485",
		"3381077",
		"17",
		"Troubleshooting",
	],
	[
		"gid/103582791433666425/discussions/",
		"Workshop Club",
		"103582791433666425",
		"4145017",
		"0",
		"General Discussions",
	],
	["discussions/forum/0/", "Steam", "103582791433530667", "4009259", "0", "Steam Discussions"],
])(
	"keeps the forum owner and destination on %s",
	async (path, group, steamid, account, forum, label) => {
		const requests = mockCommunity({ forumPage });
		const html = await (await fetchWorker("https://example.com/" + path)).text();
		const payload = componentPayload(html);
		expectHeading(payload, "Discussions", group);
		expect(payload).toContain(label + " • 1,234 topics");
		const base = path.endsWith("discussions/") ? path + "0/" : path;
		expect(payload).toContain(`[Game news](https://steamcommunity.com/${base}42/)`);
		expect(payload).toContain(OPEN + path);
		expect(requests.map((r) => r.pathname)).toContain(`/forum/${account}/General/render/${forum}/`);
		expect(requests.some((r) => r.pathname === "/api/appdetails")).toBe(false);
		const details = requests.find((r) => r.pathname.endsWith("/GetTopicDetails/v1/"));
		expect(details?.searchParams.has("key")).toBe(false);
		expect(JSON.parse(details?.searchParams.get("input_json") ?? "")).toMatchObject({
			steamid,
			forumtype: "General",
			gidfeature: forum,
			gidtopics: ["44", "41", "42"],
		});
	},
);

it("checks forum visibility even when the public listing contains no topic IDs", async () => {
	const requests = mockCommunity({
		forumPage: { success: 1, total_count: 1234, topics_html: "" },
		publicForum: false,
	});
	const html = await (await fetchWorker("https://example.com/discussions/forum/0/")).text();
	const details = requests.find((r) => r.pathname.endsWith("/GetTopicDetails/v1/"));
	expect(JSON.parse(details?.searchParams.get("input_json") ?? "").gidtopics).toEqual([]);
	expect(requests.some((r) => r.pathname.endsWith("/GetPlayerSummaries/v2/"))).toBe(false);
	expect(html).toContain("Discussions for Steam");
	expect(html).not.toMatch(/1,234 topics|Game news|Tips &/);
});

it("shows public topics anonymously when author lookups are unavailable", async () => {
	Object.assign(env, { STEAM_API_KEY: "" });
	const requests = mockCommunity({ forumPage });
	const html = await (await fetchWorker("https://example.com/groups/test/discussions/")).text();
	expect(componentPayload(html)).toContain("Game news");
	expect(requests.every((r) => !r.searchParams.has("key"))).toBe(true);
	expect(requests.some((r) => r.pathname.endsWith("/GetPlayerSummaries/v2/"))).toBe(false);
});

it("shows public discussions in forum order using only verified titles and posts", async () => {
	const requests = mockCommunity({ forumPage });
	const path = "app/730/discussions/";
	const payload = componentPayload(await (await fetchWorker("https://example.com/" + path)).text());
	const forum = requests.find((r) => r.pathname.endsWith("/General/render/0/"));
	expect(forum?.searchParams.get("count")).toBe("3");
	const details = requests.filter((r) => r.pathname.endsWith("/GetTopicDetails/v1/"));
	expect(details).toHaveLength(1);
	expect(JSON.parse(details[0]?.searchParams.get("input_json") ?? "")).toMatchObject({
		steamid: "103582791432902485",
		gidfeature: "0",
		gidtopics: ["44", "41", "42"],
		include_preview: true,
	});
	expect(payload).toContain("General Discussions • 1,234 topics");
	expect(payload).toContain(
		"[Tips & tricks](https://steamcommunity.com/app/730/discussions/0/44/)",
	);
	expect(payload.indexOf("Tips & tricks")).toBeLessThan(payload.indexOf("Game news"));
	expect(payload).toContain("New map");
	expect(payload).not.toMatch(/Untrusted title|Deleted topic|Unrequested topic|\[b\]/);
	expect(payload).toContain(OPEN + path);
});

it("omits discussion details when Steam reports a private forum", async () => {
	mockCommunity({ forumPage, publicForum: false });
	const html = await (await fetchWorker("https://example.com/app/730/discussions/")).text();
	expect(html).toContain("Discussions for Counter-Strike 2");
	expect(html).not.toMatch(/1,234 topics|Game news|Tips &/);
});

it.each(["groups/test", "gid/103582791432902485"])(
	"renders group activity and plain text on %s",
	async (path) => {
		vi.stubGlobal("fetch", async (request: Request) => {
			expect(request.url).toBe(`https://steamcommunity.com/${path}/memberslistxml/?xml=1`);
			return new Response(
				groupResponse
					.replace(
						"</groupDetails>",
						`
			<membersInChat>7</membersInChat>
			<membersOnline>950</membersOnline>
			<membersInGame>105</membersInGame>
			<summary><![CDATA[<b>Join us</b><br><a href="https://invalid.example/">for games</a><script>script content</script>]]></summary>
			</groupDetails>`,
					)
					.replace(
						"</memberList>",
						"<members><steamID64>123456789</steamID64></members></memberList>",
					),
			);
		});
		const html = await (await fetchWorker("https://example.com/" + path + "/")).text();
		const payload = componentPayload(html);
		expect(payload).toContain("1,234 members • 950 online • 105 in game • 7 in chat");
		expect(payload).toContain("Join us for games");
		expect(payload).toContain("Public group");
		expect(payload).not.toMatch(/123456789|invalid.example|script content/);
	},
);

const eventBody = {
	gid: "42",
	clanid: "3381077",
	headline: "Latest &amp; greatest",
	posttime: 1_700_000_000,
	updatetime: 1_700_000_030,
	body: String.raw`[p]\[ CHANGES ][/p][list][*][p]New [b]map[/b][/p][*]More bots[/list]`,
	commentcount: 12,
	voteupcount: 1600,
	hidden: 0,
	banned: 0,
};

function mockEvent(event: object) {
	const calls: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		calls.push(url);
		switch (url.pathname) {
			case "/ISteamUser/ResolveVanityURL/v1/":
				return Response.json({ response: { success: 1, steamid: "103582791432902485" } });
			case "/events/ajaxgetpartnerevent":
				return Response.json({ success: 1, event });
			case "/api/appdetails":
				return Response.json({ 730: { success: true, data: { name: "Counter-Strike 2" } } });
			case "/images/3381077/news.jpg":
				return redPixel();
			default:
				throw new Error("Unexpected request " + url.pathname);
		}
	});
	return calls;
}

it.each([
	["groups/test", "2"],
	["gid/103582791432902485", null],
	["games/CSGO", "3"],
	["games/730", null],
	["ogg/730", null],
])("renders a localized banner, dates and formatted patch notes on %s", async (owner, type) => {
	const calls = mockEvent({
		appid: 730,
		published: 1,
		hidden: 0,
		announcement_body: eventBody,
		jsondata: JSON.stringify({
			localized_title_image: ["../bad.jpg"],
			localized_capsule_image: ["news.jpg"],
		}),
	});
	const path = owner + "/announcements/detail/42";
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const query = calls.find((url) => url.pathname === "/events/ajaxgetpartnerevent")?.searchParams;
	expect(query?.get("announcement_gid")).toBe("42");
	const group = type || owner.startsWith("gid/");
	expect(query?.get("clan_accountid")).toBe(group ? "3381077" : null);
	expect(query?.get("appid")).toBe(group ? null : "730");
	expect(query?.has("key")).toBe(false);
	if (type) {
		expect(calls[0].searchParams.get("url_type")).toBe(type);
	}
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[0].content).toContain("Latest & greatest");
	expect(components[0].content).toContain("<t:1700000000:D>");
	expect(components[1].items[0].media.url).toBe(
		"https://clan.fastly.steamstatic.com/images/3381077/news.jpg",
	);
	expect(components[2].content).toContain("CHANGES");
	expect(components[2].content).toContain("• New map\n• More bots");
	expect(components[3].content).toContain("1,600 upvotes • 12 comments");
	expect(components[3].content).toContain("Updated <t:1700000030:R>");
	expect(html).toContain('property="article:published_time" content="2023-11-14T22:13:20.000Z"');
	expect(html).toContain('name="twitter:card" content="summary_large_image"');
	expect(html).not.toContain("bad.jpg");
});

it.each([
	{ hidden: 1 },
	{ published: 0 },
	{ appid: 440 },
	{ announcement_body: { ...eventBody, gid: "43" } },
	{ announcement_body: { ...eventBody, banned: 1 } },
])("omits hidden or mismatched events", async (fields) => {
	mockEvent({ announcement_body: eventBody, ...fields });
	const response = await fetchWorker("https://example.com/ogg/730/announcements/detail/42");
	expect(response.status).toBe(302);
});

it.each([
	["groups/test", "groups/test", "groups/test"],
	["gid/103582791432902485", "gid/103582791432902485", "groups/test"],
	["games/CSGO", "games/CSGO", "games/CSGO"],
	["games/730", "ogg/730", "games/CSGO"],
	["ogg/730", "ogg/730", "games/CSGO"],
])("links only announcements for the requested feed on %s", async (owner, source, canonical) => {
	const path = owner + "/announcements/";
	const slug = canonical.split("/")[1];
	const url = "https://steamcommunity.com/" + canonical + "/announcements/detail/";
	const feed = `<?xml version="1.0" encoding="UTF-8"?>
	<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom"><channel>
		<atom:link href="https://steamcommunity.com/${canonical}" rel="self"/>
		<title>Updates &amp; More RSS Feed</title>
		<link>https://steamcommunity.com/${canonical}</link>
		<item><title>Wrong feed</title><link>https://steamcommunity.com/groups/other/announcements/detail/31</link></item>
		<item><title>Wrong host</title><link>https://invalid.example/${canonical}/announcements/detail/42</link></item>
		<item><title>Release &amp; bug fixes</title><link>${url}42</link>
			<pubDate>Fri, 18 Dec 2026 19:14:42 +0000</pubDate>
			<description><![CDATA[<p>New <b>level</b></p><style>bogus</style><script>script text</script>]]></description>
		</item>
		<item><title>Duplicate</title><link>${url}42</link></item>
		<item><title>Changes</title><link>${url}43</link></item>
		<item><title>Summer</title><link>${url}44</link></item>
		<item><title>Older</title><link>${url}45</link></item>
	</channel></rss>`;
	vi.stubGlobal("fetch", async (request: Request) => {
		expect(request.headers.has("cookie")).toBe(false);
		const base = "https://steamcommunity.com/" + source;
		if (request.url === base + "/memberslistxml/?xml=1") {
			return new Response(
				groupResponse.replace("</groupDetails>", `<groupURL>${slug}</groupURL></groupDetails>`),
			);
		}
		expect(request.url).toBe(base + "/rss/?l=english");
		return new Response(feed);
	});
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const payload = componentPayload(html);
	expectHeading(payload, "Announcements", "Updates & More");
	expect(payload).toContain(`[Release & bug fixes](${url}42)`);
	expect(payload).toContain("18 Dec 2026");
	expect(payload).toContain("New level");
	expect(payload).toContain(`[Summer](${url}44)`);
	expect(payload).toContain(OPEN + path);
	expect(html).not.toMatch(/Wrong feed|Wrong host|Duplicate|Older|bogus|script text/);
});

it("rejects a group feed without matching announcements", async () => {
	vi.stubGlobal(
		"fetch",
		async () =>
			new Response(
				"<rss><channel><title>Unavailable</title><item><title>Unrelated</title>" +
					"<link>https://steamcommunity.com/groups/another/announcements/detail/42</link></item></channel></rss>",
			),
	);
	const response = await fetchWorker("https://example.com/groups/test/announcements/");
	expect(response.status).toBe(302);
	expect(response.headers.get("location")).toBe(
		"https://steamcommunity.com/groups/test/announcements/",
	);
});
