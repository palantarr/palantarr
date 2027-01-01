# Internet Archive integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/archive-org-integration`.

Zero-config public-domain films, books, and audiobooks from the
[Internet Archive](https://archive.org) — no self-hosted service or API key
required:

- **search**: searches archive.org movies, texts (`book`), and LibriVox/audio
  (`audiobook`) via `/advancedsearch.php`.
- **request**: saves an item into your palantarr library (stored in plugin
  storage) with a direct Watch / Read / Listen link to `archive.org/details/<id>`.
- **library**: lists your saved Internet Archive items across `movie`, `book`,
  and `audiobook`.
- An item's `subject` is what its uploader said it's about; the Archive has
  no genres.
- An item names its identifier as `iarchive` in `external_ids`, the scheme
  LibriVox names its Archive item by.
- **reports & dataset**: `items` dataset plus canned report (**Internet Archive
  items by type**).

## Covers

An item's cover is streamed from the Archive (`/services/img/<identifier>`)
through `/v1/images` (`item/<identifier>`), its `ETag` and `Cache-Control`
passed on and nothing kept. As `artwork` (role `cover`, scheme `iarchive`)
it answers the same reference for any item naming an Archive item, such as
a LibriVox recording; the Archive is asked only when the cover is shown.

## As an indexer

`indexer.search` (tags `http`, `https`, `torrent`) makes the Archive a
source for any manager: the items whose titles hold the words asked (with
no query, the newest), each item's files of the media type asked as direct
links for `palantarr-http-download`, and its torrent (web-seeded by the
Archive) for a torrent client. It indexes its own types and two it doesn't
hold: `comic` (texts in the Archive's `comics` collection) and `game` (its
software).

| Media type | Searched | Files |
| --- | --- | --- |
| `movie` | `mediatype:movies` | video (`mp4`, `mkv`, `ogv`, ...) |
| `book` | `mediatype:texts` | `epub`, `pdf`, `mobi`, `azw3` |
| `audiobook` | `mediatype:audio` | its torrent only |
| `comic` | `mediatype:texts AND collection:comics` | `cbz`, `cbr`, `cb7`, `cbt` (not the PDF the Archive makes of every text) |
| `game` | `mediatype:software` | archives, disc images and ROMs (`zip`, `7z`, `iso`, `chd`, `exe`, `gba`, `sfc`, ...) |

A release carries the item's publish date, its page, a video file's
height, and the ids it names (`urn:imdb:`, an identifier ending
`tmdb<id>`). IDs alone match nothing.

Only items the Archive records as public domain or under a Creative Commons
licence are offered: a Creative Commons licence or public-domain tool (mark,
CC0) as `licenseurl`, `rights` beginning "Public domain", or a scan whose
`possible-copyright-status` is `NOT_IN_COPYRIGHT`; the first ten of the
search's fifty. An item that doesn't answer is left out.

The Archive's own torrents carry its metadata files, whose bytes change, so
one can stall short of complete: a stalled download is blocklisted and the
next release taken.

`tests/upstream` holds what the Archive answered (`tools/record-upstream.sh
archive` records it again).

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `apiUrl` | `PALANTARR_ARCHIVE_ORG_INTEGRATION_API_URL` | `https://archive.org` | Internet Archive base URL (defaults to https://archive.org) |

## Health checks

- **`upstream`**: runs a lightweight `/advancedsearch.php` query to verify archive.org reachability.
