# VXSteamCommunity

Replace `steamcommunity.com` with `vxsteamcommunity.com` in a public Steam link and share it in Discord. The Worker generates a Discord component embed and Open Graph metadata. Opening the link in a browser takes you to the original Steam page. **Open in Steam** launches the Steam client with a web fallback.

## Examples

| Link                                                                                                                             | What to look for                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| [Harmony on the Workshop](https://vxsteamcommunity.com/sharedfiles/filedetails/?id=2009463077)                                   | Author, game, description, votes, media and changelog                             |
| [Steam artwork](https://vxsteamcommunity.com/sharedfiles/filedetails/?id=3675139385)                                             | Title, creator, stats and description above the full image                        |
| [Profile inventory](https://vxsteamcommunity.com/id/doggybootsy/inventory)                                                       | Public items with names and artwork, or a labeled profile showcase when available |
| [CS2 inventory](https://vxsteamcommunity.com/id/doggybootsy/inventory/?appid=730&contextid=2)                                    | Only CS2 items in the selected inventory                                          |
| [Market home](https://vxsteamcommunity.com/market/)                                                                              | Up to three recent sales from Steam                                               |
| [CS2 Market](https://vxsteamcommunity.com/market/app/730)                                                                        | Popular CS2 items with grouped prices and listing counts                          |
| [Named listing](https://vxsteamcommunity.com/market/listings/730/AK-47%20%7C%20Redline%20%28Field-Tested%29)                     | AK-47 Redline with the selected wear and available price data                     |
| [Market group](https://vxsteamcommunity.com/market/listings/730/G18FD0320B8043003)                                               | Item group, artwork, listing count and available prices                           |
| [Individual sell order](https://vxsteamcommunity.com/market/listings/730/G18FD0320B8043003?appid=730&detail=8564351696217783986) | Asking price, wear and pattern for the selected offer, plus Market statistics     |
| [Redline search](https://vxsteamcommunity.com/market/search?q=Redline&appid=730)                                                 | Matching groups and prices, or a message when Steam cannot provide results        |

[Steam videos hosted on YouTube](https://vxsteamcommunity.com/sharedfiles/filedetails/?id=2976991916) show a static cover with the YouTube play logo in the card’s accent color. Use the YouTube button to watch. Direct Steam video files play in the card when [Discord supports their format](https://docs.discord.com/developers/link-previews/component-embeds#media).

The [route reference](routes.md) also covers profiles, games, reviews, badges, achievements, groups, announcements, forums, Workshop collections, media and search filters. Steam availability, privacy settings and Discord caching affect what you see.

## Local setup

Use Rust stable with Cargo and rustup, Bun, Node.js 24.11 or newer in the 24.x series, a POSIX shell and Perl. The build script installs the pinned version of `worker-build` under `target/tools` on first use.

```sh
rustup target add wasm32-unknown-unknown
rustup component add rustfmt clippy
bun install --frozen-lockfile
```

For authenticated Steam methods, set `STEAM_API_KEY` in the ignored local `.dev.vars` file. Use a [Steam Web API user key](https://steamcommunity.com/dev/apikey) and keep it out of source control. Cloudflare uses the secret binding of the same name. The tests supply their own mock key.

```sh
bun run dev
```

Open the local URL printed by the dev server and append a path from the table. Rebuild the Worker with `bun run worker` after editing Rust or embedded templates.

## Follow a request

Start at [`fetch` in lib.rs](src/lib.rs). It handles local pages and generated images, then asks [routes.rs](src/routes.rs) whether the link supports a preview. The same route check protects the **Open in Steam** button.

| Preview                            | Steam data                       | Discord layout                                       |
| ---------------------------------- | -------------------------------- | ---------------------------------------------------- |
| Workshop files, artwork and videos | [workshop.rs](src/workshop.rs)   | [component/workshop.rs](src/component/workshop.rs)   |
| Player profiles                    | [profile.rs](src/profile.rs)     | [component/profile.rs](src/component/profile.rs)     |
| Other Community links              | [community.rs](src/community.rs) | [component/community.rs](src/component/community.rs) |

Each layout starts with the fullest card. [component.rs](src/component.rs) tries smaller versions until one fits Discord's limits. [page.rs](src/page.rs) returns that payload directly for JSON requests or adds the HTML metadata and redirect. For outbound requests, [http.rs](src/http.rs) handles deadlines, redirects and size limits.

## Cloudflare builds

Use `bun run build:ci` as the Workers Builds build command and `bun run deploy` as the deploy command. With [build caching](https://developers.cloudflare.com/workers/ci-cd/builds/build-caching/) enabled, the build script keeps Cargo's registry, compiled dependencies and Worker tools in Bun's cache directory. It also caches the Rust toolchain on build images that need to install it.

On [Workers Builds](https://developers.cloudflare.com/workers/ci-cd/builds/configuration/), the deploy script reuses the package produced by the build step. Locally, `bun run deploy` builds from source. Add `--dry-run` to check the package without uploading it.

For a slow build, look for `Installing worker-build` or `Using cached worker-build` in the log. Cargo reports its own compile time before `wasm-opt` runs. A source-only change should normally recompile just `vxsteamcommunity-com`.

## Inspect an embed

Append `?format=json` to a supported preview URL, or `&format=json` if it already has a query. For example, try `/app/730?format=json` or `/sharedfiles/filedetails/?id=850498968&format=json`.

The response contains the exact JSON from the page’s `discord:component-embed` script, including escapes such as `\u003c` for `<`. The debugging parameter stays out of the card’s links. Share the regular URL in Discord.

When only Open Graph fits, JSON mode returns HTTP 422. If a preview is unavailable, it returns a short JSON error without redirecting to Steam. The same privacy checks apply to both formats.

## Preview cards locally

Start the Worker with `bun run dev`, then run `bun run preview` in a second terminal. Open [the local preview](http://127.0.0.1:4178/) and paste a Steam Community link, a VX link or a route path. Use the desktop and phone controls to check wrapping, or select **JSON** to inspect the component tree. The counters show the original payload size and component count.

The viewer uses the path and query from the pasted link. It always requests the payload from the configured Worker, which defaults to `http://127.0.0.1:5173`. For a different local port, use `bun run preview --origin http://127.0.0.1:8787`. The viewer listens only on loopback and stays outside the Worker bundle. Images, emoji and video load from their source hosts. No Discord login or messages are required.

On macOS with Swift installed, save a PNG of the card using an isolated WebKit view. The optional final argument sets the viewport width in pixels and defaults to 1200.

```sh
bun run preview:capture 'http://127.0.0.1:4178/#/sharedfiles/filedetails/?id=850498968' /tmp/artwork.png
bun run preview:capture 'http://127.0.0.1:4178/#/sharedfiles/filedetails/?id=850498968' /tmp/mobile.png 390
```

This simulates Discord’s layout. Fonts, Markdown, media sizing and playback can differ in Discord. The preview cannot verify crawler access, caching or whether Discord accepts the embed.

## Checks

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
bun run check
bun run vp test --run
bun run preview:test
bun run cf build
```

`bun run check` compiles the Worker, generates binding types, and checks formatting, lint and TypeScript. The integration suite runs the compiled WebAssembly in the Cloudflare test runtime with mocked Steam responses. Run `bun run worker` first if invoking the integration tests separately. The final command packages the local build. [CI](.github/workflows/ci.yml) runs the checks on pushes and pull requests without deployment credentials.

For a quick TypeScript check, `bun run typecheck` skips the Rust build. To measure rendering, run `bun run bench`. It warms up the compiled Worker in Miniflare and reports the median time per request across five batches. The fixtures cover short and long Workshop descriptions, a private profile, a 2,000-game library and 100 reviews. Steam responses are mocked, so these measurements exclude network latency.

## Preview behavior and privacy

- Only explicitly public profiles receive activity and inventory lookups. Restricted inventory responses suppress showcase fallback. A temporary failure can use items the owner has already featured publicly.
- If a file or profile cannot be previewed safely, a temporary redirect sends the visitor to Steam. Optional artwork and extra statistics can fail independently.
- Steam documents and images have streaming size limits and deadlines. The page has a six-second budget to leave time for media under [Discord's preview deadline](https://docs.discord.com/developers/link-previews/component-embeds). The Worker samples only HTTPS Steam CDN images and checks every redirect.
- For a public YouTube video, the Worker requests the high-resolution thumbnail from `i.ytimg.com` using only the video ID. If that size is missing, it tries the smaller thumbnail. It samples the accent color before drawing the YouTube logo. The play triangle uses the full accent color. The logo background mixes equal parts of that color and `#0f0f14`. The Worker caches the color and finished cover together for an hour. If the thumbnail is unavailable, the card uses the Steam preview’s color or Steam blue.
- Artwork, screenshot and video cards link to the game icon by app ID, for example `/@/game-icons/730.png`. The Worker caches PNGs for one day. On a cache miss it requests Steam Store and [SteamCMD](https://api.steamcmd.net/) metadata in parallel, sending only the public app ID to SteamCMD. It checks that the community icon hashes match before downloading the client icon from Steam’s CDN. If conversion fails, it redirects to Steam’s verified community JPEG.
- Layouts retry with less content until they fit 40 components and 3,000 bytes after escaping. Open Graph metadata remains available if no layout fits.
- The Worker authenticates with [Steam's `x-webapi-key` header](https://partner.steamgames.com/doc/webapi_overview/auth). It refuses authenticated redirects and enables [query string redaction in Cloudflare logs and traces](https://developers.cloudflare.com/workers/observability/logs/workers-logs/). Market diagnostics use operation names, failure categories and HTTP status codes.

See the [privacy policy](https://vxsteamcommunity.com/privacy) for information about data processing and caching.

## License

The project's code is licensed under [Apache-2.0](LICENSE). Steam and user-created content retain their respective owners' rights.
