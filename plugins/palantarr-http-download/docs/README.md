# Palantarr HTTP download

Native HTTP/HTTPS file downloader for palantarr. Open-source catalog plugins
(such as `palantarr-http-directory` and the public-domain integrations)
hand off direct HTTP/HTTPS links to `palantarr-http-download` through the capability
broker.

## Offered capabilities

- `download.submit` (tag `http`) — validates `http://`/`https://` URLs,
  sanitizes filenames against path traversal, and queues the download. Up to
  `maxConcurrent` run at once in the background, a free place going to each
  submitter's category in turn (oldest first within one), each streamed to a
  staging file beside its destination (never held in memory), then put in place
  without replacing a file already there (emitting `download.completed` /
  `download.failed` events). A file already there is asked about first
  (HEAD): if it has the size the source gives, and every SHA-256 or SHA-512
  its `Repr-Digest` or `Digest` gives, it is the download, completed
  without fetching; otherwise it is left as it is and the download fails
  saying why. A source that fails for now (a stall of a minute, a dropped
  connection, HTTP 408, 429 or 5xx) is asked again, up to three times over
  a few minutes, the queue saying why meanwhile; the failure then says its
  source was away (`source_away`), so the release may be fetched later. One
  a restart interrupted runs again (the `queue` job).
  A running download records the bytes written, and the length the
  upstream said, each second. A second download to a file name queued,
  running or paused is refused.
- `queue` (tag `http`) — lists tracked HTTP downloads (a `QueueRequest`: all, or one media type's).
- `download.remove` (tag `http`) — cancels or removes a tracked download and
  optionally deletes the downloaded file. Its downloads don't seed, so a
  manager removes each, file and all, once it's imported
  ([After an import](../../../docs/administering/storage.md#after-an-import)).
- `queue` — exposes HTTP downloads in the unified **Activity** queue.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `downloadDir` | `PALANTARR_HTTP_DOWNLOAD_DOWNLOAD_DIR` | `/media/downloads` | Directory on the shared media volume where downloaded files are saved, each in its category's folder |
| `maxConcurrent` | `PALANTARR_HTTP_DOWNLOAD_MAX_CONCURRENT` | `3` | Maximum number of active HTTP downloads at once (1–32) |
| `maxBytes` | `PALANTARR_HTTP_DOWNLOAD_MAX_BYTES` |  | Optional maximum download size in bytes (leave blank or 0 for unlimited) |
| `allowedHosts` | `PALANTARR_HTTP_DOWNLOAD_ALLOWED_HOSTS` |  | Optional comma-separated hostname allowlist (blank allows any HTTP/HTTPS host) |
| `userAgent` | `PALANTARR_HTTP_DOWNLOAD_USER_AGENT` | `palantarr-http-download/0.1` | HTTP User-Agent sent with download requests |

`allowedHosts` holds for every hop: a redirect to a host outside it fails
the download, and a queued download is judged by the list as it is when it
runs.

## Storage & Doctor

Mount your shared `/media` volume at the same path used by your media managers
(see [Shared media storage](../../../docs/administering/storage.md)). The
`storage` Doctor check verifies that `downloadDir` is writable.

Hosted in the server as Wasm, it writes only in the `downloadDir` an admin set
([In-process plugins](../../../docs/administering/storage.md#in-process-plugins)),
and reaches only the hosts an admin opened: write `allowedHosts` as URLs
(`https://files.example`). A download runs within the call that submitted
it, so one that takes over 60 seconds fails, and its progress isn't recorded
as it goes.
