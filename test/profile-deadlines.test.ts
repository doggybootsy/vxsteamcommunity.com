import { expect, it, vi } from "vite-plus/test";
import { componentPayload, delaySteam, fetchWorker, mockProfile, profile } from "./worker";

const page = "https://example.com/profiles/765/";
const player = { personaname: "Ven", profileurl: profile, communityvisibilitystate: 3 };

// Take longer than the shared details budget, but less than one Steam request's timeout.
function delayMethod(method: string) {
	const respond = globalThis.fetch;
	const signals = delaySteam(1600);
	const delayed = globalThis.fetch;
	vi.stubGlobal("fetch", (request: Request, init: RequestInit) =>
		request.url.includes(`/${method}/`) ? delayed(request, init) : respond(request, init),
	);
	return signals;
}

it("keeps completed public profile fields while aborting a slow request and a stalled stream", async () => {
	const cancel = vi.fn();
	mockProfile(player, (url) => {
		switch (url.pathname) {
			case "/IPlayerService/GetOwnedGames/v1/":
				return new Response(
					new ReadableStream({
						start(controller) {
							controller.enqueue(new TextEncoder().encode('{"response":{"game_count":123}}'));
						},
						cancel,
					}),
				);
			case "/ISteamUser/GetFriendList/v1/":
				return Response.json({ friendslist: { friends: [{}] } });
			case "/profiles/765/":
				return new Response("<profile><summary>Hi there</summary></profile>");
			case "/IPlayerService/GetBadges/v1/":
				return Response.json({ response: { player_level: 42 } });
			case "/IPlayerService/GetProfileItemsEquipped/v1/":
				return Response.json({
					response: { animated_avatar: { image_large: "items/730/animated.gif" } },
				});
			default:
				return new Response(null, { status: 403 });
		}
	});
	const pending = delayMethod("GetFriendList");
	const response = await fetchWorker("http://localhost/profiles/765/?format=json");
	expect(response.status).toBe(200);
	expect(JSON.parse(response.headers.get("x-vx-preview")!).partial).toBe(true);
	const payload = await response.text();
	expect(pending).toHaveLength(1);
	expect(pending[0].aborted).toBe(true);
	expect(cancel).toHaveBeenCalledTimes(1);
	expect(payload).toContain("Hi there");
	expect(payload).toContain("Level 42");
	expect(payload).toContain("/items/730/animated.gif");
	expect(payload).not.toMatch(/123 games|1 friend/);
});

it("starts the details budget after the mandatory visibility check", async () => {
	mockProfile(player, (url) =>
		url.pathname.includes("/GetBadges/")
			? Response.json({ response: { player_level: 42 } })
			: new Response(null, { status: 403 }),
	);
	const visibility = delayMethod("GetPlayerSummaries");
	const payload = componentPayload(await (await fetchWorker(page)).text());
	expect(visibility).toHaveLength(1);
	expect(visibility[0].aborted).toBe(false);
	expect(payload).toContain("Level 42");
});
