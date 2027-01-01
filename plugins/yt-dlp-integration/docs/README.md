# yt-dlp integration

Reusable video and audio downloader backed by [yt-dlp](https://github.com/yt-dlp/yt-dlp), offering brokered `download.submit`, `queue` and `download.remove` capabilities (tagged `"media-page"`, a media site's page).

## What it provides

- **Brokered `download.*` + `queue` (`tag: "media-page"`)**: accepts video/audio URLs from `youtube-integration` or any other source plugin, enforces strict URL validation (only `http://`/`https://`, refuses leading `-` CLI option injection, passes `--` before the URL), and tracks job status in the plugin store.
- **Search (`video`)**: a URL typed into search is read by yt-dlp (`--flat-playlist --print`, a line of JSON for each video) and shown as requestable videos, only when its host is in `allowedHosts` (blank: search reads nothing) and resolves to the public internet, never this machine or a private network; a probe that runs past its deadline is killed.
- **Where yt-dlp connects**: every run, search and download, goes through a proxy that resolves each connection itself, the first and every redirect's, and reaches public addresses only, so a name that resolves elsewhere when yt-dlp connects (DNS rebinding) reaches nothing: the plugin's own, or the launch's where the desktop app's server runs it.
- **Event bus notifications**: emits `download.completed` and `download.failed` events when jobs finish.
- **Home widget (`yt-dlp downloads`)**: displays active download count and status tone.
- **`downloads` dataset & canned report**: exports job history and a **yt-dlp downloads by status** report for **Reports**.
- **Doctor check (`binary`)**: verifies that `yt-dlp --version` executes cleanly, here or, hosted, through the server's launcher (saying what isn't approved, or that there's no launcher), and says when it's over 90 days old.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `downloadDir` | `PALANTARR_YT_DLP_INTEGRATION_DOWNLOAD_DIR` | `/media/downloads` | Destination directory on the shared media volume, each download in its category's folder |
| `ytDlpBin` | `PALANTARR_YT_DLP_INTEGRATION_YT_DLP_BIN` | `yt-dlp` | Executable name or absolute path of yt-dlp |
| `format` | `PALANTARR_YT_DLP_INTEGRATION_FORMAT` | `bestvideo+bestaudio/best` | Format string passed to yt-dlp -f |
| `maxConcurrent` | `PALANTARR_YT_DLP_INTEGRATION_MAX_CONCURRENT` | `2` | Maximum active yt-dlp downloads at once (1–16) |
| `allowedHosts` | `PALANTARR_YT_DLP_INTEGRATION_ALLOWED_HOSTS` |  | Optional comma-separated hostname allowlist (blank allows any HTTP/HTTPS host to download from; search reads only URLs on these hosts) |

## Programs it runs

It declares three programs (`programs` in its manifest):

| Program | What for | Approved as |
| --- | --- | --- |
| yt-dlp | Downloads (`download`), reads a URL for search (`probe`), and its version for the Doctor (`version`) | `runs.yt-dlp` |
| ffmpeg | Merges a download's separate video and audio; yt-dlp runs it | `runs.ffmpeg` |
| deno | Runs the JavaScript YouTube's pages need; yt-dlp runs it | `runs.deno` |

It runs them two ways, with the same arguments: the declared templates
filled with the same values.

- **Its own image** (a container): yt-dlp, ffmpeg and deno are in it,
  each a pinned release held to its SHA-256, and it runs them itself,
  found on its `PATH`.
- **Hosted** (a WebAssembly component, which runs no process): through
  the server's launcher, only a [desktop app](../../../docs/administering/desktop.md#desktop-app)'s
  server. A submitted download is launched there and the `queue` job
  follows it until it ends, its progress shown as yt-dlp reports it
  (each run following for up to 45 seconds, the next taking over);
  removing it stops it. Without a launcher, or before an admin approves
  each program, a download, a search and the Doctor check fail saying
  so, and what to approve where.

On a desktop, on **Plugins → yt-dlp integration**, approve each program
([Programs](../../../docs/administering/plugins.md#programs)) and set
**Download directory**. Each program may be approved with no path: the
server fetches the release this plugin names for that machine (its SHA-256
and size checked) and keeps it, unpacking ffmpeg and deno from their
archives. Pinned, each held to the SHA-256 and size its release publishes:

- yt-dlp 2026.12.12, its single-file builds
  ([releases](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12)).
- ffmpeg 8.1 (`n8.1.3-1018-g945159fc5b`, GPL), BtbN's static builds for
  Windows and Linux on x86_64 and arm64, which
  [ffmpeg.org](https://ffmpeg.org/download.html) links: the month's build
  `autobuild-2026-11-30-12-45`, kept two years
  ([release](https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-11-30-12-45)),
  `bin/ffmpeg` from each. None for macOS: give its path.
- deno 2.9.8, the image's, its own zip per platform
  ([release](https://github.com/denoland/deno/releases/tag/v2.9.8)).

### A newer yt-dlp

Sites change under a pinned yt-dlp, YouTube's most often. A download or
search that fails for it says a newer yt-dlp is needed and where to give
one; one that worked with formats missing says so beside it. It's never
updated by itself:

- **Its own image**: update the plugin, or set **yt-dlp binary** to the path
  of a newer one in the container (mounted there).
- **Hosted**: update the plugin, or on its page **Revoke** yt-dlp, give a
  newer one's path and **Approve**.

### What a launch may do

Launched, a download writes only under that
folder, in a listed format (`bestvideo+bestaudio/best`, `best`,
`bestaudio/best`), from a URL, with the approved ffmpeg and deno.
