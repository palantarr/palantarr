# Comicarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md).

Your [Comicarr](https://github.com/frankieramirez/comicarr)'s series, as the
`comic` and `manga` media types. It wraps Comicarr (built on Mylar3, with
its own REST API): palantarr asks the plugin, the plugin asks Comicarr.

## What it offers

- **calendar**: issues going on sale in the range, from Comicarr's weekly
  upcoming lists (one per week of the range), `#67` and "On sale", with
  whether the issue is on hand and a link to the series in Comicarr.
- **library**: every series in Comicarr, as a comic or manga by its content
  type (magazines aren't offered), with its cover and the fields `publisher`
  (a tag), year, issues, issues on hand and missing, and monitored. Available means Comicarr has some
  of its issues.
- **search**: comics, through Comicarr's ComicVine search, marking what's
  already in Comicarr. Manga isn't searched (Comicarr finds it elsewhere).
  It needs a ComicVine API key in Comicarr (**Settings → Sources and keys →
  Comic Vine API Key**): without one Comicarr finds nothing, and the Doctor
  says so.
- **request**: adds a comic series to Comicarr. Whether Comicarr then
  searches for its issues is its own setting. A request shows as on its way
  until Comicarr has every issue, then as available. A series already in
  Comicarr isn't added again.
- **lookup**: a series of its, or one its search found in the last hour, as
  the search showed it: what a request is checked against a user's limits by.
- **reports & dataset**: `series` dataset plus canned reports (**Comics &
  manga by publisher** and **Missing comic issues by publisher**).

A series' id is its ComicVine volume id.

Comicarr's API key reads the library; its upcoming lists, search and adds
need a signed-in session, so the plugin also takes a login and signs in as
it needs to (re-authenticating when the session lapses). Without a login,
the library works and the other capabilities report what to set.

Comicarr has no age ratings, so its comics and manga are unrated: [age
limits](../../age-restriction/docs/README.md) that hide unrated items hide them.

Verified against both unit mock fixtures and a live Comicarr container in
`tests/integrations-live`.

## Covers

A series' cover is Comicarr's own copy (`/api/metadata/art/<id>`), streamed
through `/v1/images` (`series/<id>`) as the signed-in user, on the library
(with a login set), the calendar and a search result Comicarr has. A search
result it hasn't has no cover of its own: an `artwork` provider for
`comicvine` gives it.

## Settings

Set in the plugin's environment, or by an admin in **Plugins → Comicarr** in
the app.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_COMICARR_INTEGRATION_URL` | required | Comicarr as the plugin reaches it, e.g. http://comicarr:8090 |
| `apiKey` | `PALANTARR_COMICARR_INTEGRATION_API_KEY` |  | Comicarr: Settings, the API key; reads the library (secret). |
| `username` | `PALANTARR_COMICARR_INTEGRATION_USERNAME` |  | A Comicarr login, for upcoming issues, search and requests |
| `password` | `PALANTARR_COMICARR_INTEGRATION_PASSWORD` |  | That login's password (secret). |
| `publicUrl` | `PALANTARR_COMICARR_INTEGRATION_PUBLIC_URL` |  | Comicarr as a browser reaches it, for links |

Plus every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `comicarr-integration`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
