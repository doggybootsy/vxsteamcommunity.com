# VX Steam Community embed coverage

Paths are relative to `https://vxsteamcommunity.com`. Replace `{user}` with either `id/{vanity}` or `profiles/{steamid64}`.

| Status      | What Discord shows                                                                      |
| ----------- | --------------------------------------------------------------------------------------- |
| 🟢 Full     | A dedicated layout with data specific to the page.                                      |
| 🟡 Partial  | Relevant data in the standard card, or a dedicated layout with limited lookup coverage. |
| 🔴 Generic  | A placeholder, a link, or information about the parent game or profile.                 |
| ⚫ Redirect | Steam opens directly without a VX embed.                                                |

The five dedicated layouts cover individual files, profiles, creator uploads, game review summaries, and individual reviews. The status below assumes Steam returns public data. Private profiles, missing data, and Discord's payload limit can reduce what appears.

## Community content

| Path                                    | Status     | Preview                                                                        |
| --------------------------------------- | ---------- | ------------------------------------------------------------------------------ |
| `/sharedfiles/filedetails/?id={fileid}` | 🟢 Full    | Creator, game, formatted description, statistics, tags, media, and timestamps. |
| `/workshop/filedetails/?id={fileid}`    | 🟢 Full    | Same individual file card.                                                     |
| `/workshop/`                            | 🔴 Generic | Static Workshop heading and description.                                       |
| `/workshop/browse/?appid={appid}`       | 🔴 Generic | Game header and description. No Workshop results.                              |

Workshop items, collections, screenshots, artwork, guides, and videos share the individual file layout. Available fields vary by file type.

## Profiles and creator pages

| Path                                           | Status     | Preview                                                                             |
| ---------------------------------------------- | ---------- | ----------------------------------------------------------------------------------- |
| `/id/{vanity}/`                                | 🟢 Full    | Avatar, bio, stats, recent activity, game covers, background, and shortcut buttons. |
| `/profiles/{steamid64}/`                       | 🟢 Full    | Same profile card.                                                                  |
| `/{user}/myworkshopfiles/`                     | 🟢 Full    | Public Workshop uploads with thumbnails, links, and statistics.                     |
| `/{user}/myworkshopfiles/?section=items`       | 🟢 Full    | Same Workshop uploads.                                                              |
| `/{user}/myworkshopfiles/?section=collections` | 🟢 Full    | Public collections.                                                                 |
| `/{user}/myworkshopfiles/?section=guides`      | 🟢 Full    | Public guides.                                                                      |
| `/{user}/screenshots/`                         | 🟢 Full    | Public screenshots.                                                                 |
| `/{user}/images/`                              | 🟢 Full    | Public artwork.                                                                     |
| `/{user}/videos/`                              | 🟢 Full    | Public videos.                                                                      |
| `/{user}/recommended/{appid}/`                 | 🟡 Partial | Recommendation, review excerpt, playtime at review, and helpful votes when found.   |
| `/{user}/recommended/`                         | 🔴 Generic | Profile header and a link to browse reviews.                                        |
| `/{user}/reviews/`                             | 🔴 Generic | Same link to browse reviews.                                                        |
| `/{user}/friends/`                             | 🔴 Generic | Name and avatar only.                                                               |
| `/{user}/games/`                               | 🔴 Generic | Name and avatar only.                                                               |
| `/{user}/inventory/`                           | 🔴 Generic | Name and avatar only.                                                               |
| `/{user}/badges/`                              | 🔴 Generic | Name and avatar only.                                                               |

**Creator uploads** show up to three public entries per page, sorted by last update. The card supports `appid` and `p` filters. An empty result or failed lookup can leave just the header and any available count.

**Individual reviews** depend on finding the public profile's Steam ID in a single page of up to 100 game reviews. When the author is missing, the card links to the review on Steam.

## Games and hubs

| Path                                            | Status     | Preview                                                                         |
| ----------------------------------------------- | ---------- | ------------------------------------------------------------------------------- |
| `/app/{appid}/`                                 | 🟡 Partial | Game name, store description, and header image.                                 |
| `/app/{appid}/workshop/`                        | 🔴 Generic | Game information only.                                                          |
| `/app/{appid}/screenshots/`                     | 🔴 Generic | Game information only.                                                          |
| `/app/{appid}/images/`                          | 🔴 Generic | Game information only.                                                          |
| `/app/{appid}/videos/`                          | 🔴 Generic | Game information only.                                                          |
| `/app/{appid}/guides/`                          | 🔴 Generic | Game information only.                                                          |
| `/app/{appid}/reviews/`                         | 🟢 Full    | Rating, positive percentage, total reviews, and a recent sample when available. |
| `/app/{appid}/discussions/`                     | 🔴 Generic | Game information only.                                                          |
| `/app/{appid}/discussions/{forumid}/{topicid}/` | 🟡 Partial | Topic title, original post excerpt, and author when available.                  |
| `/achievements/{appid}/`                        | 🔴 Generic | Game information only.                                                          |
| `/stats/{appid}/achievements/`                  | 🔴 Generic | Game information only.                                                          |

## Groups, discussions, and announcements

| Path                                                | Status     | Preview                                                        |
| --------------------------------------------------- | ---------- | -------------------------------------------------------------- |
| `/groups/{vanity}/`                                 | 🟡 Partial | Group name, avatar, headline, and member count.                |
| `/gid/{groupid}/`                                   | 🟡 Partial | Same group card.                                               |
| `/groups/{vanity}/discussions/{forumid}/{topicid}/` | 🟡 Partial | Topic title, original post excerpt, and author when available. |
| `/discussions/forum/{forumid}/{topicid}/`           | 🟡 Partial | Same discussion card.                                          |
| `/groups/{vanity}/announcements/detail/{gid}`       | 🟡 Partial | Headline, body excerpt, and image when available.              |
| `/games/{appidOrVanity}/announcements/detail/{gid}` | 🟡 Partial | Same announcement card.                                        |
| `/ogg/{appid}/announcements/detail/{gid}`           | 🟡 Partial | Same announcement card.                                        |

## Community Market

| Path                                          | Status     | Preview                                                                     |
| --------------------------------------------- | ---------- | --------------------------------------------------------------------------- |
| `/market/`                                    | 🔴 Generic | Static Market heading and description.                                      |
| `/market/search`                              | 🔴 Generic | Search text from `q` and optional game header from `appid`. No results.     |
| `/market/app/{appid}`                         | 🔴 Generic | Game information only.                                                      |
| `/market/listings/{appid}/{market_hash_name}` | 🟡 Partial | Item name, game, and available lowest and median USD prices. No item image. |

## Redirects and URL handling

| Path or condition                             | Status      | Behavior                                                                           |
| --------------------------------------------- | ----------- | ---------------------------------------------------------------------------------- |
| `/login/…`, `/account/…`, `/tradeoffer/…`     | ⚫ Redirect | Opens Steam directly.                                                              |
| `/sharedfiles/filedetails/changelog/{fileid}` | ⚫ Redirect | Available as a button destination only.                                            |
| Unsupported creator tabs or filters           | ⚫ Redirect | Includes subscriptions and other nonempty `browsefilter` values besides `myfiles`. |
| Unrecognized Steam paths                      | ⚫ Redirect | Preserves the original path and query.                                             |

Repeated slashes and optional trailing slashes are accepted. Unrelated query parameters do not affect route matching. A fragment such as `#comments` stays in the browser and cannot supply a required `?id=` value.

## VX utility routes

| Path                 | Purpose                                                                                          |
| -------------------- | ------------------------------------------------------------------------------------------------ |
| `/`                  | Homepage.                                                                                        |
| `/public/{path}`     | Serves files from `public/` directly, including `/public/privacy/latest` and raw Markdown.       |
| `/privacy`           | Privacy policy page.                                                                             |
| `/open/{path}`       | Opens a supported destination in Steam with a web fallback. Unsupported destinations return 404. |
| `/covers/{list}.png` | Generates the game cover mosaic for profile cards.                                               |

### Editing the privacy page

Set [public/privacy/latest](public/privacy/latest) to the date portion of the Markdown filename in [public/privacy/](public/privacy/). For example, `2026-24-12` selects `2026-24-12.md`. With `bun run dev` running, save the file and refresh `/privacy`.

For Markdown-only updates, `bun run cf build` packages the new asset using the existing Worker build. Production still requires a deployment. Use the normal `bun run deploy` workflow when Rust or templates have changed.

## Suggested priorities

1. **Game hubs** — player counts, ratings, release dates, developers, and achievements.
2. **Market listings** — item images, trading volume, and rarity.
3. **User games** — cover mosaics, library size, and total playtime.
4. **Groups** — richer member statistics, descriptions, and branding.
5. **Discussions** — author avatars, timestamps, and reply counts.
6. **Announcements** — large banners, publication dates, and formatted excerpts.
7. **Achievements** — icons, completion rates, and rarest achievements.
8. **Game Workshop** — popular creations with thumbnails and statistics.
9. **User badges** — badge artwork, levels, and XP.
10. **User inventory** — item previews and inventory statistics.

## Implementation

- [Route matching and normalization](src/routes.rs)
- [File and profile layouts](src/component.rs)
- [Community layouts](src/component/community.rs)
- [Community data](src/community.rs) and [creator uploads and reviews](src/community/user.rs)
- [Worker entry point and redirects](src/lib.rs)
- [Integration tests](test/index.test.ts)
