# Readarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md).

Your [Readarr](https://github.com/Readarr/Readarr)'s books, as the `book`
(ebooks) and `audiobook` media types. It speaks Readarr's `/api/v1`, which
its forks share; its `flavour` setting says which it talks to:

- `readarr` (the default): one format an instance, by its `mediaType`
  setting. An ebook Readarr and an audiobook Readarr are two instances of
  this plugin, each with its own id (`PALANTARR_PLUGIN_ID`, e.g.
  `readarr-audiobooks`).
- `chaptarr`: a [Chaptarr](https://github.com/Chaptarr/chaptarr), the fork
  that keeps both formats in one instance, a row per format. `mediaType`
  doesn't apply.

## What it offers

- **calendar**: each monitored book's release in the range: "Published"
  for an ebook, "Audiobook release" for an audiobook, with the author, the
  cover, whether it's on hand, and a link to it. On a Chaptarr it reads the
  library by default and dates each book by its edition: Chaptarr's own
  calendar (`calendarFromLibrary` off) picks books by their work's first
  release, which its API doesn't show, so it leaves out most books whose
  edition came later.
- **library**: every book, in its format, with its cover, overview, and the
  fields year and rating, plus pages (ebooks) or length (audiobooks),
  tagged `author`, `genre`, `collection` (each series, without its
  number) and, for audiobooks, `narrator`: the library filters by them.
  Available means there's a file for it.
- **search**: the upstream's lookup, marking what's already in the library.
  On a Chaptarr, a result in neither format can be asked for as either.
- **request**: adds the book in the asked-for format, with that format's
  quality profile and root folder, and searches for it. Readarr looks the
  work up by its id (`work:<id>`), monitors its chosen edition and adds its
  author unmonitored; Chaptarr imports the book in that format only. A
  book already there in that format isn't added again.
- **health checks**: `upstream` (reachability and API key) and `health`
  (warnings and errors from `/api/v1/health`, in Doctor).
- **queue**, **history**, **media.remove** (`manifest.offers`, scoped to
  the formats held): the queue and history by format, and removing a book
  (`DELETE /api/v1/book/{id}`, emitting `media.removed`).
- **lookup** and **problem.report**: a library book by its id, and a
  reported book searched for again (`BookSearch`). A looked-up book comes
  with its files (named within its author's folder for that format), each
  with the release it came from (its scene name, quality and when it was
  added) where the upstream knows it.
- Covers: a library book's is the upstream's own copy, streamed with its
  key (`GET /v1/images/Books/<id>/<file>`, its path under `/MediaCover/`);
  a lookup result's comes from an `artwork` provider by its ids, never from
  where the upstream found it.
- Chaptarr's Goodreads and Hardcover ids as `external_ids`, and an
  audiobook's Audible ASIN (`asin`, as Audiobookshelf's).
- A **books** dataset and reports: books by author, books by format, and
  storage by format.

A book's id is `<foreignBookId>|<foreignAuthorId>`: the work's id
(provider-prefixed on Chaptarr: `hc:`, `gr:`, `ol:`, ...) and its author's.

Search and requests need the upstream's metadata source to answer: if its
lookups come back empty, so do this plugin's.

Neither has age ratings, so their books are unrated: [age
limits](../../age-restriction/docs/README.md) that hide unrated items hide them.

Verified against mocks of Readarr's API, shaped by its source; the
`chaptarr` flavour against a live Chaptarr container in
`tests/integrations-live`, and against its recorded answers in
`tests/upstream/chaptarr/`.

## Settings

Set in the plugin's environment, or by an admin in **Plugins → Readarr** in
the app.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_READARR_INTEGRATION_URL` | required | Readarr as the plugin reaches it, e.g. http://readarr:8787 |
| `apiKey` | `PALANTARR_READARR_INTEGRATION_API_KEY` |  | Readarr: Settings, General, API Key (secret). |
| `publicUrl` | `PALANTARR_READARR_INTEGRATION_PUBLIC_URL` |  | Readarr as a browser reaches it, for links |
| `flavour` | `PALANTARR_READARR_INTEGRATION_FLAVOUR` | `readarr` | Chaptarr is the fork that keeps ebooks and audiobooks in one instance. One of `readarr`, `chaptarr`. |
| `mediaType` | `PALANTARR_READARR_INTEGRATION_MEDIA_TYPE` | `book` | What this Readarr holds. Not for Chaptarr, which holds both. One of `book` (Ebooks), `audiobook` (Audiobooks). |
| `ebookQualityProfile` | `PALANTARR_READARR_INTEGRATION_EBOOK_QUALITY_PROFILE` |  | For requested ebooks, by name or id; the first for ebooks if unset |
| `audiobookQualityProfile` | `PALANTARR_READARR_INTEGRATION_AUDIOBOOK_QUALITY_PROFILE` |  | For requested audiobooks, by name or id; the first for audiobooks if unset |
| `ebookRootFolder` | `PALANTARR_READARR_INTEGRATION_EBOOK_ROOT_FOLDER` |  | For requested ebooks, where they go, by path or id; the first for ebooks if unset |
| `audiobookRootFolder` | `PALANTARR_READARR_INTEGRATION_AUDIOBOOK_ROOT_FOLDER` |  | For requested audiobooks, where they go, by path or id; the first for audiobooks if unset |
| `metadataProfile` | `PALANTARR_READARR_INTEGRATION_METADATA_PROFILE` |  | For the author of a requested book, by name or id; Readarr's first if unset |
| `calendarFromLibrary` | `PALANTARR_READARR_INTEGRATION_CALENDAR_FROM_LIBRARY` | `true` | chaptarr: dates each monitored book by its edition's release, from the library. Off, it's Chaptarr's calendar, which picks books by their work's first release and so leaves most of them out |

With `PALANTARR_PLUGIN_ID` set, the environment names follow that id
(`readarr-audiobooks` reads `PALANTARR_READARR_AUDIOBOOKS_URL`, ...).

Plus every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `readarr-integration`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
