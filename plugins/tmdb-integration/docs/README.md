# TMDB integration plugin

Connects palantarr to **The Movie Database (TMDB) API v3** as a film (`movie`)
and TV (`series`) catalogue provider, offering:

- **Brokered catalogue search & lookup** (`catalogue.search`, `catalogue.lookup`
  for `movie` and `series`) with `external_ids` (`tmdb`, `imdb`, `tvdb`) and
  hierarchical TV season/episode `parts` (with air dates and episode numbers).
  A lookup's `aliases` are the original title (in its language) and TMDB's
  alternative titles. A series' episodes carry their `absolute` numbers
  where TMDB has an absolute order of one list (of several, the one of
  fewest episodes, leaving out the specials others add). A season or that
  order TMDB doesn't give fails the lookup, rather than a season of none.
  A lookup's tags, from the same one call: a film's `director`, `cast`
  (its top-billed 10), `author` (its writing crew), `studio` (its
  production companies) and `collection`; a series' `cast` (top-billed 10
  over every season), `author` (its creators) and `studio` (its networks,
  then production companies). At most 10 names a prefix; search and
  discover results carry `genre` only.
- **Titles by tag** (`catalogue.tagged`), newest first, as a lookup tags
  them: a person's (`director`: films they directed; `author`: films they
  wrote, series they created; `cast`), from TMDB's person of that exact
  name; a `studio`'s, from every company of that name (`discover`, by
  production company); a `collection`'s films; a `genre`'s. A date asked
  since is passed to `discover`. Other prefixes answer none.
- **Discover lists** (`trending`, `popular`, `upcoming`) for movies and TV.
- **Upcoming release & airing calendar** (`Calendar`).
- **Artwork proxy** (`poster`, `backdrop`, and `logo` streamed directly from
  `image.tmdb.org` without storing image files on disk).
- **Store-backed TTL metadata cache** (`cacheTtlHours`, default `24` hours):
  fresh hits avoid redundant TMDB requests, and stale cached entries are served
  automatically when TMDB is unreachable or returning `5xx` errors.

## Setup

1. Create an API key or Read Access Token in your
   [TMDB API settings](https://www.themoviedb.org/settings/api).
2. Set `apiToken` under **Plugins → TMDB → Settings** (or via
   `PALANTARR_TMDB_INTEGRATION_API_TOKEN` in `values.yaml`). Both TMDB v4 Bearer Read
   Access Tokens and classic v3 API keys are detected automatically.
3. Verify connectivity in **Doctor** (`TMDB API`).

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `apiToken` | `PALANTARR_TMDB_INTEGRATION_API_TOKEN` |  | TMDB API Read Access Token (Bearer) or v3 API key (secret). |
| `apiUrl` | `PALANTARR_TMDB_INTEGRATION_API_URL` | `https://api.themoviedb.org/3` | TMDB API v3 base URL (override for proxies or testing) |
| `imageBaseUrl` | `PALANTARR_TMDB_INTEGRATION_IMAGE_BASE_URL` | `https://image.tmdb.org/t/p` | TMDB image CDN base URL |
| `language` | `PALANTARR_TMDB_INTEGRATION_LANGUAGE` | `en-US` | BCP-47 language tag for localized titles and overviews (e.g. en-US) |
| `region` | `PALANTARR_TMDB_INTEGRATION_REGION` |  | Optional ISO 3166-1 country code for regional release dates (e.g. US, GB) |
| `cacheTtlHours` | `PALANTARR_TMDB_INTEGRATION_CACHE_TTL_HOURS` | `24` | How long film/TV details are kept before TMDB is asked for them again, 1 to 720 hours. While it can't be reached, those kept are used. |
