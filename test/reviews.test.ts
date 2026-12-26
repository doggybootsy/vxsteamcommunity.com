import { expect, it } from "vite-plus/test";
import { OPEN, fetchWorker, componentPayload, expectHeading, mockCommunity } from "./worker";

it("keeps the game, overall score and a single recent review distinct without a rating label", async () => {
	mockCommunity({
		reviewRating: "",
		reviewers: [{ author: { steamid: "1" }, review: "Good", voted_up: true }],
	});
	const html = await (await fetchWorker("https://example.com/app/730/reviews/")).text();
	const payload = componentPayload(html);
	expectHeading(payload, "Reviews", "Counter-Strike 2");
	expect(payload).toContain("### Overall");
	expect(payload).toContain("Latest review • **100%** positive");
});

it("separates the full game rating from the sample of latest reviews", async () => {
	mockCommunity({
		reviewers: [true, false].map((voted_up, i) => ({
			author: { steamid: String(i + 1) },
			review: "unquoted",
			voted_up,
		})),
	});
	const html = await (await fetchWorker("https://example.com/app/730/reviews/")).text();
	const { components } = JSON.parse(componentPayload(html)).component;
	expect(components[1].items[0].media.url).toBe("https://shared.fastly.steamstatic.com/red.png");
	expect(components[2].content).toContain("### Very Positive");
	expect(components[2].content).toContain("**83%** positive across **1,000** reviews");
	expect(components[4].content).toContain("Latest 2 reviews • **50%** positive");
	expect(html).not.toContain("unquoted");
});

it("matches only the requested review author and strips BBCode", async () => {
	const requests = mockCommunity({
		reviewers: [
			{ author: { steamid: "999" }, review: "wrong author", voted_up: true },
			{
				author: { steamid: "765", playtime_at_review: 65 },
				review: "[b]Try again[/b]",
				voted_up: false,
				votes_up: 15,
			},
		],
	});
	const html = await (
		await fetchWorker("https://example.com/profiles/765/recommended/730/")
	).text();
	const url = requests.find((r) => r.pathname.endsWith("/GetAppReviews/v1/"));
	expect(JSON.parse(url?.searchParams.get("input_json") ?? "")).toMatchObject({
		appid: 730,
		num_per_page: 100,
		languages: ["all"],
	});
	expect(html).toContain("Not recommended • 1h 5m at review time • 15 found helpful");
	const payload = componentPayload(html);
	expectHeading(payload, "Counter-Strike 2", "Review by Ven");
	expect(JSON.parse(payload).component.components[1].content).toBe("> Try again");
	expect(html).not.toMatch(/wrong author|\[b\]/);
});

const publicRecommendation = {
	steamid: "765",
	appid: 730,
	is_public: true,
	voted_up: true,
	review: "[b]Play it[/b]",
};

it.each(["profiles/765/reviews/", "id/Vendicated/recommended/"])(
	"shows only active featured reviews on %s",
	async (path) => {
		const requests = mockCommunity({
			showcases: [
				{ customization_type: 10, active: false, slots: [{ appid: 5 }] },
				{ customization_type: 6, active: true, slots: [{ appid: 7 }] },
				{ customization_type: 10, active: true, slots: [{ appid: 730 }, { appid: 730 }] },
			],
			recommendations: [publicRecommendation],
		});
		const html = await (await fetchWorker("https://example.com/" + path)).text();
		const query = requests.find((r) => r.pathname.endsWith("/GetIndividualRecommendations/v1/"));
		expect(JSON.parse(query?.searchParams.get("input_json") ?? "")).toEqual({
			requests: [{ steamid: "765", appid: 730 }],
		});
		expect(requests.some((r) => r.pathname.includes("GetRecentlyPlayedGames"))).toBe(false);
		const payload = componentPayload(html);
		expectHeading(payload, "Ven’s Reviews", "Featured review");
		expect(payload).toContain(
			"[Counter-Strike 2](https://steamcommunity.com/profiles/765/recommended/730/)",
		);
		expect(payload).toContain("Play it");
		expect(payload).not.toContain("[b]");
		expect(payload).toContain(OPEN + path);
	},
);

it("batches a bounded sample of recently played games and filters hidden or unrelated reviews", async () => {
	const requests = mockCommunity({
		recentGames: Array.from({ length: 12 }, (_, i) => ({ appid: i + 1, name: "Game " + (i + 1) })),
		recommendations: [
			{ ...publicRecommendation, appid: 1, is_public: false, review: "private text" },
			{ ...publicRecommendation, appid: 2, moderator_hidden: true, review: "hidden text" },
			{ ...publicRecommendation, appid: 3, deleted: true, review: "deleted text" },
			{ ...publicRecommendation, appid: 4, steamid: "99", review: "unrelated text" },
			{ ...publicRecommendation, appid: 5, voted_up: false, review: "Needs work" },
			{ ...publicRecommendation, appid: 11, review: "outside sample" },
		],
	});
	const html = await (await fetchWorker("https://example.com/profiles/765/reviews/")).text();
	const queries = requests.filter((r) => r.pathname.endsWith("/GetIndividualRecommendations/v1/"));
	expect(queries).toHaveLength(1);
	expect(JSON.parse(queries[0].searchParams.get("input_json") ?? "").requests).toHaveLength(10);
	const payload = componentPayload(html);
	expect(payload).toContain("Recently played games");
	expect(payload).toContain("[Game 5](https://steamcommunity.com/profiles/765/recommended/5/)");
	expect(payload).toContain("Not recommended");
	expect(payload).toContain("Needs work");
	expect(html).not.toMatch(/private text|hidden text|deleted text|unrelated text|outside sample/);
});

it.each([true, false])(
	"respects individual review visibility (%s) before scanning the review feed",
	async (visible) => {
		const requests = mockCommunity({
			recommendations: [{ ...publicRecommendation, is_public: visible, playtime_at_review: 60 }],
		});
		const html = await (
			await fetchWorker("https://example.com/profiles/765/recommended/730/")
		).text();
		expect(requests.some((r) => r.pathname.includes("GetAppReviews"))).toBe(false);
		if (visible) {
			expect(html).toContain("Recommended • 1h at review time");
			expect(html).toContain("Play it");
		} else {
			expect(html).toContain("Read the review on Steam");
			expect(html).not.toContain("Play it");
		}
	},
);

it("skips the showcase and activity for private review lists", async () => {
	const requests = mockCommunity({ visibility: 2 });
	const html = await (await fetchWorker("https://example.com/profiles/765/reviews/")).text();
	expect(requests).toHaveLength(1);
	expect(componentPayload(html)).toContain("Private profile");
});

const reviewRow = (owner: string, appid: number, text: string) => `
			<div class="review_box"><div class="review_box_content">
				<a class="game_capsule_ctn" href="https://steamcommunity.com/app/${appid}"></a>
				<div class="rightcol">
					<div class="vote_header"><div class="title">
						<a href="https://steamcommunity.com/${owner}/recommended/730/">Not Recommended</a>
					</div></div>
					<div class="content ">${text}</div>
				</div>
			</div></div>`;

it.each(["id/Vendicated/recommended/", "profiles/765/reviews/"])(
	"uses public review entries and pagination on %s",
	async (path) => {
		const requests = mockCommunity({
			reviewHtml: `<div class="review_list">
				<div class="workshopBrowsePagingInfo">Showing 11-20 of 1,200 entries</div>
				${reviewRow("profiles/987", 730, "Another author")}
				${reviewRow("profiles/765", 440, "Wrong game")}
				${reviewRow("id/Vendicated", 730, "<b>Great</b> &amp; broken<br>after patch<script>bogus</script>")}
				${reviewRow("profiles/765", 730, "Duplicate")}
			</div>`,
		});
		const url = path + "?p=2&tracking=x";
		const html = await (await fetchWorker("https://example.com/" + url)).text();
		expect(
			requests.some(
				(r) => r.href === "https://steamcommunity.com/profiles/765/recommended/?l=english&p=2",
			),
		).toBe(true);
		expect(requests.some((r) => r.pathname.includes("GetRecentlyPlayedGames"))).toBe(false);
		const payload = componentPayload(html);
		expectHeading(payload, "Ven’s Reviews", "1,200 reviews • Page 2");
		expect(payload).toContain(
			"[Counter-Strike 2](https://steamcommunity.com/profiles/765/recommended/730/)",
		);
		expect(payload).toContain("Not recommended");
		expect(payload).toContain("Great & broken after patch");
		expect(payload).toContain(OPEN + url);
		expect(payload).not.toMatch(/Duplicate|Another author|Wrong game|bogus/);
	},
);

it("uses the exact public review page when the recommendation API misses", async () => {
	const requests = mockCommunity({
		reviewHtml: `<div class="review_page_content">
			<a href="https://steamcommunity.com/app/730">Game</a>
			<div class="ratingBar">1,234 people found this review helpful</div>
			<div id="ReviewTitle"><div class="ratingSummary">Recommended</div></div>
			<div class="review_area">
				<div id="ReviewText">Worth <em>replaying</em><br>today</div>
				<textarea id="ReviewEditTextArea">Private draft</textarea>
			</div>
		</div>`,
	});
	const payload = componentPayload(
		await (await fetchWorker("https://example.com/profiles/765/recommended/730/")).text(),
	);
	expect(payload).toContain("Worth replaying today");
	expect(payload).toContain("1,234 found helpful");
	expect(payload).not.toContain("Private draft");
	expect(requests.some((r) => r.pathname.includes("GetAppReviews"))).toBe(false);
});

it("does not replace an unavailable review with an unrelated page or stale game feed", async () => {
	const requests = mockCommunity({
		reviewHtml: '<div class="review_page_content"><div id="ReviewText">Wrong author</div></div>',
		reviewers: [{ author: { steamid: "765" }, review: "Old review", voted_up: true }],
	});
	const html = await (
		await fetchWorker("https://example.com/profiles/765/recommended/730/")
	).text();
	expect(html).not.toMatch(/Wrong author|Old review/);
	expect(requests.some((r) => r.pathname.includes("GetAppReviews"))).toBe(false);
});

it.each([401, 403, 404, 410])(
	"does not revive removed or inaccessible reviews after HTTP %i",
	async (reviewStatus) => {
		const requests = mockCommunity({
			reviewStatus,
			reviewers: [{ author: { steamid: "765" }, review: "Old review", voted_up: true }],
			recentGames: [{ appid: 730, name: "Old game" }],
		});
		for (const suffix of ["", "730/"]) {
			const html = await (
				await fetchWorker("https://example.com/profiles/765/recommended/" + suffix)
			).text();
			expect(html).not.toMatch(/Old review|Old game/);
		}
		expect(
			requests.some((r) =>
				/GetAppReviews|GetProfileCustomization|GetRecentlyPlayedGames/.test(r.pathname),
			),
		).toBe(false);
	},
);

it("reports a public empty review list without substituting recently played titles", async () => {
	const requests = mockCommunity({
		reviewHtml:
			'<div class="review_list"><div class="workshopBrowsePagingInfo">Showing 0-0 of 0 entries</div></div>',
	});
	const html = await (await fetchWorker("https://example.com/profiles/765/reviews/")).text();
	expect(componentPayload(html)).toContain("No public reviews");
	expect(
		requests.some((r) => /GetProfileCustomization|GetRecentlyPlayedGames/.test(r.pathname)),
	).toBe(false);
});

it("rejects a different author's review even when the game link matches", async () => {
	mockCommunity({
		reviewHtml:
			'<span class="profile_small_header_name"><a href="https://steamcommunity.com/profiles/987/">Other author</a></span>' +
			'<div class="review_page_content"><a href="https://steamcommunity.com/app/730">Game</a>' +
			'<div id="ReviewTitle"><div class="ratingSummary">Recommended</div></div>' +
			'<div class="review_area"><div id="ReviewText">Wrong player</div></div></div>',
	});
	const html = await (
		await fetchWorker("https://example.com/profiles/765/recommended/730/")
	).text();
	expect(html).not.toContain("Wrong player");
	expect(html).toContain("Read the review on Steam");
});
