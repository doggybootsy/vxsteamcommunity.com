# VX Steam Community embed coverage

Paths are relative to `https://vxsteamcommunity.com`. Replace `{user}` with either `id/{vanity}` or `profiles/{steamid64}`.

**🟢 Full** means that Discord gets a layout with data specific to the linked page. **⚫ Redirect** opens Steam directly. The table assumes Steam makes the data public. Missing fields, privacy settings, rate limits, or Discord's 40-component and 3,000-byte limits can reduce the preview. VX keeps the destination link when a lookup fails.

## Community content

| Path                                          | Status  | Preview                                                                            |
| --------------------------------------------- | ------- | ---------------------------------------------------------------------------------- |
| `/sharedfiles/filedetails/?id={fileid}`       | 🟢 Full | Creator, game, formatted description, statistics, tags, media, and timestamps.     |
| `/workshop/filedetails/?id={fileid}`          | 🟢 Full | Same individual file card.                                                         |
| `/sharedfiles/filedetails/changelog/{fileid}` | 🟢 Full | Update count, dates, authors, and up to three change notes from the selected page. |
| `/workshop/`                                  | 🟢 Full | Trending public Workshop items across games.                                       |
| `/workshop/browse/?appid={appid}`             | 🟢 Full | Matching Workshop items or collections, with links, thumbnails, and statistics.    |

Individual screenshots and artwork show the title, creator, statistics, and formatted description above one large image at its original aspect ratio. When available, the game's icon appears to the right of the title. Browse pages use small thumbnails for each row. Workshop items, collections, guides, and videos can include a multi-image gallery.

**Video files** use an inline gallery player for direct MP4, WebM, and MOV files on Steam's CDN. YouTube videos show a large poster. The card and play logo share an accent color sampled from the original poster. The YouTube button opens the video.

**Workshop lists** show up to three public entries. The default is the past week's trends. Browse links support `section=collections`, `searchtext`, `p`, `days`, `requiredtags[]`, and `excludedtags[]`. Public sorting options include `trend`, `mostrecent`, `toprated`, `mostsubscribed`, and `lastupdated`. Change notes also accept `p`.

## Profiles and creator pages

| Path                                                     | Status  | Preview                                                                             |
| -------------------------------------------------------- | ------- | ----------------------------------------------------------------------------------- |
| `/id/{vanity}/`                                          | 🟢 Full | Avatar, bio, stats, recent activity, game covers, background, and shortcut buttons. |
| `/profiles/{steamid64}/`                                 | 🟢 Full | Same profile card.                                                                  |
| `/{user}/myworkshopfiles/`                               | 🟢 Full | Public Workshop uploads with thumbnails, links, and statistics.                     |
| `/{user}/myworkshopfiles/?section=items`                 | 🟢 Full | Same Workshop uploads.                                                              |
| `/{user}/myworkshopfiles/?section=collections`           | 🟢 Full | Public collections.                                                                 |
| `/{user}/myworkshopfiles/?section=guides`                | 🟢 Full | Public guides.                                                                      |
| `/{user}/screenshots/`                                   | 🟢 Full | Public screenshots.                                                                 |
| `/{user}/images/`                                        | 🟢 Full | Public artwork.                                                                     |
| `/{user}/videos/`                                        | 🟢 Full | Public videos.                                                                      |
| `/{user}/recommended/{appid}/`                           | 🟢 Full | Verdict, review text, playtime at review, and helpful votes when available.         |
| `/{user}/recommended/`                                   | 🟢 Full | Public review list with links, game artwork, verdicts, and excerpts.                |
| `/{user}/reviews/`                                       | 🟢 Full | Same public review list.                                                            |
| `/{user}/friends/`                                       | 🟢 Full | Friend count, friendship age ranges, and oldest known year.                         |
| `/{user}/games/`                                         | 🟢 Full | Library size, lifetime playtime, linked games, and a cover mosaic.                  |
| `/{user}/games/?tab=recent`                              | 🟢 Full | Games played over the last two weeks, sorted by playtime.                           |
| `/{user}/stats/{appid}/?tab=achievements`                | 🟢 Full | Player progress and up to three recent public unlocks with dates and icons.         |
| `/{user}/inventory/`                                     | 🟢 Full | Steam Community item count, thumbnails, types, and links.                           |
| `/{user}/inventory/?appid={appid}&contextid={contextid}` | 🟢 Full | Items from the selected game and inventory context.                                 |
| `/{user}/badges/`                                        | 🟢 Full | Level, badge count, XP, progress, and three recent awards with artwork.             |
| `/{user}/badges/{badgeid}/`                              | 🟢 Full | The selected earned community badge, level, XP, and award date.                     |
| `/{user}/gamecards/{appid}/`                             | 🟢 Full | The earned game badge and game artwork. Use `?border=1` for foil.                   |

**Creator uploads** show up to three public entries, sorted by last update. The card supports `appid` and `p` filters.

**Profile reviews** use the requested page (`p`) of the public review list. If the first page cannot be fetched, VX checks a public review showcase or up to ten recently played games. It labels this fallback and shows at most three entries.

**Individual reviews** match the Steam ID and game together. VX tries the individual recommendation API, then the public review page. When that request fails, it can check up to 100 reviews for the game. A hidden or removed review suppresses this fallback.

**Games** show up to three links and nine covers. Lifetime playtime appears only when Steam provides a complete breakdown. Otherwise the card samples titles alphabetically. **Friends** show aggregate statistics only. Friend identities and individual dates stay out of the preview.

**Inventory** defaults to Steam Community (app 753, context 6). Steam uses a fragment to select an inventory, which browsers omit from HTTP requests. Pass `?appid=730&contextid=2`, for example, to select a game. VX restores `#730_2` when opening Steam. Apps 730, 440, 570, and 252490 default to context 2. Other games require a context. The count covers that inventory alone, with up to three distinct items from a request for twelve assets.

If Steam rate-limits the inventory API or has a temporary outage, VX can show a labeled public profile showcase. A scoped link only shows featured items matching the requested app and context. Only unscoped links can include the public profile's overall item count. Private and confirmed-empty inventories skip this fallback.

## Games and hubs

| Path                                            | Status  | Preview                                                                           |
| ----------------------------------------------- | ------- | --------------------------------------------------------------------------------- |
| `/app/{appid}/`                                 | 🟢 Full | Banner, description, developers, release date, players, rating, and achievements. |
| `/app/{appid}/workshop/`                        | 🟢 Full | Trending Workshop items with links, thumbnails, and statistics.                   |
| `/app/{appid}/screenshots/`                     | 🟢 Full | Trending public screenshots.                                                      |
| `/app/{appid}/images/`                          | 🟢 Full | Trending public artwork.                                                          |
| `/app/{appid}/videos/`                          | 🟢 Full | Trending public videos.                                                           |
| `/app/{appid}/guides/`                          | 🟢 Full | Trending public guides.                                                           |
| `/app/{appid}/reviews/`                         | 🟢 Full | Rating, positive percentage, total reviews, and a recent sample when available.   |
| `/app/{appid}/discussions/`                     | 🟢 Full | General Discussions topic count, linked posts, excerpts, authors, and replies.    |
| `/app/{appid}/discussions/{forumid}/`           | 🟢 Full | Same topic list for a specific public forum.                                      |
| `/app/{appid}/discussions/{forumid}/{topicid}/` | 🟢 Full | Original post, author, avatar, dates, replies, and pinned or locked status.       |
| `/achievements/{appid}/`                        | 🟢 Full | Achievement count, rarest public unlocks, descriptions, icons, and unlock rates.  |
| `/stats/{appid}/achievements/`                  | 🟢 Full | Same achievements card.                                                           |

**Game hubs** fetch store details, the current player count, and the overall rating independently. Missing statistics are omitted.

**Achievements** show up to three non-hidden entries, sorted by lowest global unlock rate when available. Without rates the card keeps Steam's order. Hidden achievements contribute only to the count. Archived achievements are excluded.

Player achievement cards match each unlock to the game's published achievement metadata. Private statistics and achievements without a matching definition are omitted.

## Groups, discussions, and announcements

| Path                                                | Status  | Preview                                                                                 |
| --------------------------------------------------- | ------- | --------------------------------------------------------------------------------------- |
| `/groups/{vanity}/`                                 | 🟢 Full | Name, avatar, headline, summary, and member, in-game, online, and chat counts.          |
| `/gid/{groupid}/`                                   | 🟢 Full | Same group card.                                                                        |
| `/groups/{vanity}/discussions/`                     | 🟢 Full | Public topics from the group’s default forum.                                           |
| `/groups/{vanity}/discussions/{forumid}/`           | 🟢 Full | Topics from a specific group forum.                                                     |
| `/groups/{vanity}/discussions/{forumid}/{topicid}/` | 🟢 Full | Original post, author, avatar, dates, replies, and pinned or locked status.             |
| `/discussions/forum/{forumid}/`                     | 🟢 Full | Public topics in a Steam discussion forum.                                              |
| `/discussions/forum/{forumid}/{topicid}/`           | 🟢 Full | Same discussion card for a Steam topic.                                                 |
| `/groups/{vanity}/announcements/`                   | 🟢 Full | Up to three linked announcements with dates and excerpts.                               |
| `/games/{appidOrVanity}/announcements/`             | 🟢 Full | Same announcement list for a game.                                                      |
| `/ogg/{appid}/announcements/`                       | 🟢 Full | Same announcement list for an official game group.                                      |
| `/groups/{vanity}/announcements/detail/{gid}`       | 🟢 Full | Headline, banner, formatted excerpt, publication and update dates, votes, and comments. |
| `/games/{appidOrVanity}/announcements/detail/{gid}` | 🟢 Full | Same announcement card for a game.                                                      |
| `/ogg/{appid}/announcements/detail/{gid}`           | 🟢 Full | Same announcement card for an official game group.                                      |

Group discussions and announcements also accept `/gid/{groupid}/` in place of `/groups/{vanity}/`. Public group summaries omit member identities.

**Forum indexes** show up to three topics in Steam's order. VX verifies the forum owner, forum ID, and visibility before displaying topics. It skips deleted, moved, merged, or expired posts.

**Announcements** use localized title or capsule artwork when available. Hidden, banned, unpublished, and mismatched posts redirect to Steam.

## Community Market

| Path                                                                           | Status  | Preview                                                                                    |
| ------------------------------------------------------------------------------ | ------- | ------------------------------------------------------------------------------------------ |
| `/market/`                                                                     | 🟢 Full | Recent sales with item links, thumbnails and sale prices.                                  |
| `/market/search`                                                               | 🟢 Full | Result count and matching items for `q` and optional `appid`.                              |
| `/market/app/{appid}`                                                          | 🟢 Full | Popular items for the game.                                                                |
| `/market/listings/{appid}/{market_hash_name}`                                  | 🟢 Full | Game, item artwork, type, rarity, quality, lowest and median USD prices, and daily volume. |
| `/market/listings/{appid}/{market_hash_name}?appid={appid}&detail={listingid}` | 🟢 Full | Selected offer with its asking price, plus the separate Market overview.                   |

**Market results** show up to three items. Search links point to the group when Steam returns a representative variant for a group. A successful empty search shows “No items found”. Rate limits, unavailable data and malformed responses have separate messages.

**Market listings** accept a URL-encoded name or a group ID such as `G18FD0320B8043003`. The optional `detail` value identifies a specific sell order. If the listings API fails, VX checks the public Steam page for matching results. VX checks the app, item and listing IDs before showing an asking price or CS2 wear and pattern details. An unavailable selection keeps its link and any verified group data. Listing metadata and prices can each appear independently.

## Redirects and URL handling

| Path or condition                                      | Status      | Behavior                                                                      |
| ------------------------------------------------------ | ----------- | ----------------------------------------------------------------------------- |
| `/login/…`, `/account/…`, `/tradeoffer/…`              | ⚫ Redirect | Opens Steam directly.                                                         |
| Unsupported Workshop tabs or filters                   | ⚫ Redirect | Includes subscriptions, favorites, and personalized feeds.                    |
| Missing or restricted files and failed profile lookups | ⚫ Redirect | Lets Steam handle the original destination without exposing upstream details. |
| Unrecognized Steam paths                               | ⚫ Redirect | Preserves the original path and query.                                        |

Repeated slashes and optional trailing slashes are accepted. Unrelated query parameters do not affect route matching. A fragment such as `#comments` stays in the browser and cannot supply a required `?id=` value.

## VX utility routes

| Path                                    | Purpose                                                                                                           |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `/`                                     | Homepage.                                                                                                         |
| `/privacy`                              | Privacy policy page.                                                                                              |
| `/privacy/info`                         | Lists the current and previous policy dates.                                                                      |
| `/privacy/{date}.md`                    | Serves the Markdown for a published policy.                                                                       |
| `/open/{path}`                          | Opens a supported destination in Steam with a web fallback. Unsupported destinations return 404.                  |
| `/@/covers/{list}.png`                  | Generates a cover mosaic from one to nine distinct app IDs separated by commas.                                   |
| `/@/game-icons/{appid}.png`             | Serves the game's PNG icon by app ID. Falls back to Steam's community JPEG when available.                        |
| `/@/youtube-cover/{videoid}/{tint}.jpg` | Adds a centered play logo to the video cover. The tint is a six-digit lowercase hex color from the embed palette. |

VX reserves `/@/` for its own resources. For example, `/@/covers/620,730.png` combines two game covers. Unknown paths under `/@/` return 404 locally.

Valid older `/covers/` and `/game-icons/` links temporarily redirect to their current paths with HTTP 307 and `Cache-Control: no-store`. At 21:30 UTC on January 9, 2027, those older links begin returning HTTP 410 Gone. The `/@/` URLs stay active.

### Editing the privacy page

Set `latest` in [public/privacy/info](public/privacy/info) to the date portion of the Markdown filename in [public/privacy/](public/privacy/). Include published dates in the `policies` array. For example, `2026-24-12` selects `2026-24-12.md`. With `bun run dev` running, save the file and refresh `/privacy`.

For Markdown-only updates, `bun run cf build` packages the new asset using the existing Worker build. Production still requires a deployment. Use the normal `bun run deploy` workflow when Rust or templates have changed.

## Implementation

- [Route matching and normalization](src/routes.rs)
- [File and profile layouts](src/component.rs)
- [Community layouts](src/component/community.rs)
- [Community data](src/community.rs) and [profile sections and reviews](src/community/user.rs)
- [Profile reviews](src/community/user/reviews.rs), [public review pages](src/community/user/reviews/public.rs), [friends](src/community/friends.rs), [badges](src/community/badges.rs), and [inventory](src/community/inventory.rs)
- [Game hubs](src/community/hub.rs), [achievements](src/community/achievements.rs), [discussions](src/community/discussions.rs), and [announcements](src/community/announcement.rs)
- [Workshop filters](src/routes/browse.rs), [public submissions](src/community/files.rs), and [change notes](src/community/changelog.rs)
- [Market search](src/community/market.rs) and [item listings](src/community/listing.rs)
- [Worker entry point and redirects](src/lib.rs)
- [Worker integration tests](test/) and [route coverage checks](src/routes.rs)
