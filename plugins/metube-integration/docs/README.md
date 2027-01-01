# MeTube integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/metube-integration`.

Connects palantarr to a MeTube (`yt-dlp` WebUI) instance, adding a **MeTube**
download view, a Home queue counter, and a Doctor health check.

## Brokered capabilities

- **`download.submit`** (`tag: "media-page"`, a media site's page): adds the
  page's `http(s)` URL to MeTube's queue through its own `POST /add`, at its
  best quality, paused when asked; what MeTube refuses is the call's error.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_METUBE_INTEGRATION_URL` | required | MeTube as the plugin reaches it, e.g. http://metube:8081 |
| `publicUrl` | `PALANTARR_METUBE_INTEGRATION_PUBLIC_URL` |  | MeTube as your browser reaches it |

## Health checks

- **`upstream`**: queries `GET /history` to verify reachability.

## Datasets & reports

- **`downloads` dataset**: queued and completed MeTube downloads with format, quality and progress.
- **Canned report**: **MeTube downloads by status**.
