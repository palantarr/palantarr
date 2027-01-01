# Navidrome integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/navidrome-integration`.

Connects palantarr to [Navidrome](https://www.navidrome.org) (or any
OpenSubsonic-compatible server) to surface music albums (`music`) with artwork,
direct **Listen** links, search, recently added Calendar entries, a **Recently
added (Navidrome)** Home widget, and reporting datasets.

An album tagged with its MusicBrainz release has it as an `external_ids`
`musicbrainz_release` (OpenSubsonic's `musicBrainzId`).

## Tags

An album is tagged `artist` and `genre`: each of OpenSubsonic's
`artists` and `genres`, else Subsonic's one `artist` and `genre`. The
library filters by them (`artist:"Ann One"`).

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_NAVIDROME_INTEGRATION_URL` | required | Navidrome as the plugin reaches it, e.g. http://navidrome:4533 |
| `username` | `PALANTARR_NAVIDROME_INTEGRATION_USERNAME` | required | Navidrome username |
| `password` | `PALANTARR_NAVIDROME_INTEGRATION_PASSWORD` |  | Navidrome password (secret). |
| `publicUrl` | `PALANTARR_NAVIDROME_INTEGRATION_PUBLIC_URL` |  | Navidrome as your browser reaches it, for Listen links |

## New titles

When a manager says music arrived (`media.available`), Navidrome scans
(`startScan`). The Subsonic API has no scan of one folder or library, so
every library is scanned. The user must be a Navidrome admin.

## Health checks

- **`upstream`**: calls `GET /rest/ping.view` to verify reachability and auth.

## Datasets & reports

- **`albums` dataset**: albums with artist, genre, year, track count and play count.
- **Canned reports**: **Albums by genre** and **Top artists by album count**.
