# The dev loop

Part of the [documentation](../../README.md).

For working on palantarr itself.

Every text file is LF, on every checkout (`.gitattributes`,
`.editorconfig`); `.github/scripts/check-lf.sh` says which aren't, and CI
runs it on Linux, and with the tests on a Windows checkout before a release's
images (`rust-windows`, on version tags). An older Windows clone refreshes with
`git rm -r --cached -q . && git reset --hard` on a clean tree.

## Local Kubernetes (minikube)

Runs the same container images and Helm charts that ship:

```sh
./palantarr.sh up              # build -> minikube -> helm install -> open http://palantarr.localhost
./palantarr.sh start           # resume the stopped minikube cluster and reopen the port-forward
./palantarr.sh reload <name..> # rebuild, load and roll out one or more images (server, web, <plugin>)
./palantarr.sh verify          # the same in a throwaway namespace, asserted over HTTP and in a browser, then removed
./palantarr.sh verify --media  # the same, its media fetched from none
./palantarr.sh verify --gateway # the same, through a Gateway API implementation
./palantarr.sh status          # what's running
./palantarr.sh down            # remove it (--clean also stops minikube)
./palantarr.sh android         # an Android APK, built in a container (--release: as shipped, arm64)
./palantarr.sh android-run     # that APK on an emulator, as the server: /healthz and its foreground service checked
```

`android-run` uses the Android SDK at `ANDROID_HOME` (its `emulator`,
`platform-tools` and an AVD, an x86_64 `google_apis` image): it boots the
AVD headless (`-gpu host`: the software renderers crash the emulator once
the WebView draws) unless adb already has a device, installs the APK,
writes the server choice before launch (`run-as`, debug builds) and grants
notifications, reads the embedded server's address from logcat, checks
`/healthz` through `adb forward` and that the serving foreground service
runs, prints the app's `VmSize`/`VmRSS`, and shuts down an emulator it
booted.

Requires `docker`, `minikube`, `helm` and `kubectl`. It uses its own minikube
profile (`palantarr`) and passes the kube context on every command, so it
never touches your active cluster. One `up`, `reload`, `verify` or `down` runs at a
time per profile: a second refuses until the first is done.

The store's schema is edited in place, so a server that refuses its
store as predating an edit has its data reset by `up` and `deploy`.

### Kept current on every commit

With the repository's hooks on (`git config core.hooksPath .githooks`),
each commit to `main` redeploys the stack in the background
(`./palantarr.sh deploy`): built from that commit, not the working tree, so
it never ships uncommitted edits. It waits its turn behind a running `up` or
`verify`, commits that land together deploy once (the newest), and with
minikube stopped it does nothing. Its output is in
`$TMPDIR/palantarr-deploy.log`.

The hook also runs `./palantarr.sh sweep`: cargo never deletes an old copy
of anything from `target/` (each feature set, each `Cargo.lock` change
leaves one), so past `PALANTARR_TARGET_MAX_GB` (about two full builds)
it clears `target/`, never while cargo is running.

```sh
git config palantarr.deployOnCommit false   # turn it off
git config palantarr.deployPath <dir>       # put <dir> on its PATH (e.g. where helm is)
```

Log in as `admin@example.com` (admin) or `user@example.com` (user), password
`password`: the local stack bundles Dex with those accounts, and `up` seeds
their settings from `deploy/seed/*.json` (merging so local edits are kept).
`up` runs every plugin in the repository but the demo plugins (they're the
Pages demo's, and `verify`'s), so the store, the Doctor and the docs show
them all; `verify` runs only the ones it asserts.

### Real media

The stack runs real public-domain media through the whole loop:
`deploy/dev/media.json` names the plugins its loop runs, the settings they
start with (stored where nothing is), the titles requested (each from a
plugin, with the plugins it `needs`, the `parts` it means and a pattern its
`file`'s path must match to count as held; one with
no `item_id` is only listed, as an open directory's file is), and how long they may take
(`within`, seconds). `verify` runs a title's plugins only where what it needs has its
settings given here. `assert_media`, run by `up` and
`verify`, approves what every running plugin asks for (so no screen
waits on an admin), then asks for each title through the server as the
admin would. `up` then says which are held yet and
goes on; `verify` waits until each is in its plugin's library, available,
within the bound. One not held says where its request stands and what
each downloader (its `downloads` dataset) is doing with its media type. A title needing a plugin that isn't running or has no
settings given (a catalogue's key) is skipped, and says so. The plugins
that work on files share a volume (`palantarr-media`), kept across `up`s.
`verify`'s is a folder on the minikube node (`/data/palantarr-verify-media`)
kept between its runs, so a run fetches only what isn't there yet (the
downloaders take a file already there that is the download);
`verify --media` gives it an empty volume of its own, for the whole fetch,
before a push.

The images' compile is Docker's build cache (`palantarr-workspace-target`):
`up` builds and rolls only images whose code changed (one plugin's change,
about a minute). `docker system prune` and `docker builder prune` empty
that cache, and the next `up` compiles everything and rolls every image;
prune images, containers and volumes instead.

Each title is public domain or under an open licence, checked at its
source, never from an uploader's tag (`deploy/dev/media.json` says
where each is from): a film, a book and an audiobook; a Golden Age
comic (Hillman's *Pirates Comics* #2, 1950, among the Digital Comic
Museum's public-domain issues), fetched by Comics through the Archive as
its indexer; open-source Game Boy homebrew, ROMs to try
emulators on, by Games from the Archive's items through HTTP directory as
their indexer (sources kept out of its library): *Shock Lobster* (zlib,
IGDB naming it) and *µCity* (GPL-3.0+ code, CC BY-SA 4.0 art), which IGDB
doesn't hold, asked for as `uCity` (its author's spelling, and its ROM's
name) on the Game Boy Color, filed under each platform's folder; more
homebrew, a game for each of other platforms: from its author's
repository through HTTP directory, *Twin Dragons* (NES; zlib, its art and
music CC BY), *Beacon* (SNES; MIT, CC0 sounds), *Space Rocks* (Game Boy
Advance; MIT), *Pong* (DS; MIT), *Castle* (Nintendo 64; MPL-2.0),
*ZeroSouls* (Mega Drive; GPL-3.0) and *Tideline GT* (Master System; MIT),
and from its project's releases through the GitHub integration, *Sokoban*
(PSP), *Znax* (3DS), *Blockdude* (GameCube) and *Mazethingie* (Switch), all
MIT, and *Tunnel* (Game Gear; GPL-3.0). A game's art is its own project's,
which its source's `cover` names, written beside it on import; *Space
Rocks*, *Castle* and *Tideline GT* have none a browser shows. The rest are
open files, each picked out of an open directory by its source's `include`,
with the picture its source's `cover` names: *Pepper&Carrot*'s first episode (CC BY 4.0), Prince's
Orchestra's *Danse macabre* (Columbia, 1915, public domain) with its record's
label, the first episode of NOAA's *Weird Fins* podcast with its sea hare and
a NASA report with its first page (both public domain), and Debian 12's
netinst ISO with Debian's logo (CC BY-SA 3.0). A seeded
setting is stored only where none is, so a stack whose settings are stored
takes new sources after a reset.

A plugin's settings are its own variables (`PALANTARR_<PLUGIN>_<SETTING>`,
the ones its `values.yaml` lists), from the environment or else the
checkout's `.env`. A plugin given any is released on its own with them, its
secrets (those its `values.yaml` reads from a Secret) in a Secret of its
own. An upstream must be one the minikube node can reach; its addresses
(a name's, as this machine resolves it at `up`) are let through the
plugin's NetworkPolicy.

```sh
PALANTARR_NOTIFICATIONS_INSTANCE_NAME=home ./palantarr.sh up
```

`verify` deploys, then asserts, each a function in `palantarr.sh`:

- `assert_stack`: through the server, the demo plugins' calendar, library,
  search, requests, views and settings, the groups and age limits, the
  telemetry, and settings outliving the server's pod.
- `assert_media`: the real media, requested and held (above).
- `assert_network`: the NetworkPolicies, from inside the cluster.
- `assert_installer`: the plugin installer's admission policy, as its
  account would be held to it (a server-side dry run).
- `assert_login`: through the ingress, as a browser, the command line and
  an e-reader sign in; a client's user headers don't reach the server,
  and the grant URLs do without the login.
- `assert_apps`: with no login, the page to get the app from lists the
  deployment's files, and one downloads as listed (stand-ins, made for the
  run).
- `assert_restore`: a backup restored onto a new install (the namespace
  removed and made again).
- `assert_browser`: the [browser specs](browser-tests.md), the stack's and
  each plugin's, signed in through the ingress.

The cluster gets 4 CPUs, 16 GiB and 250 pods (`PALANTARR_MINIKUBE_CPUS`,
`PALANTARR_MINIKUBE_MEMORY` in MB, `PALANTARR_MINIKUBE_PODS`): enough for the
stack and `verify`'s copy at once. minikube can't resize a cluster, so `up`
warns about a smaller one; recreate it with `minikube -p palantarr delete`.

The profile runs Calico, which enforces NetworkPolicy, for
`assert_network`. A profile made without it gets a warning: recreate it
(`minikube -p palantarr delete`, then `up`).

The ingress is forwarded to `127.0.0.1:$PALANTARR_HTTP_PORT` (80), and left
running until `down`. On another port the address carries it
(`http://palantarr.localhost:8088`), and so do the login's redirects (the
chart's `ingress.publicUrl`).

### Its variables

| Variable | Default | |
|---|---|---|
| `PALANTARR_PROFILE` | `palantarr` | The minikube profile, and the kube context used |
| `PALANTARR_NAMESPACE` | `palantarr` | `up`'s namespace (`verify` uses `palantarr-verify`) |
| `PALANTARR_HOST` | `palantarr.localhost` | `up`'s host (`verify` uses `palantarr-verify.localhost`) |
| `PALANTARR_HTTP_PORT` | `80` (`8090` for `verify --gateway`) | Where the ingress (or Gateway) is forwarded on 127.0.0.1 |
| `PALANTARR_MINIKUBE_CPUS`, `PALANTARR_MINIKUBE_MEMORY`, `PALANTARR_MINIKUBE_PODS` | `4`, `16384`, `250` | A new profile's size (MB; less where Docker has less) and how many pods it runs |
| `PALANTARR_MINIKUBE_CNI` | `calico` | A new profile's network plugin |
| `PALANTARR_INGRESS` | `nginx` | The ingress controller: `nginx` (minikube's addon) or `traefik` |
| `PALANTARR_OBSERVABILITY` | `true` | Deploy the LGTM stack, and check telemetry reaches it |
| `PALANTARR_NO_OPEN` | | Set: `up` doesn't open a browser |
| `PALANTARR_IMAGES_FROM`, `PALANTARR_IMAGES_TAG` | | Pull built images (`ghcr.io/palantarr/images`, `sha-abc1234`) instead of building |
| `PALANTARR_CHART`, `PALANTARR_PLUGIN_CHART` | this checkout's | The charts installed: packaged ones (`dist/palantarr-1.2.0.tgz`), as CI's release check does |
| `PALANTARR_BAKE_BATCH` | `12` | Images built at once |
| `PALANTARR_REGISTRY`, `PALANTARR_TAG` | `ghcr.io/palantarr/images/`, `main` | `build`'s image names, as Compose reads them |
| `PALANTARR_TARGET_MAX_GB` | `150` | Where `sweep` clears `target/` |
| `PALANTARR_APPS` | `apps` | The folder `apps` gathers the app files into, `up` offers at `/get/` and Compose mounts ([Offering the app](../../administering/desktop.md#offering-the-app)) |
| `ANDROID_ACCEPT_LICENSES` | | `yes`, by whoever has read the Android SDK's license: `android` runs |
| `PALANTARR_ANDROID_IMAGE` | | `android` uses this build image as it is |
| `PALANTARR_ANDROID_PROJECT` | `desktop/gen/android` | The Android project whose version `android` checks: a stand-in's, in its tests |
| `ANDROID_HOME` | | The Android SDK `android-run` and `android-e2e` use |
| `PALANTARR_AVD` | `palantarr` | The AVD they boot |
| `PALANTARR_EMULATOR_GPU` | `host` | Its `-gpu`: `software` on a machine without a GPU |

Traefik on a profile of its own, beside a running stack:

```sh
PALANTARR_PROFILE=palantarr-traefik PALANTARR_INGRESS=traefik ./palantarr.sh verify
```

`verify --gateway` routes verify's stack through Gateway API instead of
the Ingresses (`ci/gateway-values.yaml`, `ingress.gateway.loginPolicy`),
beside the ingress controller, on the same profile. It installs Envoy
Gateway (pinned in `palantarr.sh`) into `envoy-gateway-system`, with the
Gateway API CRDs, and the Gateway `public` in `gateway-system`, with a
policy removing the user's headers. Both are removed after the run (about
200 MiB beside two stacks); the CRDs stay.
The login is a `SecurityPolicy` in verify's namespace. The Gateway is
forwarded to `127.0.0.1:8090` (`PALANTARR_HTTP_PORT`). The e-reader sign-in
isn't checked: a Gateway has no `auth.basicAuth.paths`.

## Local Docker Compose build

To build every image from your working tree and run on plain Docker:

```sh
[ -f .env ] || cp .env.example .env    # PALANTARR_TAG=main: the tag build gives them
./palantarr.sh build && docker compose up
```

`./palantarr.sh build <target..>` builds only those bake targets.

The live tests run the Compose stack too (Movies on a public-domain
library): [Live end-to-end tests](e2e-tests.md#the-compose-stack).

## Individual components

For fast iteration on one component (not for proving the full stack), the
server and the plugin each in a terminal with the first line:

```sh
export PALANTARR_PLUGIN_TOKEN_KEY_FILE=./keys/plugin-token-key   # made on the first start
cargo run -p palantarr-server                              # app API on :8080, plugin API on :8081
PALANTARR_PLUGIN_TOKEN="$(cargo run -p palantarr-server -- plugin-token demo-books)" PORT=8082 \
  PALANTARR_SERVER_URL=http://localhost:8081 PALANTARR_PLUGIN_URL=http://localhost:8082 \
  cargo run -p palantarr-plugin-demo-books                 # registers on :8081, off until switched on
```

The database is in memory unless `PALANTARR_DATA_DIR` is set, which needs
`PALANTARR_SECRET_KEY_FILE` too (made as the other is).

The web app (`web/`) is plain static files: serve the folder with any HTTP
server and point it at a running server in Settings, or open `app.html?demo=1`
([the demo](browser-tests.md#the-demo)).

## The desktop app

The desktop app (`desktop/`, Tauri) wraps `web/` in a native window and,
when its first-run choice is "this device is the server", runs a server of
its own beside it, started as the server starts (a client runs none). The
choice is `device.json` in its data folder: delete it to be asked again.

```sh
cd desktop && cargo tauri dev     # requires the Tauri CLI: cargo install tauri-cli
```

## Before a push

`./palantarr.sh check [job..]` runs CI's checks as CI runs them
(`.github/scripts/ci.sh`, which `ci.yml` calls too): `web`, `charts`,
`supply-chain` and `rust` (the lints, the tests under `crap.sh`, the Wasm
plugins, the reference pages and the conformance run), and `desktop`, the
app's lints and tests, which CI's machines lack the webview for; on a machine
that isn't Linux, its tests run again on Linux, in the image that builds its
AppImage. Plain `cargo test`
is the default members, as CI's; the live suite is run by name
([Live end-to-end tests](e2e-tests.md)), though the check compiles it, on
Linux too, with every other member but the app's crates
(`.github/scripts/lib/members.mjs`). The stack itself is `verify`.

`./palantarr.sh check --changed [<base>]` runs what a change since `<base>`
(`origin/main`), committed or not, can affect, as CI does on a push. That is
the crates changed, those built on them, and those whose code or tests read a
file that changed outside them (`.github/scripts/lib/affected.mjs`): they
alone are linted and tested, and hold their CRAP scores. What every crate is
built or checked with, and any file the script doesn't understand, affects
them all. `rust-plugins`, which compares files across the repository with what
the plugins say, always runs.

CI compares a push to main with the last commit whose run passed there
(`last-tested.sh`), and shares the tests between machines (`members.mjs`),
whose coverage is scored together. Until the version a commit says is
tagged, it's tested whole: a release is made from it.

`charts` also holds the documentation's fenced examples to the code
(`check-doc-examples.mjs`, whose header says how): each page read from its
top, its Compose, Helm and Argo CD examples rendered with only what it has
set by then. One that can't be checked says why on its fence
(```` ```sh unchecked: why ````).

CI runs the stack checks (`verify`, `check-compose-stack.sh`, and
`check-app-login.sh`: two devices of one user behind the bundled Dex) on
version tags, and otherwise only for a change to what deploys
(`code-changed.sh`'s `deploy`: the charts, Compose, the image builds,
`palantarr.sh`): on the images it pushed, a pull request's on images built
from the workspace job's cache. A
tag's `verify` installs the packaged charts (`PALANTARR_CHART`), which
`publish-charts` then pushes as they are; `package-charts` first holds
each pinned digest to the commit's image `verify` runs
(`check-chart-pinned.sh`). A tag's Compose check runs the release's bundle
with its default plugins: each installs from the pinned index, verified,
and registers.

## Releasing

Push the commit that sets the version (`Cargo.toml`, the charts) to main,
then tag it `vX.Y.Z`. Main's run of that commit tests everything, publishes
each image and Wasm component as `sha-<commit>`, and ends with the job
`tested-in-full`. The tag's run waits for that job (`built-on-main.mjs`),
then:

1. publishes main's images and components as the version's, rebuilding none
   (`promote.mjs`);
2. builds the images that are the release's own, from main's binaries: those
   that say their version or carry the registry index (`plugins.sh
   matrix-stamped`), the index pinned to the digests of step 1;
3. packages the charts and runs the stack checks on them, and builds the
   apps beside those;
4. publishes the charts, then the GitHub release with the Compose bundle,
   then the apps.

A promoted image is main's manifest with the version added to it, so its
digest is its own and its layers are main's. Its signature binds the
version: a server reads the first signature a digest has, and main's says
`main-<commit>`.

A tag whose commit has no such job in main's run (it failed, or the commit
didn't set the version) is tested and built by its own run.

## The riskiest functions

`bash .github/scripts/crap.sh [--top N | --json]` ranks functions by
complexity against test coverage (`cargo test`, in containers): where a
change most needs a test first.

CI runs it with `--check`: no function's score rises past its line in
`.github/crap.json`, and one not there stays under 30. A score that falls
fails too, until `--update` writes it down, so the baseline only shrinks.
Functions are matched by crate and name, so one moved within its crate
keeps its score.

## Copy-paste

`bash .github/scripts/clones.sh` finds clones of 60 tokens or more in the Rust
and the web's JS (jscpd, in a container; tests and fixtures aside) and holds
them to `.github/clones.json`: a new clone fails, and so does one fixed but
still listed. After fixing one, `--update` rewrites the baseline; it never
takes a new clone in. Fix a clone with a shared function, a trait, a generic
or a library crate (principle 11), not by renaming one copy.

## Failures that say nothing

`node .github/scripts/silent-failures.mjs`, in `web`, finds a failure that's
caught and neither shown nor logged (principle 12): in the web app and the
plugins' screens, and in the Rust that calls a disk, a network or the store.
Its header lists what it looks for. Show it with a way to try again
(`failed()`, `readAll()`), or log it. A temporary file of our own goes by
`palantarr_sdk::disk::discard`, which logs one that stays. One that's right to
pass over says why there or on the line above:

```js unchecked: a line of any screen
const body = await res.json().catch(() => ({})); // told: by its status, below
```

Any not yet gone through are in `.github/silent-failures.json`: a new one
fails, and so does one fixed but still listed. `--list` says where they are,
and `--update` rewrites it after fixing some, never to take a new one in.

## Time limits in tests

`node .github/scripts/short-limits.mjs`, in `web`, finds a Rust test that gives
what's meant to come less than a minute: a busy machine is slow, not wrong.
Use `palantarr_sdk::testing`'s `comes`, `eventually` or `COMES_IN`; a folder
that doesn't answer is its `Hung`, released when told. What isn't meant to
come is waited for as short as it likes. One that's right to be short says why:

```rust unchecked: a line of any test
// short: under the launcher's own five seconds
```

## Observability, logging & local Grafana

`palantarr-server` and every native Rust plugin share `palantarr_sdk::telemetry`,
exporting traces, metrics, and logs over OTLP/HTTP whenever
`OTEL_EXPORTER_OTLP_ENDPOINT` is set (see [Monitoring & observability](../../administering/monitoring.md)).

### Log level conventions

- `error`: something failed and a user or admin sees it.
- `warn`: degraded but working (a plugin failing in a fan-out, a quiet plugin, a fallback).
- `info`: lifecycle and startup events (start, registration, effective non-secret config).
- `debug`: per-request decisions (plugins queried, policy evaluations, cache hits, heartbeats).
- `trace`: payload shapes and sizes, redacted.
- `target: "audit"` at `info` (always on): admin actions (`actor`, `action`, `target_kind`, `target_id`, `detail`).

Set per-crate verbosity with `RUST_LOG` (e.g.
`RUST_LOG=palantarr_server=debug,palantarr_plugin_palantarr_requests=trace`) and switch
stdout to JSON with `PALANTARR_LOG_FORMAT=json`. Never log secrets, tokens,
keys, passwords, grants, cookies, or `X-Auth-Request-*` values; the redaction
layer strips sensitive field names automatically.

### Local Grafana (LGTM)

- On minikube, `./palantarr.sh up` deploys `grafana/otel-lgtm` and exposes
  Grafana at `http://grafana.palantarr.localhost` (`admin` / `admin`) with the
  provisioned **palantarr — Overview** dashboard.
- On Docker Compose, add `compose.dev.yaml` (`-f compose.yaml -f
  compose.dev.yaml`) with `OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-lgtm:4318`,
  then open `http://localhost:3000`.
- Traces are kept for a day, in blocks small enough for its memory
  (`deploy/observability/tempo.yaml`).
