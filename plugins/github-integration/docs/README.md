# GitHub integration

Part of [Managing plugins](../../../docs/administering/plugins.md). Source:
`plugins/github-integration`.

Makes the files of chosen GitHub projects' releases available to managers. It
answers `indexer.search` (tags `http`, `https`) with direct links, fetched by
an HTTP downloader such as `palantarr-http-download`. It reads only the
projects listed: it never searches GitHub.

## Projects

Each entry of `projects`:

| Field | What it is |
| --- | --- |
| `repository` | `owner/name`, or its address on GitHub |
| `media_type` | What its files are: managers of that type are offered them |
| `title` | The one title all its files are. Empty, each file goes by its own name |
| `include` | Only files whose name matches one of these, separated by commas (`*` any run, `?` any one character, in any case). Empty, every file |
| `cover` | Its files' cover: the path of an image in the repository. Empty, none |
| `prereleases` | Its pre-releases' files too |

Set `title` for a project that is one title under several file names: its
`N64_Waternet.z64` in release `v1.1` is offered as
`Waternet (v1.1) [N64_Waternet].z64`, which a manager reads as Waternet.
Leave it empty where each file is a title of its own, such as a book per
release.

A `cover` is streamed from the repository when a manager importing one of
its files asks for its art, never kept here.

**Test** on an entry says how many files it offers. The project listed by
default is [Waternet](https://github.com/joyrider3774/waternet_embedded), a
game under the MIT licence; remove or replace it like any other. Check a
project's licence before you list it.

## Request limit

GitHub limits requests an hour, and allows more with a token
([its limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)).
A project's releases are read once an hour at most, and the last ones read
stand for a day while GitHub fails or the limit is spent. The **GitHub
reachable** check says how many requests are left, and spends none.

The token is sent only to the API, never with a file's download: a private
project's files are listed but can't be fetched.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `projects` | `PALANTARR_GITHUB_INTEGRATION_PROJECTS` | `[{"cover":"metadata/boxart.png","include":"GBA_*.gba, N64_Waternet.z64, NDS_*.nds, PSP_*.PBP","media_type":"game","repository":"joyrider3774/waternet_embedded","title":"Waternet"}]` | The GitHub projects whose releases' files managers can fetch. |
| `token` | `PALANTARR_GITHUB_INTEGRATION_TOKEN` |  | A GitHub personal access token, read-only: for more requests an hour, and for private projects' release lists (secret). |
| `apiUrl` | `PALANTARR_GITHUB_INTEGRATION_API_URL` | `https://api.github.com` | GitHub's API, or a GitHub Enterprise Server's (https://host/api/v3) |
