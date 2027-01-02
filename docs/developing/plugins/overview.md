# Writing plugins

Part of the [documentation](../../README.md).

Everything palantarr knows about media — and every user-facing feature — comes from plugins.

## What a plugin is

A plugin is an HTTP service, usually its own container or pod. It tells the
server what it offers (its manifest) and answers the server's calls in a
shared contract. The server never knows whether a plugin wraps an existing
app or does the work itself. A plugin that wraps or imitates an outside
tool is an integration, named `<tool>-integration`.

A plugin may offer:

- **media types**: kinds of media, e.g. `movie` (Movies), `book` (Books),
  each with an optional icon and the **fields** its items carry. Two
  plugins may offer the same media type; the app merges them.
- **capabilities**: the parts of the contract it implements: `calendar`,
  `library`, `search`, `request`, `lookup`, `policy`.
- **views, slots and fills**: screens in the sidebar and widgets/actions
  placed into slots owned by the shell or other plugins.
- **settings, checks and docs**: configuration declared in the manifest,
  health checks for the Doctor, and user guides shown in the in-app
  documentation viewer while the plugin is running.

See [The plugin contract](contract.md), [Views, screens and docs](ui-and-contributions.md),
[Plugin API and policies](plugin-api-and-policies.md),
[Settings, checks and storage](settings-and-storage.md), and
[Contract reference](reference.md).

## Registering

On start, a plugin sends `POST /api/v1/plugins` with `{"url": "<where the
server can reach it>"}` (and its setting sources) to the server's **plugin
port** (`8081`, not the app port `8080`), with
`Authorization: Bearer <its token>` (`PALANTARR_PLUGIN_TOKEN`, derived for
its id: `palantarr-server plugin-token <id>`), and repeats
every 30 seconds. The server fetches its manifest and forgets it after 90
seconds without a heartbeat. It answers
`{"key": "...", "settings_version": N, "features": [...]}`: the plugin's own
key, kept across heartbeats while it registers from the same URL. While it's
live, only that key registers its id again. `features` is what of the contract
the server has: see [Of different ages](contract.md#of-different-ages).

`logged`, optional, is what the plugin logged as a warning or an error since
it last registered, for the app's [Log page](../../administering/monitoring.md#the-log-page):
`[{"at": "<time>", "level": "warn", "message": "...", "fields": {"error": "..."}}]`,
50 at most, no secrets among them. The SDK sends it, again until the server
has taken it.

A key is live once issued, so an answer lost on the way leaves the server
with a key the plugin never got. A registration from the same URL without
the key asks the plugin whether it holds it (`GET /v1/key`, showing it):
answered `401`, the server issues another. A plugin called with a key it
doesn't hold registers again (at most once a second), and registers one at
a time, each showing the key the one before was answered.

Stopping, a plugin sends `POST /api/v1/plugins/stopped` with
`Authorization: Bearer <key>`: it's no longer live, and its next instance,
which has no key, registers at once rather than after the 90 seconds.

A server that starts asks each plugin it knew to register now
(`POST /v1/registration`, without a key). Until one does, merged views
list it among their failures as not registered, as they do one that
stopped, until an admin forgets it.

## Permissions

Nothing is built into the server, and no plugin is trusted for being
palantarr's own: [calendar](../../../plugins/calendar/docs/README.md),
[library](../../../plugins/library/docs/README.md),
[registry](../../../plugins/registry/docs/README.md) and
[search](../../../plugins/search/docs/README.md) are a deployment's
[default plugins](../../administering/plugins.md#default-plugins), installed
like any other.

A plugin gets only what an admin approves:

- **Declare** it in the manifest: `acts_with` for an admin's permissions it
  uses for a user (approved as `acts-with.<permission>`), and `needs` for
  other plugins' capabilities. A registry entry lists the same per version
  (`permissions` in the index), shown as toggles before it's installed.
- **Approval** comes at install (`HostInstallRequest.approve`) or later
  from the plugin's details. Anything not approved is refused.
- **A refusal** is a `403` whose body names it:
  `{"error": ..., "permission": "acts-with.manage_plugins"}` (or the
  capability). The SDK returns it as
  `HostError::PermissionDenied { permission, message }`, which `?` turns
  into `PluginError::PermissionDenied`; a plugin returning that answers the same
  `403`, so the app can send an admin to approve it. Handle refusals there,
  in one place.

## Deploying a plugin

Use the generic Helm chart (`deploy/helm/palantarr-plugin`) with the plugin's
values file:

```sh
helm install palantarr-plugin-reports deploy/helm/palantarr-plugin -n palantarr \
  -f plugins/reports/values.yaml \
  --set serverUrl=http://palantarr-server:8081 \
  --set pluginToken.existingSecret=palantarr-plugin-tokens --set pluginToken.key=reports
```

with its id in the `palantarr` release's `plugins.external`
([Kubernetes](../../administering/kubernetes.md)).

## Rules for plugins

- Declare secrets as `kind: "secret"` settings (never with a default): they
  resolve from the plugin's environment first, or from sealed admin-stored
  settings on the server, and never reach the browser or logs.
- Labels and titles are shown as text: never return HTML.
- Media type ids are lower-case and plain (`movie`, `series`, `book`, `comic`),
  so plugins offering the same kind of media agree on them.
- A plugin that shows items in its own screens without fetching them through
  the server's merged endpoints must check them with `POST /api/v1/policy/check`
  for the calling user.
