# Emby integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/emby-integration`.

Connects palantarr to your Emby server to surface movies and series with
artwork, direct **Watch** links, search, recently added entries on the Calendar,
and a **Recently added (Emby)** widget on Home.

A title's tags are its `genre` and `studio` (each of its studios). The
library listing isn't asked for people, so no `director`, `cast` or
`author`.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_EMBY_INTEGRATION_URL` | required | Emby as the plugin reaches it, e.g. http://emby:8096 |
| `apiKey` | `PALANTARR_EMBY_INTEGRATION_API_KEY` |  | Emby: Manage Emby Server, Advanced, API Keys (secret). |
| `publicUrl` | `PALANTARR_EMBY_INTEGRATION_PUBLIC_URL` |  | Emby as a browser reaches it, for Watch links and posters |
| `userId` | `PALANTARR_EMBY_INTEGRATION_USER_ID` |  | Optional Emby user id to scope library visibility |
| `mediaRoot` | `PALANTARR_EMBY_INTEGRATION_MEDIA_ROOT` |  | The folder palantarr's managers keep every library in, by the path Emby has it at: a new title updates only its folder. Empty: the libraries of its type are refreshed |

## Emby Premiere

Converting on graphics hardware needs Emby Premiere. Nothing else here does.

## New titles

When a manager says a film or series arrived (`media.available`),
Emby is told: with `mediaRoot`, about that title's folder, when a
library of its type (films, shows or mixed) holds it; without it, to
refresh the libraries of its type. A library of another type is never
refreshed. The first title of an empty library has every library scanned.
Emby scans a folder it's told of after a delay of its own, 90 seconds unless
its **Library Monitor Delay** is set.

Told while it doesn't answer, it's told again until it does, for a week (the
job **Pick up new titles**, which says how many wait).

## Health checks

- **`upstream`**: queries `GET /System/Info` to verify reachability and API key.

## Datasets & reports

- **`counts` dataset**: item totals by media kind from `/Items/Counts`.
- **Canned report**: **Emby library counts**.

## Brokered capabilities

Emby offers other plugins, in `manifest.offers` (scoped to `movie` and `series`):

- **`discover`**: returns a `recent` (recently added) list
  with `external_ids` (`imdb`, `tmdb`, `tvdb`) and direct Watch links.
- **`discover.personal`**: returns a `recommended` list, to the user whose
  account it is alone. It's Emby's own (`/Movies/Recommendations`: "because you
  watched...", "directed by..."), its categories in its order; Emby
  recommends films only, so series have none.
- **`progress`**: returns watched state (`UserData.Played`, `PlayCount`,
  `LastPlayedDate` as RFC3339), optional `size_bytes` from `MediaSources`, and
  `external_ids` for Retention rules.

## Downloads (`assets`)

Emby offers `assets`, listing the item's primary media file
(`/Items/{id}/Download`; a series', its episodes' in order), external subtitle streams, primary poster artwork,
and `metadata.json` for permission- and policy-gated downloads and `.zip`
bundles.
