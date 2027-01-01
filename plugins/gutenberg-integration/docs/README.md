# Project Gutenberg integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/gutenberg-integration`.

Zero-config public-domain books from [Project Gutenberg](https://www.gutenberg.org)'s
own catalogue, through its OPDS feeds (the route Gutenberg offers
applications; its web pages are for people only). No self-hosted service or
API key required:

- **search**: Gutenberg's catalogue search (`/ebooks/search.opds/`), by
  title or author; a book's id is its ebook number.
- **lookup**: a book's own feed (`/ebooks/<number>.opds`): its authors,
  language, subject headings (`subject`; Gutenberg has no genres),
  downloads and cover.
- **request**: saves a book into your palantarr library (stored in plugin
  storage), linked to its page on Gutenberg.
- **library**: lists your saved Project Gutenberg books.
- **reports & dataset**: `books` dataset plus canned report (**Project
  Gutenberg books by language**).

`tests/upstream` holds what Gutenberg answered (`tools/record-upstream.sh
gutenberg` records it again).

## Covers

A book's cover is streamed from the catalogue (`/cache/epub/<n>/`) through
`/v1/images` (`book/<n>`), its `ETag` and `Cache-Control` passed on and
nothing kept.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `apiUrl` | `PALANTARR_GUTENBERG_INTEGRATION_API_URL` | `https://www.gutenberg.org` | Project Gutenberg, whose OPDS catalogue is read (defaults to https://www.gutenberg.org) |
| `language` | `PALANTARR_GUTENBERG_INTEGRATION_LANGUAGE` |  | Optional language filter for searches, e.g. en |

`language` is Gutenberg's own search filter (`l.<code>`).

## Health checks

- **`upstream`**: reads the catalogue's start feed (`/ebooks.opds/`).
