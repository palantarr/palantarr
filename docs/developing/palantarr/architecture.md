# Architecture

Part of the [documentation](../../README.md).

Build principles live in `CLAUDE.md` at the repository root.

## Repository layout

| Folder | What |
|---|---|
| `assets/` | Logos and their every raster, made by `assets/icons.sh` |
| `crates/api` | What palantarr's server sends its own UI and takes from it: the admin and shell types beside the plugin contract |
| `crates/arr-client` | Shared parts of palantarr's *arr integration plugins: a client for either target, health checks, artwork, and the queue, history, removal and problem-report capabilities they answer alike |
| `crates/catalogue` | A metadata catalogue as a plugin's parts: its search, lookup, calendar, discover, artwork and images, and its manifest |
| `crates/cli` | palantarr's API from a terminal |
| `crates/comic-series` | Comic series for palantarr's comic-manager integrations: what an item and a dataset row show of a series, its subtitle and its fields, and the capabilities a manager answers brokered |
| `crates/conformance` | Checks a palantarr plugin, written in any language, against the contract over HTTP |
| `crates/corpus` | Upstream-answer corpora for palantarr plugins' tests: recorded answers served back, or a live upstream recorded through |
| `crates/demo-catalogue` | A demo plugin's catalogue: its titles and calendar events from a file, the events dated from today, and its requests kept in memory; the integration a demo plugin makes |
| `crates/device-login` | Signing in to a server behind a login without a browser of one's own: the OAuth device flow, for the CLI and the app |
| `crates/doctor` | Health-check engine: registered checks, worst-wins traffic light, self-verifying fixes |
| `crates/downloader` | Shared parts of palantarr's own downloaders: a job queue's capabilities and running, its jobs from a submission, its URL allowlist and its tally |
| `crates/emby-client` | Two kindred media servers' integrations, but for what the two differ in: listing, search, recommendations, watch state, assets, converting and rescans |
| `crates/file-ops` | Shared media file operations for palantarr plugins: same-filesystem detection, atomic imports, safe recycling, and cross-platform path templates |
| `crates/identify-hints` | An identify.hints provider as a plugin's parts: the items it knows asked about a few at once, and its manifest |
| `crates/manager` | Shared parts of palantarr's native media managers: their settings, manifest and plugin surface, scans, searches and grabs, history, catalogue lookups and events |
| `crates/media-server` | Shared parts of palantarr's media-server integrations: a server's API, its manifest and assets, discover and progress alike, and a film or series as an item |
| `crates/probe` | What a media file holds, from its headers: its duration, streams, own title and tags (Matroska, MP4, AVI, MPEG-TS and -PS, audio), an archive's entries and ComicInfo (zip, RAR, 7z), whether a disc's video can be read, and its file hash (size and first and last 64 KiB) |
| `crates/ratings` | Age ratings for palantarr plugins: the youngest age a film or TV certification suits |
| `crates/sdk` | The palantarr plugin contract, and a small runtime for plugins written in Rust |
| `crates/server` | The palantarr core: plugin registry, and the API the UI talks to |
| `crates/session-program` | For plugins whose sessions show a program they run: its wire, its stream, its process and the file it opens |
| `crates/store` | palantarr's persistence: SQLite through sqlx, migrations embedded |
| `crates/titles` | Release and file names for palantarr plugins: a film's, an episode's or a comic's name parsed, its catalogue ids and quality, and whether it names the title that's wanted; and the platforms games are for |
| `crates/xml` | XML for palantarr plugins: a feed or an upstream's answer read whole, its elements found by name, their text and attributes |
| `crates/zip-js` | The one ZIP reader palantarr plugins' browser UIs share, as JS source: an ES module, or a classic script for a worker |
| `deploy/` | Helm charts, shared container image bases, and local stack seed data |
| `desktop` | The palantarr app: the web UI in a native window, with an embedded server and Wasm plugin host on desktop and Android |
| `desktop/android` | The palantarr app's Android side: a Tauri plugin whose Kotlin library brings the manifest's permissions and network config, the serving foreground service, and HTTPS through the system's trust store |
| `docs/` | These documentation pages, also bundled into the web app |
| `examples/` | A plugin in another language (Python), held to the contract |
| `plugins/` | One folder per plugin, each movable to its own repository: its code, `values.yaml`, `Dockerfile`, screens and docs |
| `registry/` | palantarr's official plugin registry index, icons and screenshots |
| `tests/e2e-integration` | What the live tests share: upstreams in Docker containers, seeded, and plugins as processes of their own |
| `tests/greedy-plugin` | A plugin for devices that asks for everything, and says what it gets: what the tests hold a server's module to |
| `tests/integrations-live` | Opt-in live tests of the integrations' group, against each upstream in Docker |
| `tests/integrations` | The integrations' group held to the contract, each against its recorded upstream, and hosted |
| `tests/managers-live` | Opt-in live tests of the managers' group on open media, with real download clients, media servers and catalogues |
| `tests/managers` | The managers' group through a real server, in one process |
| `tests/other-library` | Another library plugin, sharing nothing with the usual one: what the tests put in its place |
| `tests/players` | The players' group through a real server, in one process |
| `tests/stack` | Real plugins through a real server, in one process: the plugins' end-to-end tests that need no containers |
| `tools/` | Scripts: benchmarks, recording upstream answers, lifting a plugin out |
| `web/` | The only UI: plain HTML, JS and CSS with no build step; demo fixtures under `web/assets/demo`, where an item from a plugin that isn't a demo one says demo |

The server compiles in no plugins and depends on none. A deployment's
[default plugins](../../administering/plugins.md#default-plugins) are
installed through the store on first start (`crates/server/src/defaults.rs`).

The server's tests use fake plugins only (`crates/server/tests`). Real
plugins through a real server are tested in `tests/stack`
(`palantarr-stack-tests`), which is also what the tests of each group of
plugins that can move out are written on: `tests/integrations`,
`tests/managers` and `tests/players`, moved with their plugins
(`tools/lift-groups.json`). Those of plugins hosted as components run with
`--features plugin-host`. A test in each keeps `registry/index.yaml`'s
`permissions` equal to each plugin's manifest, and `contract.rs` holds every
plugin that ships to the contract.

The managers' `long_run` takes each native manager through seeded runs of what people
do (scans, requests, imports, upgrades, a file picked as another title's,
files moved, renamed in their case alone or deleted by hand, a restart, a
failing disk). After each step it holds it to losing no byte of its library,
and to recycling a file only for another of its title's or because a person
asked; after each scan, to each file having a record or being named by the
scan, and being the title's it was. `.github/scripts/other-case.sh` runs a
command on a disk that takes case the other way than the system's own: CI
runs these and the file tests on both, and new seeds weekly. A failure
prints its seed and the fewest steps that show it:
`PALANTARR_LONG_RUN_SEED` runs it again, and `PALANTARR_LONG_RUN_SECS` runs
new seeds for that long. What a seed finds is kept as a fixed case, by its
steps (`tests/managers/tests/long_run.rs`). The [live tests](e2e-tests.md) take the same runs
on real media, with a real download client and media server beside.

## The web app

`web/app.js` is the shell's core: its routes, branding, the cache, plugins'
screens and fills, Home and the inspector. Each other part is an ES module in
`web/lib/`: the sidebar (`nav.js`), an item (`item.js`), plugin details
(`plugin-details.js`), the Doctor, the palette, the docs viewer, settings,
your settings, the menu, a custom frontend (`portal.js`), and Home's grid
(`home.js`), widgets (`home-widgets.js`) and their settings
(`home-config.js`). The helpers every plugin screen gets are `el.js`'s.

## Images

Each image's `Dockerfile` sits in its app's folder (`crates/server`,
`plugins/<name>`, `web`). They build on shared bases in `deploy/docker`:

| Base | What |
|---|---|
| `rust-builder` | The Rust toolchain pinned in `rust-toolchain.toml`, plus `cargo-chef` (reusable by external plugin repos) |
| `workspace-deps` | Every service's third-party Rust dependencies, compiled once: `workspace-build`'s first stages, under its ignore file |
| `workspace-build` | Every binary in the workspace, compiled once; each image copies its own. Its target directory is a build cache mount, so a local rebuild compiles only what changed |
| `runtime` | Distroless, nonroot runtime image with the build version/commit stamp |

Each Rust image's `workspace-build` is `binary-<image>`, its own binary alone
from it, so its build (and CI's image job, from the cache) pulls that and not
every binary.

`docker-bake.hcl` builds the bases, then the apps `FROM` them with no registry
in between: `./palantarr.sh build` (all images), `up` and `verify` (for
minikube), and CI (to publish) all invoke it.
