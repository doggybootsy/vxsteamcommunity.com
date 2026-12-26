import { expect, it, vi } from "vite-plus/test";
import {
	OPEN,
	fetchWorker,
	componentPayload,
	expectHeading,
	mockProfile,
	preview,
	profile,
} from "./worker";

it("shows lifetime playtime, ranked library links and a cover mosaic on the games page", async () => {
	const requests = mockProfile(
		{ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 },
		(url) => {
			expect(url.pathname).toBe("/IPlayerService/GetOwnedGames/v1/");
			expect(url.searchParams.get("include_appinfo")).toBe("1");
			expect(url.searchParams.get("include_played_free_games")).toBe("1");
			return Response.json({
				response: {
					game_count: 5,
					games: [
						{ appid: 10, name: "Fourth", playtime_forever: 10 },
						{ appid: 20, name: "Second", playtime_forever: 80 },
						{ appid: 30, name: "First &amp; *best*", playtime_forever: 60_000 },
						{ appid: 40, name: "Third", playtime_forever: 45 },
						{ appid: 50, name: "Unplayed", playtime_forever: 0 },
					],
				},
			});
		},
	);
	const html = await (await fetchWorker(preview + "games/")).text();
	expect(requests).toHaveLength(3);
	expect(html).toContain('property="og:description" content="5 games • 1,002h 15m played"');
	const payload = componentPayload(html);
	expectHeading(payload, "Ven’s Games", "5 games • 1,002h 15m played");
	const { components } = JSON.parse(payload).component;
	expect(components[2].accessory.media.url).toBe("https://example.com/@/covers/30,20,40,10.png");
	expect(components[2].components[0].content).toContain(
		[
			"**Most played**",
			String.raw`[First & \*best\*](https://store.steampowered.com/app/30/) — 1,000h`,
			"[Second](https://store.steampowered.com/app/20/) — 1h 20m",
			"[Third](https://store.steampowered.com/app/40/) — 45m",
		].join("\n"),
	);
	expect(html).not.toMatch(/Fourth|Unplayed/);
	expect(html).toContain(OPEN + "id/Vendicated/games/");
});

it("omits rankings and totals when Steam withholds playtime", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, () =>
		Response.json({
			response: {
				game_count: 2,
				games: [
					{ appid: 20, name: "Zebra", playtime_forever: 60 },
					{ appid: 10, name: "Aardvark" },
				],
			},
		}),
	);
	const html = await (await fetchWorker("https://example.com/profiles/765/games/")).text();
	expect(html).toContain('property="og:description" content="2 games"');
	const payload = componentPayload(html);
	expect(payload).toContain("https://example.com/@/covers/10,20.png");
	expect(payload).not.toMatch(/Most played|1h/);
});

it("uses two-week activity for the recent games tab and deduplicates titles by app", async () => {
	const requests = mockProfile(
		{ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 },
		(url) => {
			expect(url.pathname).toBe("/IPlayerService/GetRecentlyPlayedGames/v1/");
			return Response.json({
				response: {
					games: [
						{ appid: 10, name: "Second", playtime_2weeks: 75, playtime_forever: 6000 },
						{ appid: 20, name: "Duplicate", playtime_2weeks: 10 },
						{ appid: 20, name: "First", playtime_2weeks: 135 },
						{ appid: 30, name: "Unplayed", playtime_2weeks: 0 },
						{ appid: 0, name: "Invalid", playtime_2weeks: 300 },
					],
				},
			});
		},
	);
	const html = await (await fetchWorker(preview + "games/?tab=recent")).text();
	expect(requests).toHaveLength(3);
	expect(html).toContain('property="og:title" content="Ven’s Recent games"');
	expect(html).toContain(
		'property="og:description" content="2 games • 3h 30m in the last two weeks"',
	);
	const payload = componentPayload(html);
	expectHeading(payload, "Ven’s Recent games", "2 games • 3h 30m in the last two weeks");
	expect(payload).toContain("Playtime by game");
	expect(payload).toContain("[First](https://store.steampowered.com/app/20/) — 2h 15m");
	expect(payload).toContain("[Second](https://store.steampowered.com/app/10/) — 1h 15m");
	expect(payload.indexOf("[First]")).toBeLessThan(payload.indexOf("[Second]"));
	expect(payload).not.toMatch(/Duplicate|Unplayed|Invalid|Most played/);
	expect(payload).toContain(OPEN + "id/Vendicated/games/?tab=recent");
});

it.each([true, false])(
	"distinguishes empty recent games from hidden activity (%s)",
	async (empty) => {
		mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, () =>
			Response.json({ response: empty ? { total_count: 0 } : {} }),
		);
		const html = await (
			await fetchWorker("https://example.com/profiles/765/games/?tab=recent")
		).text();
		expect(componentPayload(html).includes("No games played in the last two weeks")).toBe(empty);
	},
);

it("shows public badge totals and progress toward the next Steam level", async () => {
	const requests = mockProfile(
		{ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 },
		(url) => {
			expect(url.pathname).toBe("/IPlayerService/GetBadges/v1/");
			return Response.json({
				response: {
					player_level: 30,
					player_xp: 6100,
					player_xp_needed_to_level_up: 300,
					badges: [{ badgeid: 2 }],
				},
			});
		},
	);
	const html = await (await fetchWorker("https://example.com/profiles/765/badges/")).text();
	expect(requests).toHaveLength(2);
	expect(componentPayload(html)).toContain("Level 30 • 1 badge • 6,100 XP • 300 XP to next level");
});

it("preserves punctuation and escapes Markdown in the owner's name", async () => {
	mockProfile({ personaname: "A :: *B*", profileurl: profile, communityvisibilitystate: 1 });
	const html = await (await fetchWorker(preview + "friends/")).text();
	expect(html).toContain('property="og:title" content="A :: *B*’s Friends"');
	expectHeading(componentPayload(html), String.raw`A :: \*B\*’s Friends`, "Private profile");
});

it("only exposes the friend count on the friends page", async () => {
	mockProfile({ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 }, (url) => {
		expect(url.pathname).toBe("/ISteamUser/GetFriendList/v1/");
		expect(url.searchParams.get("relationship")).toBe("friend");
		return Response.json({ friendslist: { friends: [{ steamid: "hidden-friend" }] } });
	});
	const html = await (await fetchWorker(preview + "friends/")).text();
	expectHeading(componentPayload(html), "Ven’s Friends", "1 friend");
	expect(html).not.toContain("hidden-friend");
});

it.each([
	["friends", "Friends"],
	["games", "Games"],
	["games/?tab=recent", "Recent games"],
	["badges", "Badges"],
	["badges/1/", "Badge"],
	["gamecards/730/?border=1", "Game cards"],
])("skips private %s lookups", async (section, title) => {
	const requests = mockProfile({
		personaname: "Ven",
		profileurl: profile,
		communityvisibilitystate: 1,
	});
	const html = await (await fetchWorker("https://example.com/profiles/765/" + section)).text();
	expect(requests).toHaveLength(1);
	expectHeading(componentPayload(html), "Ven’s " + title, "Private profile");
});

it("summarizes friendship ages without exposing identities or individual timestamps", async () => {
	const now = Math.floor(Date.now() / 1000);
	const oldest = 1_420_070_400;
	const dates = [oldest, now - 730 * 86_400, now - 86_400, 0, now + 86_400];
	const requests = mockProfile(
		{ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 },
		() =>
			Response.json({
				friendslist: {
					friends: dates.map((friend_since, i) => ({ steamid: "friend-id-" + i, friend_since })),
				},
			}),
	);
	const html = await (await fetchWorker("https://example.com/profiles/765/friends/")).text();
	const payload = componentPayload(html);
	expect(requests).toHaveLength(2);
	expectHeading(payload, "Ven’s Friends", "5 friends");
	expect(payload).toContain("Under a year — **1**");
	expect(payload).toContain("1–4 years — **1**");
	expect(payload).toContain("5+ years — **1**");
	expect(payload).toContain("Date unavailable — **2**");
	expect(payload).toContain("Oldest known friendship since 2015");
	expect(html).not.toContain("friend-id-");
	expect(html).not.toContain(String(oldest));
});

function mockEarnedBadges() {
	const requests: Array<URL> = [];
	vi.stubGlobal("fetch", async (request: Request) => {
		const url = new URL(request.url);
		requests.push(url);
		switch (url.pathname) {
			case "/ISteamUser/GetPlayerSummaries/v2/":
				return Response.json({
					response: {
						players: [
							{
								steamid: "765",
								personaname: "Ven",
								profileurl: profile,
								communityvisibilitystate: 3,
							},
						],
					},
				});
			case "/IPlayerService/GetBadges/v1/":
				return Response.json({
					response: {
						badges: [
							{ badgeid: 13, level: 100, completion_time: 1_600_000_000 },
							{ badgeid: 1, appid: 730, level: 4, xp: 400, border_color: 0 },
							{ badgeid: 1, level: 5, xp: 250, completion_time: 1_700_000_000 },
							{
								badgeid: 1,
								appid: 730,
								level: 1,
								border_color: 1,
								xp: 100,
								completion_time: 1_720_000_000,
							},
							{ badgeid: 2, level: 3, xp: 500, completion_time: 1_710_000_000 },
						],
					},
				});
			case "/api/appdetails":
				expect(url.searchParams.get("appids")).toBe("730");
				expect(url.searchParams.has("key")).toBe(false);
				return Response.json({
					730: {
						success: true,
						data: {
							name: "Counter-Strike 2",
							header_image: "https://shared.fastly.steamstatic.com/header.jpg",
						},
					},
				});
			default:
				throw new Error("Unexpected badge request");
		}
	});
	return requests;
}

it("links three recent badges with their level, XP and available artwork", async () => {
	const requests = mockEarnedBadges();
	const html = await (await fetchWorker("https://example.com/profiles/765/badges/")).text();
	expect(requests).toHaveLength(3);
	const payload = componentPayload(html);
	expectHeading(payload, "Ven’s Badges", "5 badges");
	const { components } = JSON.parse(payload).component;
	expect(components[0].content).not.toMatch(/\n.*Ven/);
	expect(components[2].components[0].content).toContain(
		"[Counter-Strike 2](https://steamcommunity.com/profiles/765/gamecards/730/?border=1)",
	);
	expect(components[2].components[0].content).toContain("Foil • Level 1 • 100 XP");
	expect(components[4].components[0].content).toContain("Earned <t:1710000000:D>");
	expect(components[6].accessory.media.url).toContain("/02_years/steamyears5_80.png");
	expect(components[6].components[0].content).toContain(
		"[Years of Service](https://steamcommunity.com/profiles/765/badges/1)",
	);
	expect(payload).not.toContain("Game Collector");
});

it("distinguishes an earned community badge from trading cards with the same badge ID", async () => {
	const requests = mockEarnedBadges();
	const path = "profiles/765/badges/1/";
	const html = await (await fetchWorker("https://example.com/" + path)).text();
	expect(requests).toHaveLength(2);
	const payload = componentPayload(html);
	expectHeading(payload, "Ven’s Badge");
	expect(payload).not.toContain("Earned badge");
	expect(payload).toContain("[Years of Service](https://steamcommunity.com/profiles/765/badges/1)");
	expect(payload).toContain("Level 5 • 250 XP");
	expect(payload).not.toMatch(/gamecards|Game Collector|Steam Community/);
	expect(payload).toContain(OPEN + path);
});

it.each(["", "?border=0", "?border=1"])(
	"selects only the matching game badge for %s",
	async (query) => {
		const requests = mockEarnedBadges();
		const foil = query === "?border=1";
		const path = "profiles/765/gamecards/730/";
		const html = await (await fetchWorker("https://example.com/" + path + query)).text();
		expect(requests).toHaveLength(3);
		const payload = componentPayload(html);
		expectHeading(payload, "Ven’s Game cards");
		const destination = "https://steamcommunity.com/" + path + (foil ? "?border=1" : "");
		expect(payload).toContain("[Counter-Strike 2](" + destination + ")");
		expect(payload).toContain(foil ? "Foil • Level 1 • 100 XP" : "Level 4 • 400 XP");
		expect(payload).not.toContain(foil ? "Level 4" : "Foil");
		expect(payload).not.toContain("Years of Service");
		expect(payload).toContain(OPEN + path + query);
	},
);

it.each([
	["badges/2/", "View badge on Steam"],
	["gamecards/730/?border=1", "View game cards on Steam"],
	["gamecards/440/", "View game cards on Steam"],
])("keeps a link when the requested badge is absent on %s", async (path, fallback) => {
	const requests = mockProfile(
		{ personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 },
		() => Response.json({ response: { badges: [{ badgeid: 1, appid: 730, level: 5 }] } }),
	);
	const html = await (await fetchWorker(preview + path)).text();
	expect(requests).toHaveLength(3);
	const payload = componentPayload(html);
	expect(payload).toContain(fallback);
	expect(payload).not.toContain("Level 5");
	expect(payload).toContain(OPEN + "id/Vendicated/" + path);
});
