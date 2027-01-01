# MangaDex

Manga from [MangaDex](https://mangadex.org)'s public API, as a catalogue
for comics. No key.

## Capabilities

- `catalogue.search` and `catalogue.lookup` for `comic`: what
  [Comics](../../palantarr-comics/docs/README.md) holds its comics to,
  and takes search, covers and years from.
  - **title**: the English title, else the main one; other titles (the
    original language's and its romanisations) are its `aliases`, each
    with its language.
  - **external_ids**: `mangadex`, and the AniList, MyAnimeList,
    MangaUpdates and Kitsu ids its links name (`anilist`, `myanimelist`,
    `mangaupdates`, `kitsu`).
  - **fields**: `format` (manga, manhwa or manhua by its original
    language, else comic), `volumes` and `chapters` (its last, where
    MangaDex has them), `publication` (ongoing, completed, ...); tags
    `genre`, `author` and `artist`, each
    included in the one answer.
  - **parts**, looked up: the volumes (`volume`) and chapters (`issue`)
    MangaDex lists chapters for; chapters in no volume come after them.
  - A lookup is by a MangaDex id (`external_ids.mangadex`, else `id`);
    any other id is none, without asking MangaDex.
- Its own search and items: the same titles, none in a library. Searches
  for others list 20 by default, 50 at most.
- Covers: `GET /v1/images/cover/<manga>/<file>` streams MangaDex's cover
  (its 256 or 512 pixel copy, or the original in full); nothing is kept.
- Doctor check `upstream`: MangaDex answers its `/ping`.

Its rating is the title's `content_rating`: 18 for erotica and pornographic,
16 for suggestive, no age for safe.

Searches ask for the content ratings in `contentRatings`. A title looked
up is cached (`cacheTtlHours`), and served stale while MangaDex is down;
one whose chapters failed is answered without them, not cached.
MangaDex limits each address to about five requests a second: a search is
one request, a lookup two. Told to slow down (HTTP 429), the plugin
doesn't ask again until the time MangaDex gives, and says so.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `apiUrl` | `PALANTARR_MANGADEX_INTEGRATION_API_URL` | `https://api.mangadex.org` | MangaDex's API |
| `coversUrl` | `PALANTARR_MANGADEX_INTEGRATION_COVERS_URL` | `https://uploads.mangadex.org` | MangaDex's covers server |
| `userAgent` | `PALANTARR_MANGADEX_INTEGRATION_USER_AGENT` | `palantarr-mangadex-integration/0.1` | Generic User-Agent sent with MangaDex requests (MangaDex requires one) |
| `contentRatings` | `PALANTARR_MANGADEX_INTEGRATION_CONTENT_RATINGS` | `safe,suggestive` | The MangaDex content ratings searched. Any of, with commas between: `safe`, `suggestive`, `erotica`, `pornographic`. |
| `cacheTtlHours` | `PALANTARR_MANGADEX_INTEGRATION_CACHE_TTL_HOURS` | `24` | How long manga details are kept before MangaDex is asked for them again, 1 to 720 hours. While it can't be reached, those kept are used. |

## Testing

`tests/upstream` holds MangaDex's recorded answers;
`tools/record-upstream.sh mangadex` records them again.
