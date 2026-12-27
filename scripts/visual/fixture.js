import { serve } from "bun";

function workshop(origin) {
	const media = (id) => ({ media: { url: `${origin}/@/covers/${id}.svg` } });
	const actions = ["Open in Steam", "View collection", "More by this creator"];
	return {
		component: {
			type: 17,
			accent_color: 0x66_c0_f4,
			components: [
				{
					type: 9,
					components: [
						{
							type: 10,
							content: `## [Meridian Observatory Station](${origin}/app/1)\n-# by Aurora Studio • Workshop\n**2,815** subscribers`,
						},
					],
					accessory: { type: 11, ...media(1) },
				},
				{ type: 14 },
				{
					type: 10,
					content:
						"Explore the summit after sunset. Follow the ridge above the clouds to reach the observatory, then take the cable car back down.",
				},
				{ type: 12, items: [media(2), media(3)] },
				{
					type: 1,
					components: actions.map((label) => ({ type: 2, style: 5, label, url: origin })),
				},
			],
		},
	};
}

// Deterministic, local images exercise the same media loading as a Worker.
function landscape(sky, sun) {
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="640" height="360">
		<rect width="640" height="360" fill="${sky}"/>
		<circle cx="400" cy="138" r="76" fill="${sun}"/>
		<path d="M0 312 200 97 363 250 534 114 640 256V360H0Z" fill="#425584"/>
		<path d="M0 198 200 294 354 230 640 330V360H0Z" fill="#192740"/>
	</svg>`;
	return new Response(svg, { headers: { "Content-Type": "image/svg+xml" } });
}

export function startFixture() {
	return serve({
		hostname: "127.0.0.1",
		port: 0,
		fetch(request) {
			const url = new URL(request.url);
			switch (url.pathname) {
				case "/sharedfiles/filedetails/":
					return Response.json(workshop(url.origin), {
						headers: {
							"X-VX-Preview": JSON.stringify({
								image: "hit",
								compact: true,
								icons: false,
								omittedImages: 1,
							}),
						},
					});
				case "/@/covers/1.svg":
					return landscape("#84b7e5", "#fdf7c2");
				case "/@/covers/2.svg":
					return landscape("#f29d81", "#ffeab1");
				case "/@/covers/3.svg":
					return landscape("#304578", "#bee6ff");
				default:
					return new Response(null, { status: 404 });
			}
		},
	});
}
