# Managing plugins

Part of the [documentation](../README.md).

## The Plugins page

**Plugins** in the sidebar is the plugin store (the [registry
plugin](../../plugins/registry/docs/README.md)), grouped by what each plugin is
for (managers, downloaders, indexers, ...), each group collapsible, with
what's installed here first. Each
installed plugin's card shows its state (Running, Not heard from when its
heartbeats stop), what it provides (media types, what it
implements, its views and widgets), how it runs, when it was last heard
from, and its settings (the cog). Below come the plugins the registries
list, available and planned, with **Preview** screenshots of their views and
widgets where provided, and install commands for Kubernetes and
Docker Compose. Filter by state (running, installed but not running,
update available, not installed), kind, status and media type, or search.

A plugin whose registry lists a newer version than the one running shows
it, with an **Update** button (the up-arrow); every running plugin has
**Uninstall** (the bin). Where nothing here can install plugins, both show
the commands to run — tailored to Helm (with its actual
release name and namespace, and a note for GitOps/declarative setups) or
Docker Compose when the plugin reported how it was deployed. Once an
external plugin stops answering, its card switches to **Not heard from**
with only a **Forget** button, which clears it from both the Plugins list
and the Doctor, with its approvals, settings, secrets and data: a plugin
that registers that id later starts with none of them. The page remembers each plugin it has seen running
(including how it was deployed), so an installed plugin is listed even when
it has stopped or no registry can be read.

Installing a plugin leads to its settings: a one-click install waits for
the plugin to register and opens its settings form, with any required
setting still missing marked, and each declared default as the starting
value. Installed with Helm or Compose, it's set up the same way once it
registers (the cog on its card), or through its environment.

While no plugin store runs (the registry plugin not installed, or down),
Plugins says so and is a plain table of what's running, each plugin's state
named as on the store's cards, so plugins can always be managed. On a
device keeping a copy of a server, the same table comes with what that
server runs and has for the device ([the desktop app](desktop.md#desktop-app)).

![The Plugins page](../assets/screenshots/plugins.png)

## Default plugins

Nothing is built into the server: the plugin store, the calendar, the
library and search are plugins like any other. A deployment names the ones
it starts with in `PALANTARR_DEFAULT_PLUGINS` (comma-separated `id` or
`id@version`). On first start the server finds each in the registries'
index (`PALANTARR_PLUGIN_INDEXES`) and installs it through its installer
(the in-process host or the Kubernetes installer), signed like an install
from the store, so it's updated and uninstalled from **Plugins**.

- Each is installed once: one an admin uninstalls isn't installed again,
  and one already running is left alone.
- One that can't be installed yet (offline, or no installer) is retried
  until it can be, and the Doctor's **Default plugins** check says why.
- While the record of what's been installed can't be read, nothing is
  installed, and the check says so.
- With no installer (the lean server), nothing installs them: the
  deployment runs them itself. See [Kubernetes](kubernetes.md#plugin-configuration),
  [Docker Compose](docker.md#plugin-configuration) and
  [Desktop](desktop.md#desktop-app) for what each starts with.

## Permissions

A plugin gets nothing for being a default or the deployment's own. Its
manifest declares what it uses: acting for a user with one of their
permissions (`acts_with`, approved as `acts-with.<permission>`) and the
capabilities of other plugins it needs (`needs`). Anything an admin hasn't
approved is refused.

- **At install**, the store lists what the version asks for, each as a
  toggle; only those left on are approved.
- **Later**, a plugin's details (click it on **Plugins**) list each
  permission with **Approve** or **Revoke**.
- **When a call is refused**, the app opens that plugin's details for an
  admin, and tells anyone else to ask an admin.

**Settings → Plugin permissions** lists every plugin's, to approve or deny
in one place; see [Security](security.md#plugins).

### Programs

A plugin that runs a program outside palantarr (a downloader, say) lists it
among its permissions as **Use its own program**. Only the
[desktop and Android apps](desktop.md#desktop-app)' server runs them,
whether the app is the server or keeps a copy of one (a plugin installed
there launches there); elsewhere the plugin runs its own, in its
container.

To approve one, give its full path on this machine (the program's file
itself, not a script: a `.bat` or `.cmd` is refused) and **Approve**. The
approval is of that file as it is: if it changes (an update), launches are
refused, saying so, until it's approved again. **Revoke** stops it running.

Where the plugin names a download of the program for this machine, the
page shows its source and size, and **Approve** with no path fetches it:
from the public internet only, refused if its size or SHA-256 isn't the
one the plugin declares (saying which), and kept in the data folder under
`programs/<plugin>/<program>/`. Where the download is an archive (a `.zip`,
`.tar.xz` or `.tar.gz`), the page names the program's path inside it, and
only that is unpacked and kept, the archive removed: refused if it's
missing, a link or a folder, or past 512 MiB. It's fetched only then, by an
admin, and logged (`program fetched`, with the archive's member, or
`program not fetched` with why). A server
with no data folder fetches nothing: give a path.

A launched program reaches the public internet only: its requests go
through a proxy of its own (its `HTTP_PROXY`, `HTTPS_PROXY` and
`ALL_PROXY`, and its proxy option where the plugin passes one), which
refuses this machine and private networks wherever a name resolves. A URL
written as a local address or `localhost` is refused before it starts.

The plugin reads what a launched program writes while it runs, so its
work (a download's progress) is shown as the program reports it.

On Android a program is an app the plugin names: **Approve** takes no
path, and pins the app as installed, its package and its signing
certificate. A reinstall signed by anyone else is refused until approved
again; a program that names no Android app runs on desktops only, said in
its row. Each launch starts the app (an intent: its action, the data and
extras the plugin declares, the values checked as a program's are),
logged as `app started`; the app has to be installed, and Android shows
it only while palantarr is in front.

A plugin can also ask for a set of files it needs and doesn't ship.
The page shows how many, their size and where they come from, and
**Approve** works on any server: nothing is fetched then, and each file is
as the plugin first needs it, checked against its declared size and
SHA-256, and kept in the data folder under `file-sets/`. An update of
the plugin that changes them asks again; **Revoke** removes them.

A device keeping a copy of a server has these files from that server, as
approved there. What a kept title needs to open is kept with it, counted
once however many titles need it.

## In-process and standalone plugins

- **In-process WebAssembly plugins** run sandboxed inside `palantarr-server-wasm`
  when `PALANTARR_PLUGIN_HOST=true` (default on [Docker Compose](docker.md); opt-in
  via `global.pluginMode: in-process` on [Kubernetes](kubernetes.md)). You can
  manage them in three ways (which can be combined):
  1. **UI-managed (one-click):** install, update, or uninstall any plugin with a
     `.wasm` artifact directly from **Plugins**. A component is refused past
     64 MiB, however it's fetched (a file included). Downloaded components are
     SHA-256 verified and saved under `<PALANTARR_DATA_DIR>/plugins/` so they
     survive restarts. One that can't be saved, or its signature recorded,
     isn't installed.
  2. **Declarative (`PALANTARR_PLUGINS`):** comma- or newline-separated list
     reconciled on startup and locked in the UI (`Managed by declarative`):
     - `demo-books` — latest version from the configured registry index
     - `demo-books@0.1.0` — pinned version from the registry index
     - `demo-books=ghcr.io/palantarr/images/palantarr-plugin-demo-books-wasm:0.1.0` —
       explicit OCI reference, `https://` URL, or `file://` path
  3. **Pre-mounted read-only (`PALANTARR_PLUGINS_DIR`):** mount a directory of
     `*.wasm` files (for air-gapped volumes or read-only ConfigMaps/PVCs) and
     every `.wasm` file loads on startup as `Managed by disk`.

  A start loads several plugins at once. Each compiled component is kept
  under `<PALANTARR_DATA_DIR>/plugins/compiled/`, by its module's hash and
  the engine's, with its own hash sealed under `PALANTARR_SECRET_KEY`: the
  next start loads it instead of compiling, and only if the seal holds.
  What no plugin used at a start is removed.

  What a hosted plugin writes to stdout or stderr is in the server's log,
  a line per event with its `plugin` id (stderr at `warn`, stdout at
  `info`): keeping secrets out of it is the plugin's job.
- **Standalone plugins** run as their own containers or pods and register with
  the server over port `8081`.

## Registries

You can add third-party registry index URLs in the registry plugin's `indexes`
setting (or `PALANTARR_REGISTRY_INDEXES` on its pod or service). In Helm,
`plugins.env.registry` sets it, and `server.pluginIndexes` the server's
`PALANTARR_PLUGIN_INDEXES` that default plugins are found in.
Only add registries you trust: one may
[name others](../../plugins/registry/docs/README.md), which are read too.

Left blank, both read palantarr's own registry, falling back to the copy the
image was built with. A release's images read that copy first: it names the
release's own plugins, by digest (the store's own image, which carries it, by
version), so a release installs what was released with it rather than what's
newest. A release's desktop app carries such a copy too, for its default
plugins and its store.

Each installed and running plugin contributes its own user guide under
**Plugins** in the in-app Documentation viewer. For plugins that are not
installed yet, open their guide link from their card in the **Plugins** store
(backed by `registry/index.yaml`).

## Several of one service

Two of one manager (a 4K library beside the usual) are two copies of its
plugin, each with its own id:
`PALANTARR_PLUGIN_ID` and `PALANTARR_PLUGIN_NAME` (the plugin chart's
`pluginId` and `pluginName`). A copy's settings follow its id
(`palantarr-movies-4k` reads `PALANTARR_MOVIES_4K_LIBRARY_ROOT`), and it has its own health
check and logs. Where a plugin has a `variant` setting, a copy's titles
carry it, so the same film from both shows once, with both variants.

A plugin runs one replica. The server knows a plugin by its id, and two
replicas would register the same id with their own keys, each overwriting
the other's; for more of a plugin, run another copy.

## Settings and secrets

Plugins declare their settings (URLs, API keys, profiles, booleans). Each
setting resolves in this order — first match wins:

1. **Plugin environment variable** (`PALANTARR_<PLUGIN>_<SETTING>` in
   `SCREAMING_SNAKE_CASE`, e.g. `PALANTARR_MOVIES_LIBRARY_ROOT`). Shown
   as locked in the UI; change it on the plugin's container/pod. A plugin
   running inside palantarr (in-process) has no environment of its own, so
   this step is skipped for it.
2. **Stored in palantarr**: entered by an admin on the **Plugins** page (the
   cog on its card, or straight after installing it). Plugins pick up changes
   on their next heartbeat.
   A stored secret never follows its plugin to a new address: changing any
   other setting (or any field of a list entry) without entering the
   secret again clears it. The form names those before you save.
3. **Plugin default** (never used for secrets).

### Whose account it is

A plugin reads its upstream with one account, the one it's set up with. Say
which user that is, by the email they sign in with, under its settings: how
far that account got with titles, what's suggested to it, and what it hasn't
read or how often it played something are shown to them alone, and only their
places are saved to it. Until you do it's nobody's, and nothing is shown or
saved. With no login it's yours. The upstream's other accounts can't be
linked. See [Security](security.md#plugins).

### Sealing stored secrets

Stored secrets are sealed under `PALANTARR_SECRET_KEY` (the Helm chart makes
one in its own Secret) or the key in `PALANTARR_SECRET_KEY_FILE` (Compose's
own volume), never beside the data it protects: a server with a data
directory and neither doesn't start.
Back up `/data` and the key — see
[Configuration](configuration.md) and [Security](security.md#secrets).

## Plugin token

Each standalone plugin registers with its own token
(`PALANTARR_PLUGIN_TOKEN`), derived for its id from the server's plugin
token key: a token registers that id alone. The chart and Compose hand each
plugin they run its own; for another,
`palantarr-server plugin-token <id>` where the server runs. A server given
no key makes one for the run, so only the plugins it hosts register.

A plugin the deployment doesn't run itself starts off: it adds nothing until
an admin turns it on. **Plugins** says it's off, and so does the Doctor. One
that offers a service is turned on under **Settings → Providers** (below);
one that offers none (a viewer, a view or a widget alone) by the switch in
its details on **Plugins**.

On a device keeping a copy of a server, a plugin that's off on that server
says so in its details, and who can turn it on: an admin there, on that
server's own page. The device's Doctor doesn't warn of it, and one that's off
isn't handed to a device to run. A plugin the device took from its server
starts on, unless it offers a service: then it's off until the device's user
turns it on under **Settings → Providers**, and the Doctor says so. See
[Configuration](configuration.md) and [Security](security.md#plugins).

## Providers

Where several plugins offer the same service (artwork, library, an
indexer), **Settings → Providers** orders them, best first, and switches
each on or off. One switched off is never asked, nor one not set up (the
Doctor says what to set): a media type lists only the services its set-up,
switched-on plugins offer for it. The scheduled jobs of one switched off for
everything it offers don't run, but by hand. Plugins not placed there
follow their own order (the offer's `priority`). While the order can't be
read, none is asked: each is reported as a failure.

## Scheduled jobs

Every plugin's jobs, and how each last went, are on the **Doctor**. A job cut
off because its plugin or palantarr stopped (an update restarts both) says so,
and runs again by itself once the plugin is back, up to three times in a row;
after that it waits for its next time. One that failed, or ran out of time, by
itself waits for its next time too.

## Health checks (Doctor)

The **Doctor** automatically monitors every plugin that has registered:

- Reachability and contract compatibility (`plugin:<id>`).
- A plugin the deployment runs that hasn't registered five minutes after the
  server started (`plugin-missing:<id>`), with where its reason is. On Compose
  that's the plugin store, and any named in
  [`PALANTARR_EXPECTED_PLUGINS`](configuration.md#security--users).
- A plugin that can't run here (`plugin-refused:<id>`): it needs a newer
  palantarr, with what's missing, or a newer version of it has written what
  it keeps.
- A plugin that started off and waits for an admin to turn it on
  (`plugin-off:<id>`), with where. One an admin switched off isn't reported.
- A plugin whose stored data is still of an earlier version of it
  (`plugin-data:<id>`), with why it couldn't be brought forward,
  or what that waits for.
- Required settings present (`plugin-config:<id>`).
- Any plugin-declared checks (`plugin-check:<id>:<check>`).
- What a plugin needs of others is offered by one set up and switched on, for
  each media type the need names (`needs:<id>`): one check a plugin, listing
  what's missing and what the plugin uses it for. It says too what an admin
  has yet to approve, without failing.

Choose a check to read all it says. One that fails has buttons, for those who
may manage plugins, to where it's resolved: the plugin's details, settings or
permissions, or the store, showing what offers the missing capability.

If you permanently remove a standalone plugin, click **Forget** on its failing
Doctor check so it stops alerting.

### Replacing a plugin with another

A plugin made to replace another can have what that one kept. Install it,
stop the old one, then open the new one's details and click **Take over
from** it. Everything the old one kept moves, every user's too, or nothing
does, with why. Its settings and approvals aren't moved: set the new one up
first, and **Forget** the old one after, not before, since that deletes what
it keeps. A plugin that says nothing there takes nothing over.

Where each plugin lives is shown, and re-checking asks plugins' own checks
again, only for who may manage plugins: anyone else sees how they stand,
as last asked.
