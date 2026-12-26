import { expect, it, vi } from "vite-plus/test";
import { OPEN, fetchWorker, componentPayload, expectHeading, mockCommunity } from "./worker";

it("shows game hub metadata, the current player count and the overall rating", async () => {
	const requests = mockCommunity();
	const html = await (await fetchWorker("https://example.com/app/730/")).text();
	const players = requests.find((r) => r.pathname.endsWith("/GetNumberOfCurrentPlayers/v1/"));
	expect(players?.search).toBe("?appid=730");
	const reviews = requests.find((r) => r.pathname.endsWith("/GetAppReviews/v1/"));
	expect(JSON.parse(reviews?.searchParams.get("input_json") ?? "").num_per_page).toBe(1);
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[0].content).toContain("Valve • Aug 21, 2012");
	expect(components[1].items[0].media.url).toBe("https://shared.fastly.steamstatic.com/red.png");
	expect(components[2].content).toContain("1,234,567 playing now");
	expect(components[2].content).toContain("1 achievement");
	expect(components[2].content).toContain("Very Positive • 83% positive across 1,000 reviews");
	expect(components[3].content).toBe("A & B");
});

it("uses the game image color in JSON mode and preserves Steam query encoding", async () => {
	const requests = mockCommunity();
	const page = "http://localhost:5173/app/730/?q=a%20b&tint=amber&format=json&yt%62g=100";
	const response = await fetchWorker(page);
	const payload = await response.text();
	expect(JSON.parse(payload).component.accent_color).toBe(0xff_70_75);
	expect(payload).toContain("/open/app/730/?q=a%20b");
	expect(payload).not.toMatch(/tint=|yt%62g=|ytbg=|format=json/);
	expect(requests.some((request) => request.searchParams.has("tint"))).toBe(false);
});

it("keeps the hub description when optional game stats are unavailable", async () => {
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		if (url.pathname === "/api/appdetails") {
			return Response.json({
				730: {
					success: true,
					data: {
						name: "New game",
						short_description: "Preview",
						release_date: { coming_soon: true, date: "" },
					},
				},
			});
		}
		return new Response(null, { status: 429 });
	});
	const html = await (await fetchWorker("https://example.com/app/730/")).text();
	const payload = componentPayload(html);
	expect(payload).toContain("Coming soon");
	expect(payload).toContain("Preview");
	expect(payload).not.toMatch(/playing now|achievement|positive/);
});

it.each(["achievements/730/", "stats/730/achievements/"])(
	"shows the three rarest visible achievements on %s",
	async (path) => {
		const requests = mockCommunity({
			achievements: [
				{ localized_name: "Common", player_percent_unlocked: "80" },
				{ localized_name: "Secret", hidden: true, player_percent_unlocked: "0.1" },
				{ localized_name: "Retired", archived: true, player_percent_unlocked: "0.2" },
				{ localized_name: "First win", player_percent_unlocked: "10" },
				{ localized_name: "Unknown", player_percent_unlocked: "-1" },
				{
					localized_name: "Last stand",
					localized_desc: "Defend &amp; win",
					player_percent_unlocked: "1.20",
					icon: "abc.jpg",
				},
				{
					localized_name: "Sharpshooter",
					player_percent_unlocked: "3",
					icon: "https://example.com/tracker.jpg",
				},
			],
		});
		const html = await (await fetchWorker("https://example.com/" + path)).text();
		const url = requests.find((r) => r.pathname.endsWith("/GetGameAchievements/v1/"));
		expect(JSON.parse(url?.searchParams.get("input_json") ?? "")).toEqual({
			appid: 730,
			language: "english",
		});
		const { components } = JSON.parse(componentPayload(html)).component;
		expect(components[0].components[0].content).toContain("6 achievements");
		expect(components[2].accessory.media.url).toBe(
			"https://shared.fastly.steamstatic.com/community_assets/images/apps/730/abc.jpg",
		);
		expect(components[2].components[0].content).toBe(
			"**Last stand**\n-# 1.2% of players\nDefend & win",
		);
		expect(components[4].content).toContain("Sharpshooter");
		expect(components[6].content).toContain("First win");
		expect(html).not.toMatch(/Secret|Retired|tracker\.jpg|Unknown|\*\*Common/);
		expect(componentPayload(html)).toContain(OPEN + path);
	},
);

it("shows achievement names without inventing unlock rates", async () => {
	mockCommunity({ achievements: [{ localized_name: "New arrival" }] });
	const payload = componentPayload(
		await (await fetchWorker("https://example.com/achievements/730")).text(),
	);
	expect(payload).toContain("1 achievement");
	expect(payload).toContain("New arrival");
	expect(payload).not.toMatch(/Rarest|% of players/);
});

it("keeps game information when Steam has no achievement data", async () => {
	mockCommunity();
	const html = await (await fetchWorker("https://example.com/achievements/730")).text();
	expect(html).toContain("Achievements for Counter-Strike 2");
	expect(html).toContain("A &amp; B");
});

it("uses global achievements when only the store is unavailable", async () => {
	vi.stubGlobal("fetch", async (request: Request) => {
		if (request.url.includes("/GetGameAchievements/")) {
			return Response.json({ response: { achievements: [{ localized_name: "First steps" }] } });
		}
		return new Response(null, { status: 429 });
	});
	const payload = componentPayload(
		await (await fetchWorker("https://example.com/achievements/730/")).text(),
	);
	expectHeading(payload, "Achievements", "App 730");
	expect(payload).toContain("First steps");
});

const playerStats = {
	steamID: "765",
	gameName: "Counter-Strike 2",
	success: true,
	achievements: [
		{ apiname: "FIRST", achieved: 1, unlocktime: 1_700_000_000 },
		{ apiname: "SECOND", achieved: 1, unlocktime: 1_701_000_000 },
		{ apiname: "HIDDEN", achieved: 1, unlocktime: 1_702_000_000 },
		{ apiname: "LOCKED", achieved: 0, unlocktime: 0 },
		{ apiname: "ARCHIVED", achieved: 1, unlocktime: 1_703_000_000 },
		{ apiname: "NO_METADATA", achieved: 1, unlocktime: 1_704_000_000, name: "Spoiler" },
	],
};

const gameAchievements = [
	{ internal_name: "FIRST", localized_name: "First steps", player_percent_unlocked: "42.5" },
	{ internal_name: "SECOND", localized_name: "Still going", icon: "second.png" },
	{ internal_name: "HIDDEN", localized_name: "Secret", hidden: true, icon: "secret.png" },
	{ internal_name: "LOCKED", localized_name: "Unfinished" },
	{ internal_name: "ARCHIVED", localized_name: "Retired", archived: true },
];

it.each(["profiles/765", "id/Vendicated"])(
	"shows only recent verified unlocks for %s",
	async (user) => {
		const calls = mockCommunity({ playerStats, achievements: gameAchievements });
		const path = user + "/stats/730/?tab=achievements";
		const html = await (await fetchWorker("https://example.com/" + path)).text();
		const request = calls.find((url) => url.pathname.includes("GetPlayerAchievements"));
		expect(request?.searchParams.get("steamid")).toBe("765");
		expect(request?.searchParams.get("appid")).toBe("730");
		expect(request?.searchParams.get("l")).toBe("english");
		const payload = componentPayload(html);
		expectHeading(
			payload,
			"Ven’s Achievements for Counter-Strike 2",
			"3 of 4 achievements unlocked",
		);
		expect(payload).toContain("42.5% of players");
		expect(payload).toContain("/730/second.png");
		expect(payload.indexOf("Still going")).toBeLessThan(payload.indexOf("First steps"));
		expect(JSON.parse(payload).component.components[2].components[0].content).toContain(
			"Unlocked <t:1701000000:d>",
		);
		expect(payload).toContain(OPEN + path);
		expect(html).not.toMatch(
			/Secret|secret.png|Retired|Unfinished|Spoiler|1702000000|1703000000|1704000000/,
		);
	},
);

it.each([
	{ visibility: 1, playerStats },
	{ visibility: 3, playerStats: { ...playerStats, success: false } },
	{ visibility: 3, playerStats: { ...playerStats, steamID: "987" } },
])("skips unverified player progress and public achievement numbers", async (options) => {
	const calls = mockCommunity({ ...options, achievements: gameAchievements });
	const html = await (
		await fetchWorker("https://example.com/profiles/765/stats/730/?tab=achievements")
	).text();
	expect(calls.some((url) => url.pathname.includes("GetGameAchievements"))).toBe(false);
	if (options.visibility === 1) {
		expect(calls).toHaveLength(1);
	}
	expect(html).not.toMatch(/First steps|Still going|of 4 achievements|Rare|Unlocked/);
});

it.each([
	["app/730/", "1,234,567 playing now"],
	["app/730/reviews/", "Very Positive"],
	["profiles/765/recommended/730/", "Good game"],
])("retains scoped data when the Store rate-limits %s", async (path, expected) => {
	mockCommunity({
		storeStatus: 429,
		recommendations: [
			{ steamid: "765", appid: 730, is_public: true, voted_up: true, review: "Good game" },
		],
	});
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	const payload = componentPayload(html);
	expect(payload).toContain("App 730");
	expect(payload).toContain(expected);
	expect(payload).toContain(OPEN + path);
});

it("distinguishes a game with zero reviews from missing review data", async () => {
	vi.stubGlobal("fetch", async (req: Request) => {
		if (req.url.includes("/api/appdetails")) {
			return Response.json({ 730: { success: true, data: { name: "Game" } } });
		}
		return Response.json({
			response: {
				reviews: [],
				query_summary: {
					total_reviews: 0,
					total_positive: 0,
					review_score_desc: "No user reviews",
				},
			},
		});
	});
	const html = await (await fetchWorker("https://example.com/app/730/reviews/")).text();
	expect(componentPayload(html)).toContain("No reviews yet");
	expect(html).not.toMatch(/NaN|% positive/);
});
