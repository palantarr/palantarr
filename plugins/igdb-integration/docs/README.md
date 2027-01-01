# IGDB integration plugin

Connects palantarr to the **IGDB API v4** games catalogue using Twitch OAuth2
client credentials, providing:

- **Brokered catalogue search & lookup** (`catalogue.search`, `catalogue.lookup`
  for `media_type: "game"`), consumed by the Games tracker and other plugins.
  A game's alternative names (an original title, another region's) are its
  `aliases`, each once. It is tagged `genre` and `released_on` (the
  platforms it came out on: a list, apart from a held copy's one
  `platform`), `studio` (its developers), `publisher` and `collection`
  (its collections, then franchises), from the same one query.
- **Games by tag** (`catalogue.tagged`), newest first, as a lookup tags
  them: a `studio`'s (games it developed), a `publisher`'s, a
  `collection`'s (or else a franchise's of that name), a `genre`'s. One
  query finds what has that exact name, one its games, out since a date
  asked. Other prefixes answer none.
- **Global search, item lookup, and upcoming release calendar** (`Search`,
  `Lookup`, `Calendar`).
- **Discover lists** (`popular` and `upcoming` games) for Activity / Discover.
- **Artwork proxy** (`cover` and `screenshot` images streamed directly from
  `images.igdb.com` without storing image files on disk).
- **Store-backed metadata cache** (`cacheTtlHours`, default `24` hours): fresh
  cache hits avoid redundant IGDB calls, and stale cached entries are served
  automatically when IGDB is unreachable or returning `5xx` errors.

## Setup

1. Create an application in the [Twitch Developer Console](https://dev.twitch.tv/console/apps)
   to obtain a **Client ID** and **Client Secret**.
2. Configure `clientId` and `clientSecret` under **Plugins → IGDB → Settings**
   (or via `PALANTARR_IGDB_INTEGRATION_CLIENT_ID` and `PALANTARR_IGDB_INTEGRATION_CLIENT_SECRET`
   in `values.yaml`).
3. Verify connectivity in **Doctor** (`IGDB & Twitch OAuth`).

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `clientId` | `PALANTARR_IGDB_INTEGRATION_CLIENT_ID` | required | Twitch Developer application Client ID used to authenticate with IGDB v4 |
| `clientSecret` | `PALANTARR_IGDB_INTEGRATION_CLIENT_SECRET` |  | Twitch Developer application Client Secret (secret). |
| `authUrl` | `PALANTARR_IGDB_INTEGRATION_AUTH_URL` | `https://id.twitch.tv/oauth2/token` | Twitch OAuth2 token endpoint (override for proxies or testing) |
| `apiUrl` | `PALANTARR_IGDB_INTEGRATION_API_URL` | `https://api.igdb.com/v4` | IGDB API v4 base URL |
| `imageBaseUrl` | `PALANTARR_IGDB_INTEGRATION_IMAGE_BASE_URL` | `https://images.igdb.com/igdb/image/upload` | IGDB image CDN base URL |
| `cacheTtlHours` | `PALANTARR_IGDB_INTEGRATION_CACHE_TTL_HOURS` | `24` | How long game details are kept before IGDB is asked for them again, 1 to 720 hours. While it can't be reached, those kept are used. |
