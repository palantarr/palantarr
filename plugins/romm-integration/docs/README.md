# RomM integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/romm-integration`.

Connects palantarr to [RomM](https://romm.app) to surface your game collection
as the `game` media type: covers, platform/genre metadata, direct **Play /
Download** links, search, recently added Calendar entries, a **Recently added
(RomM)** Home widget, and reporting datasets.

A ROM gone from RomM's disk isn't shown, though RomM lists it as missing
until it's removed there.

A game is tagged `genre` and `collection` (its franchises and
collections, from RomM's metadata): the library filters by them
(`collection:"Lantern Saga"`). RomM's companies don't say which developed
or published it, so neither is filled.

A game's `external_ids` are the catalogue ids RomM matched it with: IGDB
(`igdb`), MobyGames (`mobygames`) and ScreenScraper (`screenscraper`).
A cover is RomM's copy, streamed through the plugin; without one, an
`artwork` provider for those ids gives it.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_ROMM_INTEGRATION_URL` | required | RomM as the plugin reaches it, e.g. http://romm:8080 |
| `username` | `PALANTARR_ROMM_INTEGRATION_USERNAME` |  | RomM username (HTTP Basic Auth) |
| `password` | `PALANTARR_ROMM_INTEGRATION_PASSWORD` |  | RomM password (secret). |
| `publicUrl` | `PALANTARR_ROMM_INTEGRATION_PUBLIC_URL` |  | RomM as your browser reaches it, for Play links |

## New titles

When a manager says a game arrived (`media.available`), RomM runs its
quick scan of the whole library (`POST /api/tasks/scan`): it scans no one
folder. A scan already queued or running is RomM's 409, reported. The
login needs RomM's `tasks.run` scope.

## Health checks

- **`upstream`**: queries `GET /api/platforms` to verify reachability and auth.

## Datasets & reports

- **`roms` dataset**: all games with platform, genres, release year and file size.
- **Canned reports**: **Games by platform** and **ROM storage by platform**.
