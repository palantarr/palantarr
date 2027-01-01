# Prowlarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/prowlarr-integration`.

Connects palantarr to Prowlarr for indexer health monitoring in **Doctor**, an
admin **Indexers (Prowlarr)** Home widget, interactive search across configured
indexers, and the brokered `indexer.search` capability for other plugins.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_PROWLARR_INTEGRATION_URL` | required | Prowlarr as the plugin reaches it, e.g. http://prowlarr:9696 |
| `apiKey` | `PALANTARR_PROWLARR_INTEGRATION_API_KEY` |  | Prowlarr: Settings, General, API Key (secret). |
| `publicUrl` | `PALANTARR_PROWLARR_INTEGRATION_PUBLIC_URL` |  | Prowlarr as your browser reaches it |

## Brokered capabilities

- **`indexer.search`**, for any media type, tagged `torrent` and `nzb`: an
  [`IndexerSearchRequest`](../../../docs/developing/plugins/reference.md#indexersearchrequest) asked of Prowlarr's
  `/api/v1/search`, answered with [`Release`](../../../docs/developing/plugins/reference.md#release)s. `media_type` picks
  Prowlarr's search type (`movie`, `tvsearch`, `book`, `music`, else
  `search`), and `imdb`, `tmdb` and `tvdb` ids go as its search tokens
  (`{ImdbId:...}`). With neither a query nor ids, it's the indexers' feed.
  Each release carries its `grabs` and the ids Prowlarr knows it by.

## Health checks

- **`upstream`**: queries `GET /api/v1/system/status`.
- **`indexers`**: inspects `GET /api/v1/indexer` and `GET /api/v1/indexerstatus` to alert when any enabled indexer is backed off.

## Datasets & reports

- **`indexers` dataset**: configured indexers with protocol, priority and health status.
- **Canned reports**: **Indexers by status** and **Indexers by protocol**.
