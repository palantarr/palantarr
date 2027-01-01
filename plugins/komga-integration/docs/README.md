# Komga integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/komga-integration`.

Connects palantarr to [Komga](https://komga.org) to surface comics, manga, and
books with cover thumbnails, direct **Read** links, search, recently added
Calendar entries, a **Recently added (Komga)** Home widget, and reporting
datasets.

Series are classified automatically: libraries or genres mentioning `manga`
(or `RIGHT_TO_LEFT` reading direction) become `manga`, libraries mentioning
`book` or `novel` become `book`, and everything else becomes `comic`.

A series is tagged `publisher` and `genre`, and by its books' credits:
writers as `author`, pencillers and inkers as `artist`. The library
filters by them (`author:"Ann One"`).

A series is rated by the age rating set on it in Komga, for a [limit by
age](../../age-restriction/docs/README.md).

A series' links to its ComicVine, AniList or MyAnimeList page give its
`external_ids`, so it merges with the same series from other plugins.

A series of one book (EPUB, PDF or CBZ) also opens in palantarr's own
viewers for its file. One of several books opens in Komga alone, and so
does a CBR.

## Settings

Authenticate with either an **API key** (`X-API-Key`, recommended on Komga
1.19+) or **username + password** (HTTP Basic Auth).

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_KOMGA_INTEGRATION_URL` | required | Komga as the plugin reaches it, e.g. http://komga:25600 |
| `apiKey` | `PALANTARR_KOMGA_INTEGRATION_API_KEY` |  | Komga X-API-Key (preferred on Komga 1.19+; alternatively use username + password) (secret). |
| `username` | `PALANTARR_KOMGA_INTEGRATION_USERNAME` |  | Komga login email for Basic Auth |
| `password` | `PALANTARR_KOMGA_INTEGRATION_PASSWORD` |  | Komga password for Basic Auth (secret). |
| `publicUrl` | `PALANTARR_KOMGA_INTEGRATION_PUBLIC_URL` |  | Komga as your browser reaches it, for Read links |
| `mediaRoot` | `PALANTARR_KOMGA_INTEGRATION_MEDIA_ROOT` |  | The folder palantarr's managers keep every library in, by the path Komga has it at: a new title rescans only the library holding it. Empty: every library is rescanned |

## New titles

When a manager says a comic, manga or book arrived (`media.available`),
Komga rescans (`POST /api/v1/libraries/{id}/scan`): with `mediaRoot`, the
library whose root holds the title's folder; without it, every library.
The API key or login must be a Komga admin's.

## Health checks

- **`upstream`**: queries `GET /api/v1/libraries` to verify reachability and auth.

## Datasets & reports

- **`series` dataset**: all Komga series with media type, library, publisher, status, total books and unread counts.
- **Canned reports**: **Komga series by library** and **Unread Komga books by series**.

## Brokered capabilities

Komga offers other plugins, in `manifest.offers` (scoped to `comic`,
`manga`, and `book`):

- **`discover`**: returns a `recent` list of newly added series (`/api/v1/series/new`)
  with direct Read links and thumbnails.
- **`progress`**: surfaces completion state (`booksReadCount >= booksCount`),
  `position` (books read of the series), `count` (`booksReadCount`), and
  `last_at` for Retention rules.

## Downloads (`assets`)

Komga offers `assets`, listing book archive downloads
(`/api/v1/books/{id}/file`), series cover thumbnails, and `metadata.json` for
permission- and policy-gated downloads and `.zip` bundles.
