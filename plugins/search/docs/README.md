# Search plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

A [default plugin](../../../docs/administering/plugins.md#default-plugins),
installed on first start; source: `plugins/search`.

Searches across every plugin with the `search` capability.

| Contribution | Who sees it |
|---|---|
| **Search** (unlisted view, no sidebar entry): query box with optional media-type filter; clicking a result opens the inspector | `browse` |

The sidebar search box (`Ctrl K` / `⌘K`) queries the same `/api/v1/search`
endpoint as you type, showing the top matches alongside navigation shortcuts.
Its **View all results** row opens this view with your query so both paths
always agree.

Each result row hosts other plugins' row actions (`item.row_action` slot,
such as [Requests](../../palantarr-requests/docs/README.md)' Request button) via `host.slot`. Its route
accepts `q` (the query) and `type` (a media type).

## Running separately

`palantarr-plugin-search` serves it as a standalone service; it also ships as a
WebAssembly component (`palantarr-plugin-search-wasm`). Its UI hosts other
plugins' row actions only in-app; framed (unsigned, such as a local build),
it can't.
