# Palantarr HTTP directory

Browse and search open HTTP directory indexes (Apache `mod_autoindex`, nginx
`autoindex`, Caddy `file_server`, and plain HTML listings) as a palantarr
media source.

Following palantarr's source/downloader split, `palantarr-http-directory` never downloads
files itself — it indexes links and hands approved requests off to a brokered
`download.submit` plugin such as `palantarr-http-download`.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `sources` | `PALANTARR_HTTP_DIRECTORY_SOURCES` |  | Open HTTP directory index URLs to browse and search (Apache, nginx, Caddy, etc.). |
| `userAgent` | `PALANTARR_HTTP_DIRECTORY_USER_AGENT` | `palantarr-http-directory/0.1` | HTTP User-Agent sent when reading directory listings |

A source's `library` (on unless set) puts its files in the Library as its
media type. Off, its files are no library here: they only answer
`indexer.search` for its media type, so a manager of that type finds them
as releases and fetches what it wants into its own library, without the
same files listed twice.

A source's `include` keeps only the files whose name matches it (`*.iso`,
`rfc1.txt`; `*` any run, `?` any one character, in any case); empty, every
file.

A file's cover is streamed from where it is when it's shown, never kept: the
image listed beside it with its name (`song.mp3`, `song.jpg`), else one named
`cover`, `folder`, `poster` or `front`. A source's `cover` names one image for
all its files instead, by its address: from the directory (`front.jpg`,
`../art/front.png`), or whole (`https://…`).

## Capabilities

- `library`, `search`, `lookup`, `request` for the sources in the library;
  `lookup` by a file's address, for every source, so a manager asked for
  that address has its cover.
- `indexer.search` (tags `http`, `https`) for every source's media type:
  files whose name, URL or source's name hold every word asked; with no
  query, the feed, newest first.
- Needs `download.submit`, tagged with the link's scheme, for automated request hand-off.
- Doctor check `sources` verifying each configured directory index is reachable.
