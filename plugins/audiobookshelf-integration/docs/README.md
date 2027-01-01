# Audiobookshelf integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/audiobookshelf-integration`.

Connects palantarr to [Audiobookshelf](https://www.audiobookshelf.org) to
surface **audiobooks** (`audiobook`), **podcasts** (`podcast`) and ebooks
with no recording (`book`) with covers, direct **Listen** links, search, recently added Calendar entries, a
**Recently added (Audiobookshelf)** Home widget, and reporting datasets.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_AUDIOBOOKSHELF_INTEGRATION_URL` | required | Audiobookshelf as the plugin reaches it, e.g. http://audiobookshelf:80 |
| `token` | `PALANTARR_AUDIOBOOKSHELF_INTEGRATION_TOKEN` |  | Audiobookshelf API token (Settings, Users, API Token) (secret). |
| `publicUrl` | `PALANTARR_AUDIOBOOKSHELF_INTEGRATION_PUBLIC_URL` |  | Audiobookshelf as your browser reaches it, for Listen links |
| `mediaRoot` | `PALANTARR_AUDIOBOOKSHELF_INTEGRATION_MEDIA_ROOT` |  | The folder palantarr's managers keep every library in, by the path Audiobookshelf has it at: a new title rescans only the library holding it. Empty: every library of its type is rescanned |

## Search

Search is Audiobookshelf's own, per library (`GET /api/libraries/{id}/search`)
of the libraries holding the type asked for: the items it matches (title,
subtitle, ISBN...), then the books of the series and authors it matches
(an author's from `GET /api/authors/{id}?include=items`).

## Tags

An item's `author`, `narrator`, `collection` (each series it's in,
without its number), `publisher` and `genre`, from its metadata: the
library filters by them (`narrator:"Ann One"`).

An item marked explicit is rated 18, for a [limit by
age](../../age-restriction/docs/README.md).

## New titles

When a manager says an audiobook, book or podcast arrived
(`media.available`), Audiobookshelf rescans (`POST /api/libraries/{id}/scan`):
with `mediaRoot`, the library whose folders hold the title's folder; without
it, every library of its type (a book library for audiobooks and books, a
podcast library for podcasts). The token must be an admin's.

## Health checks

- **`upstream`**: queries `GET /api/libraries` with your bearer token to verify reachability and auth.

## Datasets & reports

- **`items` dataset**: all its items with library, media type, authors, runtime (minutes), size and episode count.
- **Canned reports**: **Audiobookshelf items by library** and **Listening time by author**.

## Brokered capabilities

Audiobookshelf offers other plugins, in `manifest.offers` (scoped to
`audiobook`, `book` and `podcast`):

- **`discover`**: returns a `recent` list of recently added items with `isbn`/`asin` `external_ids` and Listen links.
- **`progress`**: joins `/api/me` (`mediaProgress`) with library items to
  return finished status, `position` (how far into one in progress), `count`,
  RFC3339 `last_at`, `size_bytes`,
  and `external_ids` for Retention rules.

## Downloads (`assets`)

Audiobookshelf offers `assets`, listing audiobook/ebook files
(`/api/items/{id}/file/{ino}/download`), cover artwork, and `metadata.json` for
permission- and policy-gated downloads and `.zip` bundles.
