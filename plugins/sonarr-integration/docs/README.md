# Sonarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md).

Your [Sonarr](https://sonarr.tv)'s series, as the `series` media type. It
wraps Sonarr: palantarr asks the plugin, the plugin asks Sonarr's `/api/v3`.

## What it offers

- **calendar**: each monitored episode airing in the range: the series'
  title, `S02E05 · the episode`, "Series premiere", "Season premiere" or
  "Airs", at its air time. With the poster, whether the episode is on hand,
  and a link to the series in Sonarr.
- **library**: every series in Sonarr, with its poster, overview, and the
  fields year, genres, rating, release status, certification, seasons, and
  episodes on hand, all told and missing, and its tags `genre` and `studio`
  (its network). Sonarr names no credits. Available means Sonarr has some of its episodes. With
  a `variant`, the series and its files are that variant, on hand when
  the series is (`available_variants`), and its calendar entries say it.
- **search**: Sonarr's own lookup (TVDB), marking what's already in Sonarr.
- **lookup**: a series by its TVDB id, so a request is checked against age
  limits by the series' rating. A series in Sonarr comes with its episodes,
  in its seasons (specials as season 0): each `s1e3`, with its title, air
  date and whether it's on hand. And its episode files, each with its
  episodes and the release it came from (its scene name, quality and when
  it was added) where Sonarr knows it.
- **request**: adds the series to Sonarr, monitored (every season), with the
  quality profile, root folder and (Sonarr v3) language profile below, and
  starts a search for its episodes. A request then shows as on its way
  until Sonarr has every episode, then as available. A series already in
  Sonarr isn't added again.
- **health checks**: `upstream` (reachability and API key) and `health`
  (surfaces warnings/errors from Sonarr's `/api/v3/health` in Doctor).
- **reports & dataset**: `series` dataset plus canned reports (**TV storage
  by network**, **Missing episodes by series**, and **TV series by
  status**).
- **brokered capabilities** (`manifest.offers`, scoped to `series`):
  - **`queue`**: queries `/api/v3/queue` and returns normalized activity items
    (`status`, `progress`, `size_bytes`, `remaining_bytes`, `eta_secs`,
    `protocol`, `client`, `error`).
  - **`history`**: queries `/api/v3/history` and returns normalized `grabbed`,
    `imported`, `failed`, and `deleted` events (with optional `event_type`,
    `limit`, and `offset` filtering).
  - **`media.remove`**: resolves the series (by TVDB id or `external_ids`),
    deletes it via `DELETE /api/v3/series/{id}`, and emits `media.removed`.
  - **`problem.report`**: triggers a Sonarr `SeasonSearch` (when `part` is
    `s<N>`) or `SeriesSearch` command for a reported library series.

A series' id is its TVDB id.

## Age ratings

Each series' `content_rating` label is Sonarr's certification, its `min_age`
mapped from it (its episodes' calendar entries take the series'), for [age
limits](../../age-restriction/docs/README.md):

| Certification | Age |
|---|---|
| TV-Y, TV-G, G, U | 0 |
| TV-Y7 | 7 |
| TV-PG, PG | 8 |
| 12, 12A | 12 |
| PG-13 | 13 |
| TV-14 | 14 |
| M | 15 |
| TV-MA, R | 17 |
| NC-17, R18, X18+, X | 18 |
| ending in a number (`16`, `FSK 12`) | that number |
| NR, unrated, or anything else | unrated |

Verified against both unit mock fixtures and a live Sonarr container in
`tests/integrations-live`.

## Settings

Set in the plugin's environment, or by an admin in **Plugins → Sonarr** in
the app.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_SONARR_INTEGRATION_URL` | required | Sonarr as the plugin reaches it, e.g. http://sonarr:8989 |
| `apiKey` | `PALANTARR_SONARR_INTEGRATION_API_KEY` |  | Sonarr: Settings, General, API Key (secret). |
| `publicUrl` | `PALANTARR_SONARR_INTEGRATION_PUBLIC_URL` |  | Sonarr as a browser reaches it, for links |
| `qualityProfile` | `PALANTARR_SONARR_INTEGRATION_QUALITY_PROFILE` |  | For requested series, by name or id; Sonarr's first if unset |
| `rootFolder` | `PALANTARR_SONARR_INTEGRATION_ROOT_FOLDER` |  | Where requested series go, by path or id; Sonarr's first if unset |
| `languageProfile` | `PALANTARR_SONARR_INTEGRATION_LANGUAGE_PROFILE` |  | Sonarr v3 only, by name or id; Sonarr's first if unset |
| `variant` | `PALANTARR_SONARR_INTEGRATION_VARIANT` |  | A tag this Sonarr's series carry as a variant, e.g. 4k, so they merge with another Sonarr's copy of the same series. A second Sonarr is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID |

A second Sonarr (a 4K one, say) is a second copy of the plugin with its own
id: `PALANTARR_PLUGIN_ID=sonarr-4k` (the chart's `pluginId`), whose settings
follow that id (`PALANTARR_SONARR_4K_URL`, ...), and `variant` set to `4k`
([several of one service](../../../docs/administering/plugins.md#several-of-one-service)).
A request or image naming another variant is refused.

Plus every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `sonarr-integration`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
