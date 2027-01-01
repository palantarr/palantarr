# Lidarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/lidarr-integration`.

Connects palantarr to [Lidarr](https://lidarr.audio) (`/api/v1`) to offer your
music artists and albums as the `music` media type:

- **library**: every artist in Lidarr with artwork, overview, release status,
  rating, album count, and tracks on disk and missing, tagged `artist` (its
  own name, so `artist:` finds it beside its albums elsewhere) and `genre`.
- **artwork**: an artist's or album's own copy in Lidarr, streamed with its
  key (`GET /v1/images/<id>/<file>`, `Albums/<id>/<file>`: its path under
  `/MediaCover/`); one Lidarr hasn't comes from an `artwork` provider by
  its ids, never from where Lidarr found it.
- **calendar**: upcoming and recent album releases in the requested window.
- **search & lookup**: Lidarr's MusicBrainz artist lookup, marking artists
  already in Lidarr. An artist in Lidarr, looked up, comes with its track
  files (named within its folder), each with the release it came from (its
  scene name, quality and when it was added) where Lidarr knows it.
- **request**: adds the artist to Lidarr monitored with your configured
  quality profile, metadata profile and root folder, and triggers a search.
  An artist's request shows as available once Lidarr has every track,
  partially available with some.
- **health checks**: `upstream` (reachability and API key) and `health`
  (surfaces warnings/errors from Lidarr's `/api/v1/health` in Doctor).
- **reports & dataset**: `artists` dataset plus canned reports (**Music
  storage by artist**, **Artists by status**, and **Missing tracks by
  artist**).
- **brokered capabilities** (`manifest.offers`, scoped to `music`):
  - **`queue`**: queries `/api/v1/queue` and returns normalized activity items
    (`status`, `progress`, `size_bytes`, `remaining_bytes`, `eta_secs`,
    `protocol`, `client`, `error`).
  - **`history`**: queries `/api/v1/history` and returns normalized `grabbed`,
    `imported`, `failed`, and `deleted` events (with optional `event_type`,
    `limit`, and `offset` filtering).
  - **`media.remove`**: resolves the artist (by MusicBrainz id or
    `external_ids`), deletes it via `DELETE /api/v1/artist/{id}`, and emits
    `media.removed`.
  - **`problem.report`**: triggers a Lidarr `ArtistSearch` command for a
    reported library artist.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_LIDARR_INTEGRATION_URL` | required | Lidarr as the plugin reaches it, e.g. http://lidarr:8686 |
| `apiKey` | `PALANTARR_LIDARR_INTEGRATION_API_KEY` |  | Lidarr: Settings, General, API Key (secret). |
| `publicUrl` | `PALANTARR_LIDARR_INTEGRATION_PUBLIC_URL` |  | Lidarr as a browser reaches it, for links |
| `qualityProfile` | `PALANTARR_LIDARR_INTEGRATION_QUALITY_PROFILE` |  | For requested artists, by name or id; Lidarr's first if unset |
| `metadataProfile` | `PALANTARR_LIDARR_INTEGRATION_METADATA_PROFILE` |  | For requested artists, by name or id; Lidarr's first if unset |
| `rootFolder` | `PALANTARR_LIDARR_INTEGRATION_ROOT_FOLDER` |  | Where requested artists go, by path or id; Lidarr's first if unset |
