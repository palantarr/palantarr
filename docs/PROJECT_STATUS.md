# Project status

What palantarr has, and how each part is checked. Part of the
[documentation](README.md); what's next is in the [Roadmap](ROADMAP.md),
and engineering tasks are in the [Backlog](BACKLOG.md).

palantarr is experimental. It hasn't been run against a large real
library.

## Last run

By hand, on one machine; a later commit isn't covered until it's run again.

| What | Commit | When | Result |
|---|---|---|---|
| Every check CI has (`./palantarr.sh check`) | a76e445d | 2026-12-29 | Passed |
| The deployed stack with real media (`./palantarr.sh verify --media`) | a76e445d | 2026-12-29 | Passed, 274 browser specs; the specs marked `fixme` aren't written |
| Films and TV, from request to watching, through outages (`./palantarr.sh films-and-tv`) | a76e445d's code, before it was committed | 2026-12-29 | Passed, 18 steps |
| The live tests against each upstream (`tests/e2e-integration`) | | | Not run on this code |
| The Android app's journeys (`./palantarr.sh android-e2e`) | 4f958058 | 2026-12-28 | Passed, 11 journeys on the x86_64 emulator, the server from an earlier commit |

## Features

- **The plugin contract** ([contract](developing/plugins/contract.md)):
  plugins register, declare what they offer and need, and serve the `v1`
  paths. Checked by the SDK's tests ([protocol](../crates/sdk/tests/protocol.rs),
  [reference](../crates/sdk/tests/reference.rs)) and the server's
  ([plugin ids](../crates/server/tests/plugin_ids.rs)).
- **Merged views**: calendar, library, search and artwork, across every
  plugin that offers them, a failing plugin reported beside the rest.
  Checked by fake plugins through a real server
  ([calendar](../crates/server/tests/calendar.rs),
  [media](../crates/server/tests/media.rs),
  [artwork and merging](../crates/server/tests/artwork_and_merging.rs),
  [library pages](../crates/server/tests/library_page_corpus.rs)).
- **The plugin port**: a key per plugin, and short-lived grants to act for a
  user. Checked by [plugin API](../crates/server/tests/plugin_api.rs) and
  [plugin connect](../crates/server/tests/plugin_connect.rs).
- **Plugin settings, secrets and storage**
  ([settings and storage](developing/plugins/settings-and-storage.md)).
  Checked by [plugin settings](../crates/server/tests/plugin_settings.rs)
  and [plugin store](../crates/server/tests/plugin_store.rs).
- **Permissions** ([security](administering/security.md)): what a plugin may
  do for a user, and the capabilities it may call, as an admin approves.
  Checked by [plugin permissions](../crates/server/tests/plugin_permissions.rs).
- **The broker, events and jobs**: capability calls between plugins,
  events to subscribers and browsers, scheduled jobs. Checked by
  [broker and events](../crates/server/tests/broker_and_events.rs) and
  [live events](../crates/server/tests/live_events.rs).
- **Policies** ([age restriction](../plugins/age-restriction/docs/README.md)):
  every merged answer and request filtered. Checked by
  [policy](../crates/server/tests/policy.rs) and, with the real plugin,
  [stack policy](../tests/stack/tests/policy.rs).
- **Requests** ([requests](../plugins/palantarr-requests/docs/README.md)).
  Checked by the real plugin through a real server
  ([requests](../tests/stack/tests/requests.rs),
  [auto-approve](../tests/stack/tests/requests_auto_approve.rs)).
- **Views, fills, datasets and reports**
  ([UI and contributions](developing/plugins/ui-and-contributions.md)).
  Checked by [contributions](../crates/server/tests/contributions.rs) and
  [stack reports](../tests/stack/tests/reports.rs).
- **Frontends and public pages**. Checked by
  [frontends](../crates/server/tests/frontends.rs) and
  [public frontends](../crates/server/tests/public_frontends.rs).
- **Downloads to a client**. Checked by
  [downloads](../crates/server/tests/downloads.rs).
- **Branding and themes** ([theming](developing/theming.md)). Checked by
  [branding](../crates/server/tests/branding.rs).
- **Plugins inside palantarr** ([deployment modes](administering/deployment-modes.md)):
  WebAssembly components in the server. Checked by real components in
  [Wasm host](../tests/stack/tests/wasm_host.rs).
- **The Kubernetes installer**. Checked against a fake Kubernetes API
  ([installer](../crates/server/tests/k8s_installer.rs)).
- **Signing and screen trust**
  ([security](administering/security.md#signing--supply-chain-verification)).
  Checked by [signature cases](../crates/server/tests/signature_cases.rs)
  and [plugin trust](../crates/server/tests/plugin_trust.rs).
- **Login and groups** ([users and login](administering/users-and-login.md)).
  Checked by [auth](../crates/server/tests/auth.rs),
  [users](../crates/server/tests/users.rs) and `verify`'s login
  assertions.
- **Storage**: SQLite, with backup and restore. Checked by the store's tests
  ([backup](../crates/store/tests/backup.rs)).
- **The Doctor**. Checked by [doctor](../crates/server/tests/doctor.rs).
- **Observability** ([monitoring](administering/monitoring.md)). Checked by
  [observability](../crates/server/tests/observability.rs).
- **Native managers** ([plugin maturity](#plugin-maturity)): Movies, TV,
  Games and Comics, with Wanted, Quality and the
  [Inbox](../plugins/inbox/docs/README.md). Checked by each plugin's own
  tests and corpora (release names, files, upstream answers), in its
  folder; by the real plugins through a real server
  ([managers' tests](../tests/managers/tests): import, recovery, the Inbox,
  Wanted); and by the live suite
  ([E2E](developing/palantarr/e2e-tests.md)) against real catalogues and
  sources: Movies on four generated files and one Internet Archive
  download (`movies_library`), and Movies, TV, Games and Comics
  identifying real files (`identify_films`, `identify_series`,
  `identify_games`, `homebrew_roms`, `public_domain_comics`). No outside
  download client or media server has been in their loop.
- **Integrations**: listed with their maturity [below](#plugin-maturity).
  Checked by each plugin's recorded upstream answers and, for most, the
  live-container suite ([E2E](../tests/integrations-live)).
- **Deployment** ([setup](administering/deployment-modes.md)): images, Helm
  charts, Compose and the desktop app. Checked by `./palantarr.sh verify`
  (the shipped images and charts, asserted over HTTP and in a browser), the
  chart checks in `.github/scripts/`, and CI's Compose stack.
- **The app** (`web/`): tested lightly, on purpose
  ([web tests](../web/tests), [browser tests](developing/palantarr/browser-tests.md)).

## Plugin maturity

How far each plugin is proven, by what's been run against it: its `status`
in `registry/index.yaml`, shown on the Plugins page and written into the
table below (`node .github/scripts/registry-index.mjs`).

- **In use**: someone runs it for real, on their own upstream and media. A
  plugin is marked in use only when someone who runs it says so.
- **Tested against its upstream**: the live suite
  ([E2E](developing/palantarr/e2e-tests.md)) runs it against the real
  upstream, in a container or at its public API. A native plugin has no
  upstream of its own: its upstream is what it reads and fetches (real
  files, catalogues and download sources), and the live suite runs its
  loop on them ([Native managers](#features)).
- **Tested in the deployed stack**: not in the live suite;
  `./palantarr.sh verify` exercises it on the shipped images and charts.
- **Prototype**: unit tests, recorded or mocked upstreams, and the stack
  tests (`tests/stack` and the groups') only.

A plugin is graded tested against its upstream exactly when the live
suite runs it (mounts it, or lists it in a Compose test's `PLUGINS`);
`.github/scripts/check-maturity.mjs` holds the index to that, and this
table to the index.

| Maturity | Plugins |
|---|---|
| In use | none |
| Tested against its upstream | `archive-org-integration`, `audiobookshelf-integration`, `bazarr-integration`, `comicarr-integration`, `emby-integration`, `grimmory-integration`, `gutenberg-integration`, `igdb-integration`, `jellyfin-integration`, `komga-integration`, `kubernetes-integration`, `librivox-integration`, `lidarr-integration`, `metube-integration`, `navidrome-integration`, `palantarr-comics`, `palantarr-games`, `palantarr-http-directory`, `palantarr-http-download`, `palantarr-movies`, `palantarr-quality`, `palantarr-requests`, `palantarr-tv`, `palantarr-videos`, `paperless-integration`, `prowlarr-integration`, `qbittorrent-integration`, `radarr-integration`, `readarr-integration`, `reports`, `romm-integration`, `sabnzbd-integration`, `seerr-integration`, `sonarr-integration`, `suwayomi-integration`, `tmdb-integration` |
| Tested in the deployed stack | `age-restriction`, `calendar`, `demo-books`, `demo-manga-comics`, `library`, `registry`, `search` |
| Prototype | `activity`, `coverartarchive-integration`, `custom-css`, `dashboard`, `demo-films-music`, `demo-games`, `demo-sessions`, `device-sync`, `docker-integration`, `dolphin-integration`, `emulatorjs-integration`, `github-integration`, `homepage-integration`, `inbox`, `kapowarr-integration`, `kavita-integration`, `llm`, `mangadex-integration`, `mylar3-integration`, `newznab-integration`, `notifications`, `openlibrary-integration`, `opensubtitles-integration`, `palantarr-fingerprinter`, `palantarr-nfo`, `palantarr-opds`, `palantarr-player`, `palantarr-reader`, `palantarr-wanted`, `plex-integration`, `rclone-integration`, `srrdb-integration`, `vlc-integration`, `youtube-integration`, `yt-dlp-integration` |

## Tests

What the tests cover; [Plugin maturity](#plugin-maturity) says which
plugins have met their real upstream.

- `cargo test`: each crate's and plugin's unit tests, and the server's
  (`crates/server/tests`), fake plugins through a real server.
- Real plugins through a real server, in one process (`tests/stack`,
  `tests/managers`, `tests/players`, `tests/integrations`): the server's own
  tests use fake plugins only.
- Upstream-answer corpora for the integrations whose upstream runs in a
  container (`plugins/<name>/tests/upstream/`): their real answers,
  recorded from seeded containers by `tools/record-upstream.sh`, served
  back to each plugin's unit tests.
- Opt-in live containerized E2E suite (`tests/integrations-live`, `tests/managers-live`,
  `.github/workflows/e2e-integration.yml`) validating integrations against real
  upstream containers, seeded with data where the suite asserts it.
- Supply-chain & web CI: `cargo deny`, `cargo audit`, `helm lint` across modes,
  `node --check` on all shell and plugin UI scripts, and the checks in `.github/scripts`.
- `./palantarr.sh verify`: the shipped images and charts in a throwaway
  minikube namespace, asserted over HTTP (`verify` in
  `palantarr.sh`).

## Known gaps

- **Contract-level library paging**: `/api/v1/library/page` pages results for
  the browser and keeps each plugin's library once for the users it answers
  alike, within a bound (`MediaCache`: a
  lifetime a plugin may declare, write invalidation, refreshed behind and
  kept while its plugin fails), but a changed library is still fetched
  whole via the `library` service (`304` when unchanged) rather than
  k-way paged queries.
