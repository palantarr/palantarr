# Kapowarr integration

Part of [Managing plugins](../../../docs/administering/plugins.md).

Your [Kapowarr](https://github.com/Casvt/Kapowarr)'s comic volumes, as the
`comic` media type. It speaks Kapowarr's API (`/api`, keyed by
`api_key`): palantarr asks the plugin, the plugin asks Kapowarr.

## What it offers

- **library**: every volume in Kapowarr, with its cover and the fields
  `publisher` (a tag), year, volume, issues, issues on hand and missing, and
  monitored. Available
  means Kapowarr has some of its issues.
- **lookup**: one volume, with its issues as parts and their files (named
  within its folder, each holding its issues). Kapowarr doesn't keep the
  release a file came from.
- **calendar**: monitored volumes' issues released in the range. A volume
  whose issues Kapowarr doesn't give fails it, rather than showing none.
- **search**: Kapowarr's ComicVine search, marking what's already in
  Kapowarr.
- **request**: adds the volume, monitored (every issue, and new ones), to
  the root folder, and searches for it. A request shows as on its way until
  every issue is on hand. A volume already there isn't added again.
- **queue**, **history** (`imported`, `failed`), **media.remove** (with its
  folder unless told not to, emitting `media.removed`).
- **problem.report**: Kapowarr searches again: for the volume (its
  `auto_search` task), or for the issue the report names (`auto_search_issue`).
- A **volumes** dataset and a missing-issues-by-publisher report.

A volume's id is its ComicVine volume id, tagged as `comicvine` so other
comics plugins' copies merge with it. Covers need Kapowarr's API key, so
the plugin streams them; the key never reaches the browser. A search
result Kapowarr hasn't has no cover of its own: an `artwork` provider for
`comicvine` gives it.

Kapowarr 1.2 or newer: one volume is asked for by its ComicVine id, which
an older one reads as a title.

Verified against mocks of Kapowarr's API, shaped by its source.

## Settings

Set in the plugin's environment, or by an admin in **Plugins → Kapowarr**
in the app.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_KAPOWARR_INTEGRATION_URL` | required | Kapowarr as the plugin reaches it, with its URL base if it has one, e.g. http://kapowarr:5656 |
| `apiKey` | `PALANTARR_KAPOWARR_INTEGRATION_API_KEY` |  | Kapowarr: Settings, General, API key (secret). |
| `publicUrl` | `PALANTARR_KAPOWARR_INTEGRATION_PUBLIC_URL` |  | Kapowarr as a browser reaches it, for links |
| `rootFolder` | `PALANTARR_KAPOWARR_INTEGRATION_ROOT_FOLDER` |  | Where requested volumes go, by path or id; Kapowarr's first if unset |

Plus every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `kapowarr-integration`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
