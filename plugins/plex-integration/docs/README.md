# Plex integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/plex-integration`.

Connects palantarr to your Plex Media Server to surface movies and series,
direct **Watch** links, search, recently added entries on the Calendar, and a
**Recently added (Plex)** widget on Home.

A title's tags are those Plex's library listing names: `genre`, `studio`,
`director`, `author` (its writers), `cast` (the few top-billed Plex
lists) and `collection`.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_PLEX_INTEGRATION_URL` | required | Plex as the plugin reaches it, e.g. http://plex:32400 |
| `token` | `PALANTARR_PLEX_INTEGRATION_TOKEN` |  | Your server's X-Plex-Token: in Plex Web, a title's Get Info, View XML, at the end of that page's address (secret). |
| `publicUrl` | `PALANTARR_PLEX_INTEGRATION_PUBLIC_URL` |  | Plex web URL as your browser reaches it, for Watch links |
| `mediaRoot` | `PALANTARR_PLEX_INTEGRATION_MEDIA_ROOT` |  | The folder palantarr's managers keep every library in, by the path Plex has it at: a new title refreshes only its folder, in the libraries of its type that hold it. Empty: every library of its type is refreshed |

## New titles

When a manager says a film or series arrived (`media.available`), Plex
refreshes the libraries of that type: with `mediaRoot`, only the title's
folder in those that hold it (none holding it, none); without it, each of
them whole. A library of another type is never refreshed.

## Health checks

- **`upstream`**: queries `GET /` with `X-Plex-Token` to verify reachability and auth.

## Datasets & reports

- **`sections` dataset**: Plex library sections with media type and total item counts.
- **Canned report**: **Plex items by library section**.

## Brokered capabilities

Plex offers other plugins, in `manifest.offers` (scoped to `movie` and `series`):

- **`discover`**: returns a `recent` (recently added) list
  with `external_ids` (`imdb`, `tmdb`, `tvdb`) and direct Watch links.
- **`discover.personal`**: returns a `recommended` list, to the user whose
  account it is alone. It's Plex's own: each library's Recommended hubs
  (`/hubs/sections/{id}`) in Plex's order, a library at a time in turn,
  without what's just added, started or watched.
- **`progress`**: returns watched state (`viewCount`, `lastViewedAt` as
  RFC3339, plus full-show completion via `viewedLeafCount`/`leafCount`),
  optional `size_bytes` from `Media[*].Part[*].size`, and `external_ids` for
  Retention rules.

## Downloads (`assets`)

Plex offers `assets`, listing each item's (a show's, its episodes') `Media[*].Part[*]`
file(s), external subtitle streams, poster artwork, and `metadata.json` for
permission- and policy-gated downloads and `.zip` bundles.
