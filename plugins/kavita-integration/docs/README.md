# Kavita integration

Connects palantarr to a [Kavita](https://www.kavitareader.com/) server for **Books**, **Comics**, and **Manga**.

## What it provides

- **Library, Search & Lookup**: maps Kavita libraries (`0 = manga`, `1/4 = comic`, `2/3 = book`) into palantarr's `manga`, `comic`, and `book` media types with direct Read links.
- **Tags**: a series looked up (`/api/Series/metadata`) is tagged
  `publisher`, `genre`, its writers as `author` and its pencillers and
  inkers as `artist`. The
  library's list holds no metadata, and a read per series isn't made for
  it, so the library isn't filtered by them.
- **Age ratings**: each series' own, as Kavita has it from ComicInfo. The list
  doesn't say it, so each rating in use (`/api/Metadata/age-ratings`) is asked
  for its series. `Unknown` and `Rating Pending` are no rating. A series whose
  metadata can't be read is an error, not a series without a rating.
- **Catalogue ids**: a series' ComicVine, AniList, MyAnimeList, Hardcover and Metron ids as `external_ids`, so it merges with the same series elsewhere.
- **Artwork & Client Downloads (`artwork`, `assets`)**: proxies series covers (`/api/image/series-cover`) and series download archives (`/api/Download/series`) plus metadata JSON.
- **Discover & Watched status**: contributes a `recent` list (`/api/Series/recently-added-v2`), its account's `recommended` list (`/api/Series/on-deck`, `discover.personal`) and `progress` reading progress to the Activity & Discovery plugin.
- **Home widget (`Kavita library`)**, **`series` dataset**, **Kavita series by library** canned report, and **`upstream` Doctor check**.

## Authentication

Uses Kavita's official Plugin JWT authentication endpoint (`POST /api/Plugin/authenticate?apiKey=...&pluginName=palantarr`) with automatic token caching and 401 refresh. Copy your API/OPDS key from **Kavita -> User Settings -> 3rd Party Clients**.

## New titles

When a manager says a book, comic or manga arrived (`media.available`),
Kavita rescans (`POST /api/Library/scan?libraryId=...`): with `mediaRoot`,
the library whose folders hold the title's folder; without it, every
library of its type. The key must be a Kavita admin's.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_KAVITA_INTEGRATION_URL` | required | Internal URL of your Kavita server, e.g. http://kavita:5000 |
| `apiKey` | `PALANTARR_KAVITA_INTEGRATION_API_KEY` |  | API key from Kavita User Settings -> 3rd Party Clients (secret). |
| `publicUrl` | `PALANTARR_KAVITA_INTEGRATION_PUBLIC_URL` |  | Optional browser-accessible Kavita URL for direct Read links |
| `mediaRoot` | `PALANTARR_KAVITA_INTEGRATION_MEDIA_ROOT` |  | The folder palantarr's managers keep every library in, by the path Kavita has it at: a new title rescans only the library holding it. Empty: every library of its type is rescanned |
