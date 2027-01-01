# Suwayomi integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/suwayomi-integration`.

Connects palantarr to [Suwayomi-Server](https://github.com/Suwayomi/Suwayomi-Server)
(Tachidesk) over its GraphQL API (`/api/graphql`), exposing `manga` in
**Library**, recent chapter uploads in **Calendar**, **Search** across your
library (and optionally a configured extension source), **Requests** to add
manga to your Suwayomi library, a **Recent chapters (Suwayomi)** Home widget,
and structured reporting datasets.

A manga tracked on MyAnimeList or AniList has its id there as
`external_ids` (`myanimelist`, `anilist`), from its track records.
A cover, a source's included, is Suwayomi's, streamed through the plugin.
A manga is tagged `author`, `artist` and `genre`: the
library filters by them (`artist:"Ann One"`).

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_SUWAYOMI_INTEGRATION_URL` | required | Suwayomi as the plugin reaches it, e.g. http://suwayomi:4567 |
| `username` | `PALANTARR_SUWAYOMI_INTEGRATION_USERNAME` |  | Optional Basic Auth username (leave blank if auth is off) |
| `password` | `PALANTARR_SUWAYOMI_INTEGRATION_PASSWORD` |  | Optional Basic Auth password (secret). |
| `sourceId` | `PALANTARR_SUWAYOMI_INTEGRATION_SOURCE_ID` |  | Optional Suwayomi source id to search external extensions in addition to your library |
| `publicUrl` | `PALANTARR_SUWAYOMI_INTEGRATION_PUBLIC_URL` |  | Suwayomi as your browser reaches it, for Read links |

## Health checks

- **`upstream`**: queries `aboutServer` on `/api/graphql` to verify reachability and auth.

## Datasets & reports

- **`manga` dataset**: all library manga with status, unread/downloaded chapter counts, author and genres.
- **Canned reports**: **Manga by status** and **Unread manga chapters by title**.
