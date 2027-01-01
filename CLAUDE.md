# CLAUDE.md

How palantarr is built, and the principles to keep when changing it. The
README covers what it is.

## Build principles

### 1. The core never names a media type, or an outside tool

`crates/server` and `web` know plugins, media types, capabilities and the
shapes in `crates/sdk`: never films, books, TMDB, Radarr or any other
specific. A calendar entry is a title, a date, a label and an image; what
those mean is the plugin's business. If you reach for a media-specific
concept outside `plugins/`, it's in the wrong layer: extend the contract
instead, in terms any media type can fill in.

**No special behaviour.** A feature works the same for every library, media
type, plugin, device and program, or it isn't built. What differs between
them a plugin declares through the contract, or the user sets (a path, a
name, a layout). So:

- A request about one case (a platform list for games, a folder for one
  handheld) is built as the general mechanism, that case one use of it.
- No device's, program's or system's name or paths in the core or a generic
  plugin: a setting, whose example may be any.
- Files are moved as they are. Whether two outside programs read each
  other's isn't palantarr's concern: no compatibility checks, no conversion
  for one of them.
- This is settled: don't ask the owner whether it holds for a case, and
  don't offer the special version.

CI holds the core to it (`.github/scripts/no-special-cases.mjs`,
`outside-names.mjs`); the rest is for review.

Only an integration plugin names an outside tool it manages or reads
from: not the core, the SDK (its docs and tests use made-up names), the
shell or the charts. A generic plugin may carry small, dependency-free
adapters for outside delivery formats (a chat webhook, a push service, a
model API, a sidecar format) as choices in a setting. Once an adapter
needs state, its own lifecycle, or is wanted by other plugins, it becomes
its own `<tool>-integration`.

### 2. Plugins are services; the contract is the only coupling

A plugin is its own process (its own pod), written in anything that speaks
HTTP. It depends on `crates/sdk` and the library crates of principle 11,
never on the server, its store or API, or another plugin, so any plugin
folder can move to its own repository unchanged. The server learns
about plugins only by their registering: no lists of plugins anywhere.

The contract is versioned in its paths (`/v1/...`). Within a version, changes
are additive: new optional fields default, and a capability is a name, so
a new one passes through servers that don't know it. A breaking change is a
new version.

### 3. One plugin failing never fails the page

Fan-out calls (the calendar, and every merged view after it) time out per
plugin and report failures beside the results they did get.

### 4. One UI, plain files, every shell

`web/` is the only UI: plain HTML, JS and CSS with no build step and no
framework. The web
pod serves it, GitHub Pages serves it as the demo, and `desktop/` (Tauri)
wraps the same folder. It talks to the server over HTTP only, never through
Tauri commands, so every shell behaves the same. In the browser, /api is on
the app's own origin (nginx passes it through).

- New views are a `ROUTES` entry in `web/app.js` and a render function.
- Every API call goes through `web/lib/api.js`, which also answers from
  `web/assets/demo/*.json` in demo mode: give a new endpoint a fixture.
- `linear.css` is the look; `styles.css` is the base. Change the look
  in `linear.css`.
- The docs viewer's index is `docs/README.md`'s `## Group` /
  `- [Name](file.md) - blurb` lines: a new doc is linked there, nowhere else.

### 5. Auth belongs to the deployment

Login is the deployment's job, not the server's: the chart's `auth` puts
oauth2-proxy in front of the nginx Ingress, against any OIDC provider or a
bundled Dex (local stacks). The proxy passes the signed-in user as
`X-Auth-Request-Email` (and `-Preferred-Username`), and the server's `User`
extractor (`crates/server/src/auth.rs`) reads them: every UI-facing handler
takes a `User`, and anything per-user is keyed by `User::id`. With
`PALANTARR_REQUIRE_AUTH=true` a request without them is refused; without it
(local, single-user) everyone is the one `default` user. No passwords,
sessions or OIDC code in palantarr itself.

The headers are trusted as they arrive, so the server must only be reachable
through the proxy: in-cluster, from the UI pod and plugins (enforced by the
chart's NetworkPolicies).

### 6. Secrets are sealed, and never reach the browser

A plugin's settings, secrets included, come from its environment first
(`PALANTARR_<PLUGIN>_<SETTING>`, which always wins), then from what an
admin stored in palantarr, then their declared default: one resolver, in
`crates/sdk`. A stored secret is sealed under `PALANTARR_SECRET_KEY`,
opened only for its plugin, and never sent to the browser or logged.
palantarr's own secrets (the plugin token key, the login's) stay in the
environment.

### 7. Dogfood the shipped artifacts

The dev loop runs the same images and charts that ship:
`./palantarr.sh up` (minikube + the Helm charts) or `./palantarr.sh build`
then `docker compose up`.
`./palantarr.sh verify` deploys into a throwaway namespace and asserts the
stack over HTTP; run it before calling deploy-related work done. `cargo run`
is for a single component, not for proving the stack works.

### 8. Tests pin behaviour, not implementation

The contract's serde behaviour, the server's merge (a fake plugin through a
real server, `crates/server/tests`), each plugin's mapping from its upstream,
and the deployed stack (`verify`). UI glue is tested lightly on purpose.

Test first: a behaviour starts as a failing test, and a bug starts as a
failing test that reproduces it, before the fix.

Where the inputs are the real world's (release names, filenames, upstream
answers), the tests are a corpus of data, not code: each case an input and
its expected result as JSON, in the plugin's own folder, so any
implementation in any language can be held to it and swapped safely.
Cases come from real feeds and reports, reviewed and labelled; another
project's test data is read for ideas, not copied. Beside the corpus,
property tests for invariants and fuzzing for anything that parses.

### 9. Palantarr never stores a duplicate artwork cache by default

Artwork is a reference to where it already lives (a media server, an upstream
manager's cache, or a canonical sidecar on shared storage). Plugins stream
images via `GET /v1/images/{ref}` and resolve cross-plugin roles through
the `artwork` service; the server proxies bytes behind login with
`Cache-Control` / `ETag` passthrough and keeps no private thumbnail cache.
Art for media we hold lives beside it, read by every tool. The one cache
is for titles not held yet (wanted, upcoming), bounded, and dropped once a
title's art is written beside its media.

### 10. The core routes capabilities, it doesn't understand them

A capability is a name, a media type (or any) and a dispatch mode: merge
the answers, pick one, or send to all. The server finds who offers it and
passes calls through; what a release, a download or a notification is
lives in the SDK, for plugins. If routing a capability needs the server to
read its payload, the design is wrong.

The merged views (library, search, calendar) read one thing on purpose:
the item's envelope in `crates/sdk`, never a value's meaning. To merge,
the server matches `external_ids` as opaque equal pairs; to page, it
filters, sorts and counts by `title`, `available` and the fields a media
type declares, by their declared kind; to enforce access, it hands each
item's `content_rating` and fields to the policies. It names no scheme,
field or rating, and compares none by what it means.

### 11. Shared code is a plugin or a library, never the server

Something several plugins need is a capability plugin (indexers, download
clients) or a crate the plugins depend on (an *arr client, file helpers).
The server depends on neither. A wrapper and a native plugin for the same
media type are interchangeable: the core merges them and never assumes
which it's talking to.

### 12. Never silent progress, never silent failures

Every slow or asynchronous operation in the UI, viewers, and plugins must show
its current step and live progress (byte counts, percentage, or status line),
never an opaque spinner or bare "Loading…" that leaves the user guessing. When
anything fails, log it (`console.error` / `tracing::warn!`) and surface a
visible error message with a recovery action (such as Retry) — never swallow
errors silently.

### 13. Look for what's here before building

Before writing a helper, service, script, fixture or test rig, look for the
one that does it: the crates' and folders' table in
`docs/developing/palantarr/architecture.md`, the plugins' capabilities, the
live tests and their open media (`docs/developing/palantarr/e2e-tests.md`),
the Backlog's done items. Extend what's there; build new only when nothing
fits, and say in the item what was looked at and why it didn't. An item in
the Backlog's Order names what it builds on by path ("Builds on:"), and CI
checks that it does. Never ask the owner for something the repository has.

## Conventions

- Logos: the full logo (`assets/logo.svg`) in the app and on sites, the
  globe (`assets/logo-orb.svg`) for favicons and the desktop app. Every copy
  and raster comes from `assets/icons.sh`; never edit one by hand.
- A demo plugin's labels say "demo", so nothing it adds passes for a feature.
- Conventional commits (`feat(server): …`, `fix(plugin-palantarr-requests): …`, `ci: …`).
- A plugin that talks to or imitates an outside tool is named
  `<tool>-integration` (folder, id, image, values, docs page); one that
  does an outside tool's job itself (a manager, downloader, indexer,
  requests, metadata, a server for apps) is `palantarr-<name>`.
  palantarr's own features (views, tools, policies) and demos have plain
  names.
- The toolchain is pinned (`rust-toolchain.toml`), and nowhere else: the
  image builds read it.
- Each image's Dockerfile is in its app's folder (`crates/server`,
  `plugins/<name>`, `web`), on shared bases (`deploy/docker`), built in
  order by `docker-bake.hcl`. One generic plugin chart
  (`deploy/helm/palantarr-plugin`); each plugin ships a values file beside its
  code (`plugins/<name>/values.yaml`).
- Storage is `crates/store` (SQLite), its schema one file
  (`crates/store/migrations/0001_init.sql`), edited in place.
- Nothing is released and nothing depends on palantarr: no migrations,
  compatibility shims or legacy aliases. Change a name, shape or schema
  outright; a local stack's data is reset when it no longer fits.
- `./palantarr.sh check` passes before a push: CI's checks, from the one
  script CI runs (`.github/scripts/ci.sh`).
- The workspace lints (`[workspace.lints]`, `clippy.toml`) go beyond
  clippy's defaults: no `unwrap` outside tests (an `expect` names the
  invariant), functions of 100 lines at most, no items after statements.
  Test code may unwrap: one `#![allow(clippy::unwrap_used)]` at a test
  file's top, nowhere else. CI also holds CRAP scores and copy-paste to
  their baselines (`.github/crap.json`, `.github/clones.json`; the dev
  loop's page says how).
- A source file is split by responsibility (routes, jobs, import, quality)
  before it passes about 1,000 lines. Within a file: module docs; imports
  in three groups (std, external, `crate`/`super`); consts; each type with
  its trait impls and one inherent `impl` (constructors, then public
  methods by responsibility, then private helpers); private types and free
  functions; tests last. `// --- Group ---` marks a long section. A file is
  put in this order when it's split or touched, never in a sweep.
