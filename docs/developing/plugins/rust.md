# Writing a plugin in Rust

Part of the [documentation](../../README.md).

Depend on `palantarr-sdk` with the `plugin` feature, implement
`runtime::Plugin`, and call `runtime::serve`. It serves
[the contract](contract.md) and registers using `PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN` and `PORT`. The
[Demo books plugin](../../../plugins/demo-books/docs/README.md) (`plugins/demo-books/src/main.rs`)
is the smallest example; the
[Demo manga & comics plugin](../../../plugins/demo-manga-comics/docs/README.md) offers two
media types from one plugin.

A plugin around an upstream implements `integration::Integration` (its
manifest, docs and `check_upstream`, whether the upstream answers) and the
parts it has, `lacks!` naming the rest; `Integrated` makes it the `Plugin`.

An arrival (`media.available`) the upstream doesn't take is kept in the
plugin's store and told again each minute, for a week, by a job
`Integrated` declares for any that hears of them.

A call to the server that an admin hasn't approved (an acting permission or
a capability it `needs`) fails with `HostError::PermissionDenied`, naming
the permission; `?` turns it into `PluginError::PermissionDenied`, answered
as the same refusal, so the app can offer the approval. See
[Permissions](overview.md#permissions).

The `index` feature adds `palantarr_sdk::index`: a registry index's format,
its checks, and `install_request`, which picks the version and artifact to
install, for tools that read registries.

## WebAssembly component (in-process mode)

The same `Plugin` implementation compiles to a WASI 0.2 (`wasm32-wasip2`)
component for `palantarr-server-wasm` with no code duplication:

1. Split your plugin into a library crate (`crate-type = ["cdylib", "rlib"]`)
   and a thin native `src/main.rs`.
2. Target-gate `palantarr-sdk` in `Cargo.toml`: `features = ["plugin"]` on
   native targets and `features = ["wasm"]` on `target_arch = "wasm32"`.
3. Export the component from `src/lib.rs`:

```rust unchecked: Rust, built in the plugins that use it
#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(MyPlugin, MyPlugin::default());
```

4. Build the `.wasm` component:

```sh unchecked: a package of your own
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2 --lib -p my-plugin
```

If your plugin makes outbound HTTP calls from WebAssembly, list every allowed
host in `Manifest::allowed_hosts` — `palantarr-server-wasm` denies outbound
requests to hosts not listed there. See `plugins/demo-manga-comics` and
`plugins/demo-books` for complete dual-target examples.

A plugin for devices (`on_devices`) carries its component in its image, at
`/usr/share/palantarr/module.wasm`: here, its Dockerfile copies it from the
`modules` context, built for the plugins docker-bake.hcl's `DEVICE_PLUGINS`
names (written by `plugin-files.mjs` from the manifests). See
[Plugins for devices](contract.md#plugins-for-devices).

Files a component needs that aren't in the repository go in the module: its
`build.rs` reads them from `$PALANTARR_MODULE_FILES/<plugin>`. The image and
release builds fill that folder from docker-bake.hcl's `module-files`; to
fill it here (`RUST_IMAGE` is rust-toolchain.toml's image):

```sh
docker buildx bake -f docker-bake.hcl module-files --set 'module-files.output=type=local,dest=target/module-files'
```

A plugin that runs a process (an outside binary) can't run as a component:
its crate stays an `rlib`, no `cdylib`, and its registry entry lists no
`wasm`. `registry-index.mjs --check` refuses a cdylib that calls
`process::Command`, and a `wasm` for a plugin that does.

Log through `palantarr_sdk::log` (`info!`, `warn!`, `audit`): natively it's
`tracing`, in WebAssembly a JSON line on stderr, which the server logs as the
plugin's. What a crate says through `tracing` itself, at info or above, is
logged the same in both; its spans aren't kept in WebAssembly.

## Folders that may not answer

A folder an admin set may be a share whose machine is away: a call that
touches it then neither returns nor fails. `palantarr_sdk::answering` keeps
that from stopping the plugin, natively; nothing touches such a folder on an
async thread without it:

- `within(folder, at_most, work)` does `work` on a thread of its own and says
  `NotAnswering` after `at_most`. While one call is stuck, the next are told
  at once.
- `checked` is a Doctor check so, `answers` only asks.
- `Patience::with(folder, work)` goes on with long work for as long as the
  folder answers.
- `apart(work)` runs work that touches folders as it goes on one thread.

In WebAssembly the server asks each folder before a call: one that doesn't
answer isn't opened for it, and the plugin finds it missing.

## Testing against a server

`palantarr_sdk::testing::FakeServer` (feature `testing`) is a server in
memory: it registers the plugin, keeps its store (versions, conflicts,
pages), records the events it sends and the merged views it asks for
(`views()`: each with its media types, answered empty) and answers
brokered calls as the test says. `server.within(async { ... })` runs the plugin as its own;
`fail_store` makes every store call fail.

`testing::client()` is the client a test asks with: one per test, so its
connections are used again. `testing::cut_off(work)` drops every task `work`
began, as a stopped server does.

## Testing against what the upstream really sends

An integration's tests serve it what its upstream really answered. It keeps
a corpus in `tests/upstream/`: `cases.json` (a call, its input, and what its
result must contain) and `answers/` (one recorded answer per request the
cases make: a read by its method, path and query, a write by its body too).
`palantarr-corpus` (a dev-dependency) serves the answers back
and holds each result to its case; `"..."` ending an expected array lets the
rest go unchecked.

`tools/record-upstream.sh [service...]` records them again (a test given
`PALANTARR_RECORD_UPSTREAM="<url> <secret> [<name>=<value>...]"` records from that upstream).
The corpus's `record.env` says how: its `service`, and for an upstream not
seeded (live, or answering only an account) the `PALANTARR_RECORD_UPSTREAM`
it records from, named only. Otherwise the e2e suite
seeds the real container through its API (`tests/e2e-integration/src/seed.rs`,
which the live suites test against too),
then the plugin's cases run against it through a recording proxy, which
passes each request on as it came and takes the secret, session cookies
and address out of each answer, and any field the test names with
`Upstream::hiding` (an upstream's public address, say). A value the upstream
made up that the plugin is configured with (a user's id) is
`Upstream::value`: the live one while recording, a fixed stand-in in the
kept requests and answers. A case's input names one by its stand-in
(`recorded-<name>`, a job's id, say), and is given the live one while
recording. Review the diff; a case whose answer changed fails and prints
what it got.

The containers are the images `tests/e2e-integration/src/images.rs`
names, each pinned by digest, so a recording or a run is of the version
it says. `tools/pin-images.sh` moves them to their tags' digests now;
the weekly live run does that first, so drift shows there and not in a
recording. What no maintained image does (an NNTP server) is a Dockerfile
beside the tests (`nntp/`), built by `images::built` on the pinned
`images::DEBIAN` and removed after its test.

Where a test needs real bytes (public-domain or CC media), it names a
`fixtures::Fixture`: a URL and the SHA-256 its bytes must have. It's
fetched once and kept by its hash (`target/fixtures`, or
`PALANTARR_FIXTURES`); bytes that aren't the hash are refused. A
`fixtures::Head` is a large file's first bytes alone (its headers), held
to their hash.

Tests that ask a real catalogue need its keys in the environment, all
free: a TMDB key as `PALANTARR_TMDB_INTEGRATION_API_TOKEN`, and a Twitch
application's `PALANTARR_IGDB_INTEGRATION_CLIENT_ID` and `_CLIENT_SECRET`
for IGDB. The weekly run takes them from the `TMDB_API_TOKEN`,
`IGDB_CLIENT_ID` and `IGDB_CLIENT_SECRET` secrets.

## Container image

Each plugin's image is built from its folder's `Dockerfile`: its binary,
copied from `workspace-build` (every binary in the workspace, compiled once),
FROM `runtime` (distroless, nonroot, build stamp). Add the folder name to
`PLUGINS` in `docker-bake.hcl`.

## In a repository of its own

`node tools/lift-plugin.mjs <group|plugin> [<dir>]` writes a plugin, or a
group of them (`tools/lift-groups.json`), as a repository: the same folders,
the crates only they use, a group's test packages, their images, registry
index, docs and browser specs. Without `<dir>` it says which crates move and why, and what names the
group from outside it. It copies the files as they are here, uncommitted
edits too, so lift from a clean checkout of the commit; a file it couldn't
copy is named, and fails it. With `--lock` it writes the new repository's
`Cargo.lock` too, reading palantarr from this checkout under its own
address: no login is asked for.

**palantarr's crates.** Until they're published, they're git dependencies
at one commit (`--commit`, the default), which has to be pushed; after,
their published versions (`--published`). Either way a changed contract
arrives only when the repository takes a newer one, and fails its build or
its conformance check, not a running plugin. The harness the group's tests
are written on isn't published: it's a git dependency either way.

**Its CI** calls `.github/workflows/lifted.yml` here, at the same commit; its
`check.sh` runs the same scripts locally. Each change is held to the
contract at that commit; weekly, its plugins are held to `main`'s and the
last release's, which is where a break made here is seen first.

**It publishes** where it's one of the repositories `images.yml` here signs
for (`IMAGES_OF` in it: palantarr's own groups). On `main` and on a `vX.Y.Z`
tag (`Cargo.toml`'s version), once its checks passed, its CI calls that
workflow at the same commit: images and components are pushed under
`ghcr.io/palantarr/<group>/`, signed by it, the certificate naming the
repository. A tag's run then puts its registry index, each plugin by digest,
on the GitHub release (`lifted-publish.yml`). A package is private when it's
first pushed: make it public, or the run fails saying which.

A release of palantarr takes in the newest release of each registry its
`registry/index.yaml` names (`registries:`), each plugin held to the signer
named there.

**Where palantarr's repository is private** (a copy of your own), two things
let that CI read it:

- Here, **Settings → Actions → General → Access**: accessible from
  repositories in the organization (for the callable workflow).
- In the lifted repository, an Actions secret `PALANTARR_READ_TOKEN`: a
  fine-grained token for palantarr's repository alone, *Contents: read*
  (for the crates and the scripts).

Git holds the login, never a URL, so it's in no `Cargo.lock`. An image
build is given it as a secret mount, which no layer keeps:
`PALANTARR_GITCONFIG=<a git config with the login> bash check.sh images`.

**Beside palantarr**, in folders next to each other:

```sh unchecked: the lifted repository's own script
bash check.sh local ../palantarr      # build with the crates there, as they are
bash check.sh local off               # with the commit's again
```

Neither changes a committed file. To run a local stack with its plugins,
from palantarr's folder:

```sh
PALANTARR_HOME="$(node tools/beside.mjs ../palantarr-integrations)" ./palantarr.sh up
```

## Other languages

Any language that speaks HTTP works the same way: serve the endpoints in
[the contract](contract.md), validated by
[its JSON Schema](contract.schema.json), and do what the contract lists
[besides answering](contract.md#besides-answering).
[A plugin in Python](../../../examples/python-plugin/plugin.py), with only
the standard library, is one. Check yours against the contract:

```sh
cargo run -p palantarr-conformance -- http://localhost:8080 [--key <key> | --server 127.0.0.1:8090] [--writes]
```

It checks the shapes of the answers, of its own media type and about an
item no one has: every core service (`request` included), `assets`, the
brokered services by their payloads, `llm` asked a short typed question (an
`LlmAnswer` or an error), and an event of each kind it subscribes to. An
item's `image` and `artwork`, and a discovered title's and a calendar
entry's `image`, are
`plugin-image:` references to its own `/v1/images`, or none ([Artwork](contract.md#artwork));
each reference it gives, a widget's rows too, is asked for there and must be an
image, or a failure that says why. `policy`
and `artwork` answer the one item asked; `identify` is held to more: an
answer for each item asked, once, its candidates of the media types it
identifies, 0 to 100 sure, best first. A `library` offered as
[`everyones`](contract.md) is asked for by two users and answers both the
same. `--key` checks a registered plugin
with its key, and that calls without it or with a wrong one are refused;
`--server` stands in for its server (point its server URL there), so it
registers and is checked with the key it's given. What could act, the
request for an unknown item and the events, is sent only with `--writes`,
so the check is safe against a live deployment; give it to a plugin with
nothing real behind it. CI runs it that way, `--writes` included,
against every plugin that ships (`.github/scripts/conformance.sh`, after
`cargo build --bins`; name plugins to check only those). The conformance
crate's tests hold every integration to it, each against its recorded
upstream answers; the stack's, every other plugin with an image, through
a real server. They also ask each for hundreds of titles it hasn't seen, and
count what it keeps of them (`palantarr_conformance::many`,
`testing::memory::Counting`): past 6 MiB it fails.

`--manifests <file>` (a JSON array of manifests, `-` for standard input)
checks plugins together instead: no field declared two ways within a
media type (its kind, label, flags or an option's label; options
otherwise add up), as the doctor's `fields-agree` check warns, and every
fill for a slot the shell or one of them has. A plugin checked alone is held
to the shell's slots and its own. CI gives
it every built plugin's (`.github/scripts/fields-agree.mjs`).

The server calls each plugin with a 15-second timeout and reports a failing
plugin beside the results from the rest.

A file to download (`assets`) is answered by `asset_stream`: build an
`AssetSource` and `stream()` it, so a film or an archive is passed on as it
comes, never held whole. `AssetSource::fetch` asks a host that fails again, up
to three times, and names it in the failure. A component holds a part of the
file, and the server asks for the rest. The contract test reads a file of each
integration that serves them with eight slow readers: a plugin that holds it, or
reads on once they're gone, fails, and so does one whose recorded answers have
no title with a file.

Work that outlives the call that started it (a download, an import) goes
on `runtime::spawn`, not `tokio::spawn`: the task keeps its plugin's
`runtime::host()`, where several plugins share a process.

What someone is shown as under way ends as done or failed, whatever stops
the work: `under_way::UnderWay`, made before the task and moved into it, is
told why when the task panics or is dropped, and `under_way::to_its_end`
gives a panic back as an error. What a restart must not leave under way is
kept as failed (`under_way::CUT_OFF`) before it begins.

File work that takes a while (a walk, a hash, a copy, a recycle) goes
through `runtime::blocking`, off the async workers; in a component it runs
in place. `palantarr-manager`'s walks, imports and recycling, and
`download_to`'s writes, already do.
