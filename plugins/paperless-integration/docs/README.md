# Paperless-ngx integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/paperless-integration`.

Connects palantarr to [Paperless-ngx](https://docs.paperless-ngx.com) to
surface documents as the `document` media type in **Library** (with
correspondent, document type, tags, and archive serial number), full-text
**Search**, recently added **Calendar** entries, a **Recent documents
(Paperless-ngx)** Home widget, and reporting datasets.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_PAPERLESS_INTEGRATION_URL` | required | Paperless-ngx as the plugin reaches it, e.g. http://paperless:8000 |
| `token` | `PALANTARR_PAPERLESS_INTEGRATION_TOKEN` |  | Paperless-ngx API token (My Profile, Auth Token) (secret). |
| `publicUrl` | `PALANTARR_PAPERLESS_INTEGRATION_PUBLIC_URL` |  | Paperless-ngx as your browser reaches it, for Open links |

## Health checks

- **`upstream`**: queries `GET /api/documents/?page_size=1` to verify reachability and API token.

## Datasets & reports

- **`documents` dataset**: documents with correspondent, document type, tags, year and archive serial number.
- **Canned reports**: **Documents by correspondent** and **Documents by type**.
