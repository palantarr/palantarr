# qBittorrent integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/qbittorrent-integration`.

Connects palantarr to qBittorrent's WebUI API (`/api/v2`) for a live
**Downloads** view, a Home transfer-speed stat widget, Doctor checks that also
flag a `disconnected` network/VPN state, brokered `download.*` capabilities,
and a scheduled download-health monitor.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_QBITTORRENT_INTEGRATION_URL` | required | qBittorrent WebUI as the plugin reaches it, e.g. http://qbittorrent:8080 |
| `username` | `PALANTARR_QBITTORRENT_INTEGRATION_USERNAME` |  | WebUI username (leave blank if subnet auth bypass is enabled) |
| `password` | `PALANTARR_QBITTORRENT_INTEGRATION_PASSWORD` |  | WebUI password (secret). |
| `publicUrl` | `PALANTARR_QBITTORRENT_INTEGRATION_PUBLIC_URL` |  | qBittorrent WebUI as your browser reaches it |
| `stalledMinutes` | `PALANTARR_QBITTORRENT_INTEGRATION_STALLED_MINUTES` | `30` | A torrent that hasn't moved for this many minutes is stalled: Notifications can say so |

## Brokered capabilities

Offered to other plugins, tagged `torrent` and `magnet`; their payloads are
the contract's:

- **`download.submit`** ([`DownloadSubmitRequest`](../../../docs/developing/plugins/reference.md#downloadsubmitrequest)):
  a `.torrent`'s `url`, or a `magnet`, added by `POST /api/v2/torrents/add`. A
  `seed_goal` is set as the torrent's `ratioLimit` and `seedingTimeLimit`; a
  part not given is qBittorrent's global limit, and what it does on reaching
  one (stop or remove) is its own setting.
  ([Seed goals](../../../docs/administering/storage.md#seed-goals))
- **`queue`** ([`Download`](../../../docs/developing/plugins/reference.md#download)): its torrents, all or one media
  type's. `seeding` is true until qBittorrent has stopped the torrent
  (`pausedUP`, `stoppedUP`) with a share limit met: its `ratio` at
  `max_ratio`, or its `seeding_time` at `max_seeding_time` (the torrent's own
  limits, else the global ones). A torrent stopped short of them, or with
  none, still seeds; one qBittorrent removed at its limit is gone from the
  queue. ([After an import](../../../docs/administering/storage.md#after-an-import))
- **`download.remove`** ([`DownloadRemoveRequest`](../../../docs/developing/plugins/reference.md#downloadremoverequest)):
  deletes the torrent (`POST /api/v2/torrents/delete`), with its files when
  asked.

## Scheduled jobs & emitted events

- **`download-health`**: inspects qBittorrent transfers, tracks
  per-torrent state in plugin storage to avoid duplicate alerts (and avoids
  re-emitting for already-seeding torrents on first boot), and emits, each
  with the torrent as a [`Download`](../../../docs/developing/plugins/reference.md#download):
  - `download.completed`: a tracked torrent finished downloading.
  - `download.failed`: a torrent entered `error` or `missingFiles` (its
    `error` says why).
  - `download.stalled`: a torrent stayed in `stalledDL` longer than
    `stalledMinutes`.

## Health checks

- **`upstream`**: verifies `/api/v2/app/version` and `/api/v2/transfer/info` (fails if `connection_status == "disconnected"`).

## Datasets & reports

- **`torrents` dataset**: all torrents with state, category, size, transfer speeds and share ratio.
- **Canned reports**: **Torrents by state**, **Torrent storage by category**, and **Average share ratio by category**.
