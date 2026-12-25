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

[Steam videos hosted on YouTube](https://vxsteamcommunity.com/sharedfiles/filedetails/?id=2976991916) include a poster and a YouTube button. Direct Steam video files play in the card when [Discord supports their format](https://docs.discord.com/developers/link-previews/component-embeds#media).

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

Open the local URL printed by the dev server and append a path from the table. To inspect the embed before the browser redirects, view the page source and look for `discord:component-embed`. Rebuild the Worker with `bun run worker` after editing Rust or embedded templates.

## Checks

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
bun run check
bun run vp test --run
bun run cf build
```

`bun run check` compiles the Worker, generates binding types, and checks formatting, lint and TypeScript. The integration suite runs the compiled WebAssembly in the Cloudflare test runtime with mocked Steam responses. Run `bun run worker` first if invoking the integration tests separately. The final command packages the local build. [CI](.github/workflows/ci.yml) runs the checks on pushes and pull requests without deployment credentials.

## Preview behavior and privacy

- Only explicitly public profiles receive activity and inventory lookups. Restricted inventory responses suppress showcase fallback. A temporary failure can use items the owner has already featured publicly.
- If a file or profile cannot be previewed safely, a temporary redirect sends the visitor to Steam. Optional artwork and extra statistics can fail independently.
- Steam documents and images have streaming size limits and deadlines. The page has a six-second budget to leave time for media under [Discord's preview deadline](https://docs.discord.com/developers/link-previews/component-embeds). The Worker samples only HTTPS Steam CDN images and checks every redirect.
- Artwork and screenshot headers use the game’s Steam client icon as a PNG. To find it, the Worker sends only a public app ID to the [SteamCMD metadata service](https://api.steamcmd.net/). It checks the community icon hash against Steam’s Store data and fetches the image from Steam’s CDN. PNGs are cached for one day. If conversion fails, the original Steam community JPEG remains available.
- Layouts retry with less content until they fit 40 components and 3,000 bytes after escaping. Open Graph metadata remains available if no layout fits.
- The Worker authenticates with [Steam's `x-webapi-key` header](https://partner.steamgames.com/doc/webapi_overview/auth). It refuses authenticated redirects and enables [query string redaction in Cloudflare logs and traces](https://developers.cloudflare.com/workers/observability/logs/workers-logs/). Market diagnostics use operation names, failure categories and HTTP status codes.

See the [privacy policy](https://vxsteamcommunity.com/privacy) for information about data processing and caching.

## License

The project's code is licensed under [Apache-2.0](LICENSE). Steam and user-created content retain their respective owners' rights.
