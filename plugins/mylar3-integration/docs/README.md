# Mylar3 integration

Part of [Managing plugins](../../../docs/administering/plugins.md).

Your [Mylar3](https://github.com/mylar3/mylar3)'s comic series, as the
`comic` media type. It speaks Mylar3's API (`/api?apikey=…&cmd=…`): palantarr
asks the plugin, the plugin asks Mylar3.

## What it offers

- **library**: every series in Mylar3, with its cover and the fields
  `publisher` (a tag), year, issues, issues on hand and missing, and monitored, and its issues as
  parts. Available means Mylar3 has some of its issues.
- **calendar**: its series' issues going on sale in the range, "On sale",
  by the store date (or the cover date, when that's a whole date).
- **search**: Mylar3's ComicVine search, marking what's already in Mylar3.
- **request**: adds the series to Mylar3; whether it then searches for the
  issues is Mylar3's own setting. A request shows as on its way until every
  issue is on hand. A series already there isn't added again.
- **lookup**: a series of its, or one its search found in the last hour, as
  the search showed it: what a request is checked against a user's limits by.
- **history**: Mylar3's snatches and imports (`grabbed`, `imported`,
  `failed`). Mylar3 records these in its server's local time, read as UTC.
- **media.remove**: removes a series (`delComic`), with its folder unless
  told not to, emitting `media.removed`.
- **problem.report**: for an issue, Mylar3 marks it wanted and searches for
  it (`queueIssue`). A report on a whole series isn't handled: Mylar3
  searches for one series' issues only with everything wanted.
- A **series** dataset and a missing-issues-by-publisher report.

A series' id is its ComicVine volume id. Reading the library and the
calendar asks Mylar3 for each series' issues, a few at a time; a series
whose issues it doesn't give fails the answer, rather than showing none.

Verified against mocks of Mylar3's API, shaped by its source.

## Covers

A series' cover is Mylar3's own copy (`getArt`), streamed through
`/v1/images` (`series/<id>`), on the library, the calendar and a search
result Mylar3 has. A search result it hasn't has no cover of its own: an
`artwork` provider for `comicvine` gives it.

## Settings

Set in the plugin's environment, or by an admin in **Plugins → Mylar3** in
the app.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_MYLAR3_INTEGRATION_URL` | required | Mylar3 as the plugin reaches it, with its HTTP root if it has one, e.g. http://mylar3:8090 |
| `apiKey` | `PALANTARR_MYLAR3_INTEGRATION_API_KEY` |  | Mylar3: Settings, Web Interface, API (enable it, then generate a key) (secret). |
| `publicUrl` | `PALANTARR_MYLAR3_INTEGRATION_PUBLIC_URL` |  | Mylar3 as a browser reaches it, for links |

Plus every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `mylar3-integration`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
