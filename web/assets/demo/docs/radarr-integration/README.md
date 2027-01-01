# Radarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md).

Your [Radarr](https://radarr.video)'s films, as the `movie` media type. It
wraps Radarr: palantarr asks the plugin, the plugin asks Radarr's `/api/v3`.

## What it offers

- **calendar**: each monitored film's dates in the range, one entry per date:
  in cinemas, digital release, physical release. With the poster, whether
  the film is already in the library, and a link to it in Radarr.
- **library**: every film in Radarr, with its poster, overview, and the
  fields year, genres, rating (TMDB's, else IMDb's), runtime, release status
  and certification, and its tags `genre`, `studio` and `collection` (its
  collection's title). Radarr's film list names no credits, so no
  `director`, `cast` or `author`. Available means Radarr has the file; the
  film's file is listed with the release it came from (its scene name,
  quality and when it was added) where Radarr knows it. With a `variant`,
  the file is that variant, and it's on hand (`available_variants`).
- **search**: Radarr's own lookup (TMDB), marking what's already in Radarr.
- **lookup**: a film by its TMDB id, so a request is checked against age
  limits by the film's rating.
- **request**: adds the film to Radarr, monitored, with the quality profile
  and root folder below, and starts a search for it. A request then shows
  as on its way until Radarr has the file, then as available. A film
  already in Radarr isn't added again.
- **health checks**: `upstream` (reachability and API key) and `health`
  (surfaces warnings/errors from Radarr's `/api/v3/health` in Doctor).
- **reports & dataset**: `movies` dataset plus canned reports (**Movie
  storage by release year** and **Movies by certification**).
- **brokered capabilities** (`manifest.offers`, scoped to `movie`):
  - **`queue`**: queries `/api/v3/queue` and returns normalized activity items (`status`, `progress`, `size_bytes`,
    `remaining_bytes`, `eta_secs`, `protocol`, `client`, `error`).
  - **`history`**: queries `/api/v3/history` and returns normalized `grabbed`,
    `imported`, `failed`, and `deleted` events (with optional `event_type`,
    `limit`, and `offset` filtering).
  - **`media.remove`**: resolves the film (by TMDB id or `external_ids`), deletes it via `DELETE /api/v3/movie/{id}`, and emits
    `media.removed`.
  - **`problem.report`**: triggers a Radarr `MoviesSearch` command for a
    reported library film.

A film's id is its TMDB id.

## Age ratings

Each film's `content_rating` label is Radarr's certification (of the
country Radarr is set to), and its `min_age` is mapped from it, for [age
limits](../../age-restriction/docs/README.md):

| Certification | Age |
|---|---|
| G, U, E | 0 |
| PG | 8 |
| 12, 12A | 12 |
| PG-13 | 13 |
| M | 15 |
| R | 17 |
| NC-17, R18, X18+, X | 18 |
| ending in a number (`15`, `FSK 16`, `MA15+`) | that number |
| NR, unrated, or anything else | unrated |

Verified against both unit mock fixtures and a live Radarr container in
`tests/integrations-live`.

## Settings

Set in the plugin's environment, or by an admin in **Plugins → Radarr** in
the app.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_RADARR_INTEGRATION_URL` | required | Radarr as the plugin reaches it, e.g. http://radarr:7878 |
| `apiKey` | `PALANTARR_RADARR_INTEGRATION_API_KEY` |  | Radarr: Settings, General, API Key (secret). |
| `publicUrl` | `PALANTARR_RADARR_INTEGRATION_PUBLIC_URL` |  | Radarr as a browser reaches it, for links |
| `qualityProfile` | `PALANTARR_RADARR_INTEGRATION_QUALITY_PROFILE` |  | For requested films, by name or id; Radarr's first if unset |
| `rootFolder` | `PALANTARR_RADARR_INTEGRATION_ROOT_FOLDER` |  | Where requested films go, by path or id; Radarr's first if unset |
| `variant` | `PALANTARR_RADARR_INTEGRATION_VARIANT` |  | A tag this Radarr's films carry as a variant, e.g. 4k, so they merge with another Radarr's copy of the same film. A second Radarr is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID |

A second Radarr (a 4K one, say) is a second copy of the plugin with its own
id: `PALANTARR_PLUGIN_ID=radarr-4k` (the chart's `pluginId`), whose settings
follow that id (`PALANTARR_RADARR_4K_URL`, ...), and `variant` set to `4k`
([several of one service](../../../docs/administering/plugins.md#several-of-one-service)).

Plus every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `radarr-integration`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
