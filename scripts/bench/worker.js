// Runs only in the local benchmark. Nothing is fetched from Steam.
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
function workshop(description) {
	return JSON.stringify({
		response: {
			publishedfiledetails: [
				{
					result: 1,
					visibility: 0,
					creator: player.steamid,
					title: "Sample Workshop Item",
					file_description: description,
					consumer_app_id: 4000,
					app_name: "Garry's Mod",
					subscriptions: 125_000,
					favorited: 750,
					tags: [{ tag: "Addon" }],
				},
			],
		},
	});
}

const files = {
	short: workshop("[b]Here is an item[/b] for your collection"),
	long: workshop("[b]Stats[/b] [url=https://example.com]More[/url] <<<<< [i]wow[/i] ".repeat(150)),
};
const bodies = {
	GetOwnedGames: JSON.stringify({ response: { game_count: games.length, games } }),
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

const cases = {
	short: ["/sharedfiles/filedetails/?id=123", "Sample Workshop Item"],
	long: ["/sharedfiles/filedetails/?id=123", "Sample Workshop Item"],
	profile: ["/profiles/765/", "Private profile"],
	games: ["/profiles/765/games/", "Most played"],
	reviews: ["/app/730/reviews/", "Very Positive"],
};

export default {
	async fetch(request, env, ctx) {
		const url = new URL(request.url);
		const name = url.pathname.slice(1);
		const count = Number(url.searchParams.get("count"));
		const [path, expected] = cases[name];
		const worker = new Worker(ctx, env);
		globalThis.fetch = async ({ url }) => {
			if (url.includes("/GetDetails/")) {
				return new Response(files[name]);
			}
			if (url.includes("/GetPlayerSummaries/")) {
				const communityvisibilitystate = name === "games" ? 3 : 1;
				return Response.json({ response: { players: [{ ...player, communityvisibilitystate }] } });
			}
			const method = Object.keys(bodies).find((key) => url.includes(key));
			if (!method) {
				throw new Error("Unexpected Steam request");
			}
			return new Response(bodies[method]);
		};

		for (let i = 0; i < count; i++) {
			const response = await worker.fetch(new Request("https://example.com" + path));
			const html = await response.text();
			if (!response.ok || !html.includes("discord:component-embed") || !html.includes(expected)) {
				throw new Error(`Invalid ${name} preview`);
			}
		}
		return new Response("ok");
	},
};
