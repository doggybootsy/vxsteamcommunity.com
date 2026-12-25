# VX Steam Community embed coverage

Paths are relative to `https://vxsteamcommunity.com`. Replace `{user}` with either `id/{vanity}` or `profiles/{steamid64}`.

**🟢 Full** means that Discord gets a layout with data specific to the linked page. **⚫ Redirect** opens Steam directly. The table assumes Steam makes the data public. Missing fields, privacy settings, rate limits, or Discord's 3,000-byte payload limit can reduce the preview. VX keeps the destination link when a lookup fails.

## Community content

| Path                                          | Status  | Preview                                                                            |
| --------------------------------------------- | ------- | ---------------------------------------------------------------------------------- |
| `/sharedfiles/filedetails/?id={fileid}`       | 🟢 Full | Creator, game, formatted description, statistics, tags, media, and timestamps.     |
| `/workshop/filedetails/?id={fileid}`          | 🟢 Full | Same individual file card.                                                         |
| `/sharedfiles/filedetails/changelog/{fileid}` | 🟢 Full | Update count, dates, authors, and up to three change notes from the selected page. |
| `/workshop/`                                  | 🟢 Full | Trending public Workshop items across games.                                       |
| `/workshop/browse/?appid={appid}`             | 🟢 Full | Matching Workshop items or collections, with links, thumbnails, and statistics.    |

Workshop items, collections, screenshots, artwork, guides, and videos share the individual file layout. Available fields vary by file type.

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

| Path                                          | Status  | Preview                                                                                    |
| --------------------------------------------- | ------- | ------------------------------------------------------------------------------------------ |
| `/market/`                                    | 🟢 Full | Popular items with links, thumbnails, starting prices, and listing counts.                 |
| `/market/search`                              | 🟢 Full | Result count and matching items for `q` and optional `appid`.                              |
| `/market/app/{appid}`                         | 🟢 Full | Popular items for the game.                                                                |
| `/market/listings/{appid}/{market_hash_name}` | 🟢 Full | Game, item artwork, type, rarity, quality, lowest and median USD prices, and daily volume. |

**Market results** show up to three grouped items. A successful empty search shows “No items found”. When Steam limits requests, the card keeps the search text or page summary. Listing metadata and prices are independent, so either can appear on its own.

## Redirects and URL handling

| Path or condition                         | Status      | Behavior                                                   |
| ----------------------------------------- | ----------- | ---------------------------------------------------------- |
| `/login/…`, `/account/…`, `/tradeoffer/…` | ⚫ Redirect | Opens Steam directly.                                      |
| Unsupported Workshop tabs or filters      | ⚫ Redirect | Includes subscriptions, favorites, and personalized feeds. |
| Unrecognized Steam paths                  | ⚫ Redirect | Preserves the original path and query.                     |

Repeated slashes and optional trailing slashes are accepted. Unrelated query parameters do not affect route matching. A fragment such as `#comments` stays in the browser and cannot supply a required `?id=` value.

## VX utility routes

| Path                 | Purpose                                                                                          |
| -------------------- | ------------------------------------------------------------------------------------------------ |
| `/`                  | Homepage.                                                                                        |
| `/public/{path}`     | Serves files from `public/` directly, including `/public/privacy/info` and raw Markdown.         |
| `/privacy`           | Privacy policy page.                                                                             |
| `/open/{path}`       | Opens a supported destination in Steam with a web fallback. Unsupported destinations return 404. |
| `/covers/{list}.png` | Generates the game cover mosaic for profile cards.                                               |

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
