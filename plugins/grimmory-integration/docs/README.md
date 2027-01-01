# Grimmory integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/grimmory-integration`.

Connects palantarr to Grimmory (BookLore) to surface books, audiobooks,
comics and manga with covers, direct Read/Listen links, search, recently added
Calendar entries, and a **Recently added (Grimmory)** Home widget. Titles in
libraries or categories containing `manga` are classified as `manga`.

A title's `external_ids` are its metadata's ISBN (the ISBN-13, else the
ISBN-10), ASIN (an audiobook's Audible one) and Hardcover book id.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_GRIMMORY_INTEGRATION_URL` | required | Grimmory as the plugin reaches it, e.g. http://grimmory:6060 |
| `username` | `PALANTARR_GRIMMORY_INTEGRATION_USERNAME` | required | Grimmory username for JWT login (/api/v1/auth/login) |
| `password` | `PALANTARR_GRIMMORY_INTEGRATION_PASSWORD` |  | Password for that login (secret). |
| `publicUrl` | `PALANTARR_GRIMMORY_INTEGRATION_PUBLIC_URL` |  | Grimmory as your browser reaches it, for Read links |
| `mediaRoot` | `PALANTARR_GRIMMORY_INTEGRATION_MEDIA_ROOT` |  | The folder palantarr's managers keep every library in, by the path Grimmory has it at: a new title rescans only the library holding it. Empty: every library is rescanned |

## Tags

A book's `author`, `collection` (its series), `publisher` and `genre`
(its categories), from its metadata: the library filters by them
(`author:"Ann One"`).

## New titles

When a manager says a book, audiobook, comic or manga arrived
(`media.available`), Grimmory rescans (`PUT /api/v1/libraries/{id}/refresh`):
with `mediaRoot`, the library one of whose folders holds the title's
folder; without it, every library. The login must be able to manage
libraries.

## Health checks

- **`upstream`**: authenticates via `POST /api/v1/auth/login` to verify reachability and credentials.

## Datasets & reports

- **`books` dataset**: books, audiobooks and comics with reading status and library metadata.
- **Canned reports**: **Grimmory reading progress** and **Grimmory titles by library**.
