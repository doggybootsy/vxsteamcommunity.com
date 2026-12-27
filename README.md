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

Open the local URL printed by the dev server and append a path from the table. Saving Rust source, embedded HTML, CSS or JSON, `Cargo.toml`, or `Cargo.lock` rebuilds the Worker automatically. Edits during a build queue one more rebuild. Development skips the final `wasm-opt` pass. Use `bun run worker` for an optimized build.

## Follow a request

Start at [`fetch` in lib.rs](src/lib.rs). It handles local pages and generated images, then asks [routes.rs](src/routes.rs) whether the link supports a preview. The same route check protects the **Open in Steam** button. [User routes](src/routes/user.rs) handle profile sections, while [URL helpers](src/routes/urls.rs) preserve query encoding and shorten launch links.

| Preview                            | Steam data                       | Discord layout                             |
| ---------------------------------- | -------------------------------- | ------------------------------------------ |
| Workshop files, artwork and videos | [workshop.rs](src/workshop.rs)   | [workshop/card.rs](src/workshop/card.rs)   |
| Player profiles                    | [profile.rs](src/profile.rs)     | [profile/card.rs](src/profile/card.rs)     |
| Other Community links              | [community.rs](src/community.rs) | [community/card.rs](src/community/card.rs) |

Each feature keeps its Steam data and Discord layout together. Layouts use [typed Discord components](src/component/parts.rs) and start with the fullest card. [component.rs](src/component.rs) tries smaller versions until one fits Discord's limits. [page.rs](src/page.rs) returns that payload directly for JSON requests or prepares the preview metadata for [html.rs](src/html.rs). For outbound requests, [http.rs](src/http.rs) handles deadlines, redirects and size limits.

## Edit a Worker page

[base.html](src/html/base.html) owns the document, header and footer. [html.rs](src/html.rs) fills its `{head}` and `{content}` slots and inlines [site.css](src/html/site.css). Rust checks the named slots at compile time. Escape text and URLs in Rust before inserting them into a template.

For example, [embed.html](src/html/embed.html) contains the fallback visitors see if the redirect stalls. [embed-head.html](src/html/embed-head.html) adds the Steam redirect, preview metadata and, when the card fits, the [Discord JSON script](src/html/discord.html).

## Cloudflare builds

Use `bun run build:ci` as the Workers Builds build command and `bun run deploy` as the deploy command. With [build caching](https://developers.cloudflare.com/workers/ci-cd/builds/build-caching/) enabled, the build script keeps Cargo's registry, compiled dependencies and Worker tools in Bun's cache directory. It also caches the Rust toolchain on build images that need to install it.

On [Workers Builds](https://developers.cloudflare.com/workers/ci-cd/builds/configuration/), the deploy script reuses the package produced by the build step. Locally, `bun run deploy` builds from source. Add `--dry-run` to check the package without uploading it.

A missing package in Workers Builds stops deployment with a setup hint. This prevents an accidental second compilation. Local deployments still build from source.

For a slow deployment, check the build log in this order.

1. Check the platform's cache restore and package installation steps. Workers Builds runs those before the repository script starts.
2. Look for the Rust setup time and either `Installing worker-build` or `Checking cached worker-build`. Repeated installations indicate a missing tool cache or a changed version.
3. Compare the Cargo and `wasm-opt` timings with the total Worker build. A source-only change should normally recompile just `vxsteamcommunity-com`. The total also includes bindings, tool startup and any time waiting for another local build.
4. Check Cloudflare packaging and the separate deploy step. `WORKERS_CI=1 bun run deploy --dry-run` checks an existing package locally without rebuilding or uploading it.

GitHub Actions reports cache restore time, Bun installation, build stages, compressed Wasm size and benchmark results in the job summary.

## Inspect an embed

Append `?format=json` to a supported preview URL, or `&format=json` if it already has a query. For example, try `/app/730?format=json` or `/sharedfiles/filedetails/?id=850498968&format=json`.

The response contains the exact JSON from the page’s `discord:component-embed` script, including escapes such as `\u003c` for `<`. The debugging parameter stays out of the card’s links. Share the regular URL in Discord.

When only Open Graph fits, JSON mode returns HTTP 422. If a preview is unavailable, it returns a short JSON error without redirecting to Steam. The same privacy checks apply to both formats.

## Preview cards locally

Start the Worker with `bun run dev`, then run `bun run preview` in a second terminal. Open [the local preview](http://127.0.0.1:4178/) and paste a Steam Community link, a VX link or a route path. Use the desktop and phone controls to check wrapping, or select **JSON** to inspect the component tree. The counters show the original payload size and component count. Expand **Diagnostics** for Worker request time, media loading time and payload size. With a loopback Worker the panel also shows image cache status, layout reductions and any profile deadline expiry. These measurements stay outside the embed JSON.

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
bun run build:test
bun run preview:visual
bun run cf build
```

`bun run check` compiles the Worker, generates binding types, and checks formatting, lint and TypeScript. The integration suite runs the compiled WebAssembly in the Cloudflare test runtime with mocked Steam responses. Run `bun run worker` first if invoking the integration tests separately. The final command packages the local build. [CI](.github/workflows/ci.yml) runs the checks on pushes and pull requests without deployment credentials.

For a quick TypeScript check, `bun run typecheck` skips the Rust build. `bun run build:test` checks compilation flags, the watch queue and the build/deploy handoff using local fixtures.

### Visual checks

`bun run preview:visual` opens a local Workshop fixture in an isolated headless Chrome or Chromium profile. Set `CHROME_BIN` if the browser is installed in a custom location. The checks cover phone and desktop widths, text wrapping, accent color, image sizing, gallery spacing, button wrapping, clipping and the diagnostics panel. Find screenshots in `target/visual/` or the `preview-screenshots` CI artifact.

### Performance checks

`bun run bench` warms up the compiled Worker in Miniflare and reports the median of five batches. The fixtures cover short and long Workshop descriptions, private and public profiles, a 2,000-game library, 100 reviews, artwork and YouTube covers. A cold image gets a unique URL. A warm image reuses a primed URL, and the check fails if the Worker downloads it again. YouTube timings include both the card and its JPEG.

A separate profile fixture delays the friends list for 1.6 seconds. The check verifies that cancellation preserves completed profile fields. All responses are mocked. The timings exclude real Steam latency and deployment overhead.

## Preview behavior and privacy

- Complete game hubs, aggregate review pages and public game achievements can reuse HTML at the edge for 60 seconds. The cache is limited to GET requests without query parameters. User pages, Workshop files, Market pages, JSON and redirects bypass it.
- A warm Worker can reuse the accent color, dimensions and media type of up to 64 public Steam images for at most five minutes. A shorter remaining CDN lifetime takes precedence. Images with query parameters, private responses and failed decodes bypass this cache. No image bytes are retained in this metadata cache.
- Only explicitly public profiles receive activity and inventory lookups. After confirming visibility, the Worker gives optional profile details 1.2 seconds together. Completed details remain visible if another request stalls. Restricted inventory responses suppress showcase fallback. A temporary failure can use items the owner has already featured publicly.
- If a file or profile cannot be previewed safely, a temporary redirect sends the visitor to Steam. Optional artwork and extra statistics can fail independently.
- Steam documents and images have streaming size limits and deadlines. The page has a six-second budget to leave time for media under [Discord's preview deadline](https://docs.discord.com/developers/link-previews/component-embeds). The Worker samples only HTTPS Steam CDN images and checks every redirect.
- For a public YouTube video, the Worker requests the high-resolution thumbnail from `i.ytimg.com` using only the video ID. If that size is missing, it tries the smaller thumbnail. It samples the accent color before drawing the YouTube logo. The play triangle uses the full accent color. The logo background mixes equal parts of that color and `#0f0f14`. The Worker caches the color and finished cover together for an hour. If the thumbnail is unavailable, the card uses the Steam preview’s color or Steam blue.
- Artwork, screenshot and video cards link to the game icon by app ID, for example `/@/game-icons/730.png`. The Worker caches PNGs for one day. On a cache miss it requests Steam Store and [SteamCMD](https://api.steamcmd.net/) metadata in parallel, sending only the public app ID to SteamCMD. It checks that the community icon hashes match before downloading the client icon from Steam’s CDN. If conversion fails, it redirects to Steam’s verified community JPEG.
- Layouts retry with less content until they fit 40 components and 3,000 bytes after escaping. Open Graph metadata remains available if no layout fits.
- The Worker authenticates with [Steam's `x-webapi-key` header](https://partner.steamgames.com/doc/webapi_overview/auth). It refuses authenticated redirects and enables [query string redaction in Cloudflare logs and traces](https://developers.cloudflare.com/workers/observability/logs/workers-logs/). Market diagnostics use operation names, failure categories and HTTP status codes.

See the [privacy policy](https://vxsteamcommunity.com/privacy) for information about data processing and caching.

## License

The project's code is licensed under [Apache-2.0](LICENSE). Steam and user-created content retain their respective owners' rights.
