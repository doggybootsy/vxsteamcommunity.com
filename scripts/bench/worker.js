// The benchmark only talks to this in-process mock. Steam and YouTube never see a request.
import Worker from "../../build/index.js";

const player = {
	steamid: "765",
	personaname: "Test",
	profileurl: "https://steamcommunity.com/profiles/765/",
};
const games = Array.from({ length: 2000 }, (_, i) => ({
	appid: i + 1,
	name: "My Game " + i,
	playtime_forever: ((i * 76_543) % 29_513) + 1,
}));
const reviews = Array.from({ length: 100 }, (_, i) => ({
	author: { steamid: String(1000 + i) },
	voted_up: i % 3 !== 0,
	review: "GOOD GAME &amp; fun to play. ".repeat(30),
}));

// The solid gray JPEG from test/youtube-cover.test.ts at 1280 × 720. Each
// 8 × 8 block needs two bits, so the scan compresses to 3600 zero bytes.
const jpeg = Uint8Array.from(
	atob(
		"/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIs" +
			"IxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCALQBQABAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAA" +
			"AAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8A" +
			"A".repeat(4800) +
			"/9k=",
	),
	(c) => c.charCodeAt(0),
);

function workshop(fields) {
	return JSON.stringify({
		response: {
			publishedfiledetails: [
				{
					result: 1,
					visibility: 0,
					creator: player.steamid,
					title: "Sample Workshop Item",
					consumer_app_id: 4000,
					app_name: "Garry's Mod",
					subscriptions: 125_000,
					favorited: 750,
					tags: [{ tag: "Addon" }],
					...fields,
				},
			],
		},
	});
}

const files = {
	short: workshop({ file_description: "[b]Here is an item[/b] for your collection" }),
	long: workshop({
		file_description: "[b]Stats[/b] [url=https://example.com]More[/url] <<<<< [i]wow[/i] ".repeat(
			150,
		),
	}),
};
const bodies = {
	GetOwnedGames: JSON.stringify({ response: { game_count: games.length, games } }),
	GetRecentlyPlayedGames: JSON.stringify({
		response: { games: games.slice(0, 3).map((game) => ({ ...game, playtime_2weeks: 100 })) },
	}),
	GetBadges: JSON.stringify({ response: { player_level: 42, badges: [{}] } }),
	GetProfileItemsEquipped: JSON.stringify({ response: {} }),
	GetFriendList: JSON.stringify({ friendslist: { friends: [{}, {}] } }),
	"profiles/765/": "<profile><summary>Sample profile bio</summary></profile>",
	GetAppReviews: JSON.stringify({
		response: {
			query_summary: {
				total_reviews: 3502,
				total_positive: 3400,
				review_score_desc: "Very Positive",
			},
			reviews,
		},
	}),
	appdetails: JSON.stringify({ 730: { success: true, data: { name: "CS2" } } }),
};

const methods = Object.keys(bodies);
const workshopPath = "/sharedfiles/filedetails/?id=123";
const cases = {
	short: [workshopPath, "Sample Workshop Item"],
	long: [workshopPath, "Sample Workshop Item"],
	profile: ["/profiles/765/", "Private profile"],
	public: ["/profiles/765/", "2 friends"],
	stalled: ["/profiles/765/", "Level 42"],
	games: ["/profiles/765/games/", "Most played"],
	// A query bypasses the public HTML cache so every iteration renders the reviews.
	reviews: ["/app/730/reviews/?bench=1", "Very Positive"],
	"art-cold": [workshopPath, 'property="og:image:width" content="1280"'],
	"art-warm": [workshopPath, 'property="og:image:width" content="1280"'],
	"youtube-cold": [workshopPath, "/@/youtube-cover/"],
	"youtube-warm": [workshopPath, "/@/youtube-cover/"],
};

// Cold means a new media URL every time. Warm cases reuse one URL across
// batches, including the priming batch that runs before measurements start.
let nextImage = 0;

function mediaFile(name, cold) {
	const id = String(cold ? ++nextImage : 0).padStart(11, "0");
	if (name.startsWith("art-")) {
		return workshop({
			file_type: 3,
			preview_url: `https://images.steamusercontent.com/ugc/123/${id}/`,
		});
	}
	return workshop({ file_type: 4, youtubevideoid: id });
}

function slowFriends(signal) {
	return new Promise((resolve, reject) => {
		const timer = setTimeout(() => resolve(new Response(bodies.GetFriendList)), 1600);
		signal.addEventListener(
			"abort",
			() => {
				clearTimeout(timer);
				reject(new Error("Cancelled"));
			},
			{ once: true },
		);
	});
}

// Include both the card and the image a crawler would request next.
async function checkCover(worker, html) {
	const cover = /property="og:image" content="([^"]+)"/.exec(html)?.[1];
	if (!cover?.includes("/8591a4.jpg")) {
		throw new Error("Missing automatically tinted poster");
	}
	const image = await worker.fetch(new Request(cover));
	const bytes = new Uint8Array(await image.arrayBuffer());
	if (
		image.status !== 200 ||
		image.headers.get("Content-Type") !== "image/jpeg" ||
		bytes[0] !== 255 ||
		bytes[1] !== 216
	) {
		throw new Error("Missing generated JPEG");
	}
}

export default {
	async fetch(request, env, ctx) {
		const url = new URL(request.url);
		const name = url.pathname.slice(1);
		const count = Number(url.searchParams.get("count"));
		const [path, expected] = cases[name];
		const worker = new Worker(ctx, env);
		const cold = name.endsWith("-cold");
		const warm = name.endsWith("-warm");
		let file = files[name];
		let downloads = 0;
		let reviewRequests = 0;
		let stalled;

		globalThis.fetch = async ({ url }, init) => {
			if (url.includes("/GetDetails/")) {
				return new Response(file);
			}
			if (url.includes("/GetPlayerSummaries/")) {
				const communityvisibilitystate = ["games", "public", "stalled"].includes(name) ? 3 : 1;
				return Response.json({ response: { players: [{ ...player, communityvisibilitystate }] } });
			}
			if (
				url.startsWith("https://images.steamusercontent.com/") ||
				url.startsWith("https://i.ytimg.com/")
			) {
				downloads++;
				return new Response(jpeg, {
					headers: { "Content-Type": "image/jpeg", "Cache-Control": "public, max-age=1800" },
				});
			}
			if (name === "stalled" && url.includes("/GetFriendList/")) {
				stalled = init.signal;
				return slowFriends(stalled);
			}
			if (url.includes("/GetAppReviews/")) {
				reviewRequests++;
			}
			const method = methods.find((key) => url.includes(key));
			if (!method) {
				throw new Error("Unexpected Steam request");
			}
			return new Response(bodies[method]);
		};

		for (let i = 0; i < count; i++) {
			if (cold || warm) {
				file = mediaFile(name, cold);
			}
			const response = await worker.fetch(new Request("https://example.com" + path));
			const html = await response.text();
			if (!response.ok || !html.includes("discord:component-embed") || !html.includes(expected)) {
				throw new Error(`Invalid ${name} preview`);
			}
			if (name.startsWith("youtube-")) {
				await checkCover(worker, html);
			}
			if (
				name === "stalled" &&
				(!stalled?.aborted || html.includes("2 friends") || !html.includes("Sample profile bio"))
			) {
				throw new Error(
					"A slow friends lookup should be cancelled while preserving completed profile fields",
				);
			}
		}

		if (name === "reviews" && reviewRequests !== count) {
			throw new Error("Expected one review lookup per render");
		}
		const expectedDownloads = cold ? count : Number(warm && url.searchParams.has("prime"));
		if (downloads !== expectedDownloads) {
			throw new Error(`${name} expected ${expectedDownloads} image downloads, got ${downloads}`);
		}
		return new Response("ok");
	},
};
