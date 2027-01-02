# Registry plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

Every deployment runs it: a pod or container of its own on Kubernetes and
Docker Compose, a [default plugin](../../../docs/administering/plugins.md#default-plugins)
on the desktop; source: `plugins/registry`.

It installs plugins for an admin, so it asks to act with `manage_plugins`
(`acts-with.manage_plugins`), which an admin approves in its details on
**Plugins**.

It is the app's **Plugins** page: what's installed here, then the available
and planned plugins one or more plugin registries list.

| Contribution | Who sees it |
|---|---|
| **Plugins** (the Plugins page, no entry of its own): installed plugins first, with their state, whether they're signed (as the server verified them), what they provide and settings; then the registries' listings. Each card says what the plugin is for (its uses: library manager, downloader, indexer, media server, source, metadata, requests, notifications, access control, views, tools) and, where listed, offers **Preview** screenshots of its views and Home widgets before install. Filterable by use, capability, state, kind, status and media type, or searchable by name | `manage_plugins` |

Without an installer, installing shows copy-ready Helm and Docker Compose
commands; once deployed, a plugin registers itself. For a listing whose
upstream usually runs locally (`upstream: local`), the Helm command ends
with a `networkPolicy.upstreams` peer to replace with its address, and
with the Kubernetes installer the card says to give one. A one-click install
(through the in-process host or the Kubernetes installer) first lists what
the version asks for (its `permissions` in the index) as toggles, and
approves only those left on, then waits for the plugin to register and
opens its settings in the app (also the cog on its card); installed by
hand, it's set up there once it registers. An install the server can't say
how to run (its installer unreadable) is refused, so is one whose pod needs
folders or memory the chart doesn't give it, naming the
[value to set](../../../docs/administering/kubernetes.md#plugin-configuration), and one no registry has
the artifact for says why: each listing's reason, and each registry that
couldn't be read. A plugin running here that no registry lists
still gets a card, from what it says of itself. A plugin installed by hand
is updated and uninstalled by hand: the commands are tailored to Helm
(with its release name and namespace, and a note for declarative/GitOps
deployments) or Docker Compose when the plugin reported its deployment
method (`PALANTARR_INSTALL_SOURCE`, set automatically by the plugin chart
and `compose.yaml`). The plugin keeps a record of what it has seen running
(its own storage), so those plugins stay listed with their deployment info
when they've stopped or the registries can't be read. When a standalone
plugin is no longer heard from, its card shows only **Forget**, which
clears it from both the Plugins list and the Doctor. An update is a newer
registry version than the one running, compared number by number (`1.10.0`
is newer than `1.9.2`).

## Registries

A registry is a YAML index at a URL (or local `file://` path). palantarr's
official index lives at `registry/index.yaml` in this repository (its header
comment documents the format). Icons are SVG files next to the index, sent to
the browser as `data:` URLs so the store never loads external assets. Optional
`screenshots` entries (views and Home widgets, next to the index or on its
origin) are streamed on demand through `/v1/images/s/<plugin>/<index>`.

An index may name others under `registries`, each an `https://` `url` and the
`signer` its plugins must be signed by, whatever that index says itself. They
are read after the configured ones, and listed as sources; those they name in
turn aren't.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `indexes` | `PALANTARR_REGISTRY_INDEXES` | `[{"url":"https://raw.githubusercontent.com/palantarr/palantarr/main/registry/index.yaml"}]` | Where the store's plugins come from; the first to list a plugin wins. Each is someone's code you may run: add only those you trust. From the environment, comma-separated index URLs. |

**Manage sources** on the Plugins page opens them, to add, remove or allow
unsigned installs; below the plugins, each source says whether it was read,
how many plugins it lists and who signs them. Set by the environment, they
are shown but not changed in the app. Only add registries you trust. Indexes are cached (click
**Refresh** to reload them), and an unreadable registry is reported
beside the rest.

The server and registry images bundle the checkout's registry at
`file:///usr/share/palantarr/registry/index.yaml`. If the default remote
registry cannot be reached (offline or private network), the store falls back
to that bundled copy and says so. `PALANTARR_REGISTRY_INDEXES` is set on its
pod or service; in Helm, `plugins.env.registry` sets it (the local
minikube stack points it at the bundled copy).

Run inside the server or the app, the store has no files, and asks the server
for the copy it carries. With no source set, a release's lists that release's
own plugins; any other build's lists what palantarr's own registry has now.

## CLI and running separately

- `palantarr-plugin-registry check <index.yaml>` validates a registry index, its
  icons and its screenshots (CI runs this on `registry/index.yaml`).
- `palantarr-plugin-registry print [--demo] <index.yaml>` prints the parsed
  listings.
- `palantarr-plugin-registry` with no arguments serves it as a standalone
  service; it also ships as a WebAssembly component
  (`palantarr-plugin-registry-wasm`).
