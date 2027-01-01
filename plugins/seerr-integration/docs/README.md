# Seerr integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/seerr-integration`.

Bridges palantarr to Seerr (or Overseerr / Jellyseerr) for movie & TV discovery
search, request forwarding, and Home widgets showing pending and recent
requests. A search result or discovered title names its TMDB id (`tmdb`)
and no image: its poster comes from an `artwork` provider for `tmdb`.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_SEERR_INTEGRATION_URL` | required | Seerr (or Overseerr / Jellyseerr) as the plugin reaches it, e.g. http://seerr:5055 |
| `apiKey` | `PALANTARR_SEERR_INTEGRATION_API_KEY` |  | Seerr: Settings, General, API Key (secret). |
| `publicUrl` | `PALANTARR_SEERR_INTEGRATION_PUBLIC_URL` |  | Seerr as your browser reaches it |

## Health checks

- **`upstream`**: queries `GET /api/v1/status` to verify reachability and API key.

## Datasets & reports

- **`requests` dataset**: recent Seerr media requests with status, media state and requester.
- **Canned reports**: **Seerr requests by status** and **Seerr requests by user**.

## Brokered capabilities

Seerr declares `discover` in `manifest.offers` (scoped to `movie` and `series`):

- **`discover`**: queries `/api/v1/discover/trending`, `/api/v1/discover/movies`,
  `/api/v1/discover/tv`, and `/api/v1/discover/movies/upcoming` to return
  normalized `trending`, `popular`, and `upcoming` lists with `tmdb`
  `external_ids` and `in_library` flags from `mediaInfo.status`. Supports
  optional `list`, `media_type`, and `limit` parameters.
