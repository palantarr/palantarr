# Bazarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/bazarr-integration`.

Connects palantarr to Bazarr for subtitle visibility: a **Missing subtitles**
counter and **Wanted subtitles** list on Home, plus a **Subtitles (Bazarr)**
panel inside the movie inspector.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_BAZARR_INTEGRATION_URL` | required | Bazarr as the plugin reaches it, e.g. http://bazarr:6767 |
| `apiKey` | `PALANTARR_BAZARR_INTEGRATION_API_KEY` |  | Bazarr: Settings, General, Security, API Key (secret). |
| `publicUrl` | `PALANTARR_BAZARR_INTEGRATION_PUBLIC_URL` |  | Bazarr as your browser reaches it |

## Health checks

- **`upstream`**: queries `GET /api/system/status` to verify reachability and API key.
- **`providers`**: queries `GET /api/providers` and warns when any subtitle provider is throttled or disabled.

## Datasets & reports

- **`wanted` dataset**: missing subtitles across movies and episodes, one row per missing language.
- **Canned reports**: **Missing subtitles by language** and **Missing subtitles by media kind**.
