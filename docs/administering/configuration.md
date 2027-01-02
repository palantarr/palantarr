# Configuration

Part of the [documentation](../README.md).

palantarr is configured through environment variables (on Docker Compose via `.env`, on Kubernetes via Helm values, or directly in the shell when running natively) and admin settings stored in `/data`.

## Server (`palantarr-server` / `palantarr-server-wasm`)

Compose's `.env` and the chart's values set them (each one's under
**Chart value**); the few each sets another way are listed in
`.github/scripts/check-config-docs.mjs`.

### Network, storage & logging

| Variable | Default | Chart value | Purpose |
|---|---|---|---|
| `PORT` | `8080` | | App API port (served behind `palantarr-web` and any login proxy; trusts proxy user headers). Must differ from `PLUGIN_PORT`. |
| `PALANTARR_UI_HOST` | *(unset: `127.0.0.1`, every interface with `PALANTARR_REQUIRE_AUTH`)* | | The address, or a name for it, `PORT` listens on. Compose names the server on the UI's network, so plugins can't reach it; the chart sets `0.0.0.0`. |
| `PLUGIN_PORT` | `8081` | | Plugin API port (registration, heartbeats, plugin grants, and plugin storage; never trusts login proxy headers). |
| `PALANTARR_DATA_DIR` | *(none; `/data` in images)* | | Directory for SQLite persistence and UI-installed `.wasm` plugins. If unset, data stays in memory and is lost on restart. |
| `PALANTARR_LIBRARY_CACHE_MB` | `96` | `server.libraryCacheMb` | The most the plugins' libraries take in the server's memory, in megabytes. Past it, the one used least lately goes and is read again when it's next shown. A library that doesn't fit isn't shown, and the page says so. See [Memory for a large library](#memory-for-a-large-library). |
| `PALANTARR_DATA_RESERVE_MB` | `200` | `server.dataReserveMb` | What users' data leaves free of the data directory's disk, in megabytes (`0`: none). Past it a file of theirs, or an archive brought back, is refused, and past half of it their documents too, so that the server's own data can still be written. They're told the disk is nearly full. |
| `RUST_LOG` | `info` | `server.logLevel` | `tracing` log filter (e.g. `info`, `palantarr_server=debug`). |

### Security & users

| Variable | Default | Chart value | Purpose |
|---|---|---|---|
| `PALANTARR_PLUGIN_TOKEN_KEY` | *(one for this run)* | `pluginTokenKey` | The key each standalone plugin's token is derived from with its id (`palantarr-server plugin-token <id>`); a token registers its own id alone. Never given to a plugin. With neither it nor `PALANTARR_PLUGIN_TOKEN_KEY_FILE`, the server makes one for the run, so only the plugins it hosts register. |
| `PALANTARR_PLUGIN_TOKEN_KEY_FILE` | *(unset)* | | Without `PALANTARR_PLUGIN_TOKEN_KEY`, the key is read from this file, made (random) on first boot. Compose keeps it on the server's key volume. |
| `PALANTARR_DEPLOYED_PLUGINS` | *(unset)* | | Ids of the plugins the deployment runs itself, comma-separated (Compose: its plugin services; the chart: its plugin pods). Each is on for every service it offers until an admin says otherwise; another plugin starts off unless palantarr installed it. |
| `PALANTARR_EXPECTED_PLUGINS` | *(all of `PALANTARR_DEPLOYED_PLUGINS`)* | | Those of them the deployment starts, comma-separated: the Doctor warns of one not heard from five minutes after the server started. Compose: the plugin store, unless `.env` names them, those run with a profile included. |
| `PALANTARR_PLUGIN_TOKEN_DIR` | *(unset)* | | Where each of `PALANTARR_DEPLOYED_PLUGINS` has its token written on start, as `<id>/plugin-token`. Compose's plugins each mount their own. |
| `PALANTARR_SECRET_KEY_FILE` | — | | Without `PALANTARR_SECRET_KEY`, the sealing key in this file, made on first boot; keep it apart from the data. Compose sets it, on its own volume. |
| `PALANTARR_SECRET_KEY` | — | `server.secretKey` | 32-byte key (64 hex digits, 32 bytes base64, or 32 characters, hashed into one) sealing admin-stored plugin secrets at rest with ChaCha20-Poly1305. With `PALANTARR_DATA_DIR` set, it or `PALANTARR_SECRET_KEY_FILE` is required: the server refuses to start without one, never keeping the key beside the data. Without a data directory, secrets can't be stored. |
| `PALANTARR_PUBLISHED_ON` | — | `ingress.host`, `server.publishedOn` | The names and addresses the UI is published on, comma-separated (Compose: `PALANTARR_BIND` unless set). Without `PALANTARR_REQUIRE_AUTH`, the UI answers only by these, an IP address or `localhost`, and the Doctor warns of any beyond this machine. |
| `PALANTARR_REQUIRE_AUTH` | `false` | `auth.enabled`, `server.requireAuth` | Set `true` behind a login proxy (`oauth2-proxy` or forward-auth): requests are refused without its user headers. Unset, the headers are ignored and everyone is `default`. |
| `PALANTARR_LOGIN_SECRET` | *(unset)* | *(made by the chart behind a login)* | What the web app sends beside the login's user headers (`X-Palantarr-Login`), 32 characters at least: the server takes them only with it. Required with `PALANTARR_REQUIRE_AUTH`; the web image sends it when set, none when blank. |
| `PALANTARR_ADMINS` | *(unset)* | `server.admins` | Comma-separated user IDs (emails) locked into the `admin` group. Required with `PALANTARR_REQUIRE_AUTH`: the server refuses to start without one. |
| `PALANTARR_TRUSTED_SIGNERS` | (unset) | `server.trustedSigners` | Signers, `<issuer> <identity> [<source-repository> [<source-ref>]]` comma-separated (the identity and ref may use `*` and `{a,b}`; the source is what the certificate says it built), whose signed plugins run in-app by default, besides the one that signed palantarr's own registry. See [Security](security.md#plugins). |
| `PALANTARR_VERIFY_SIGNATURES` | `auto` | `server.verifySignatures` | Plugin signature checks: `auto` verifies what has a signer, installs local builds as they are and refuses other unsigned installs unless their source allows them, `strict` verifies every install and refuses what it can't, `false` verifies nothing (the Doctor warns). See [Security](security.md#signing--supply-chain-verification). |
| `PALANTARR_UPDATE_CHECK` | palantarr's GitHub releases | `server.updateCheck` | Where the Doctor looks for the latest release: a URL answering JSON with `tag_name` and `html_url` (or `version` and `url`), or `off`. The request carries nothing about the instance, and the answer is cached. Builds that aren't a release don't ask. |
| `PALANTARR_CLIENT_ANDROID_ENABLED` | `false` | `clients.android` | `true` offers the Android app at `/get/`: this version's, fetched from its release, checked and kept in the data folder ([Offering the app](desktop.md#offering-the-app)). |
| `PALANTARR_CLIENT_LINUX_ENABLED` | `false` | `clients.linux` | The same for the Linux and Steam Deck app. |
| `PALANTARR_CLIENT_WINDOWS_ENABLED` | `false` | `clients.windows` | The same for the Windows app. |
| `PALANTARR_CLIENT_MACOS_ENABLED` | `false` | `clients.macos` | The same for the Mac app. |
| `PALANTARR_CLIENTS_FROM` | palantarr's GitHub releases | `clients.from` | Where they're fetched from: an `http` or `https` address holding a copy of a release's files, `{version}` in it this server's. Its `palantarr-clients.json` must still be signed by palantarr's release. |
| `PALANTARR_PLUGIN_ALLOWED_HOSTS` | *(unset: any; the chart: its namespace)* | `server.pluginAllowedHosts` | Hosts plugins may register from, comma-separated; `.suffix` matches a domain (e.g. `.palantarr.svc`). |
| `PALANTARR_IN_APP_PLUGINS` | *(unset)* | `server.inAppPlugins` | Plugin ids whose screens run in-app though unsigned, comma-separated, for local development. |
| `PALANTARR_K8S_INSTALLER` | `false` | `server.kubernetesInstaller.enabled` | `true` lets admins install plugins as pods in the server's namespace (needs the chart's `server.kubernetesInstaller` RBAC). |
| `PALANTARR_K8S_NAMESPACE` | the pod's own | | Namespace the installer creates plugins in. |
| `PALANTARR_K8S_PLUGIN_POD` | *(the chart sets it)* | | The plugin pods the installer makes: the chart's, as JSON with placeholders (`any`, `by_id` those given more in `plugins.pods`, `plugins.media`, `plugins.env` or by the plugin's own values, and `needs` whose own values are met). |
| `PALANTARR_K8S_API_URL` | from `KUBERNETES_SERVICE_HOST` | | The Kubernetes API, when not in the usual place. |

### Large media's address

With `PALANTARR_MEDIA_ADDRESS` unset, everything comes by the app's own
address. What else is unset, an admin sets in Settings, **Media address**.

| Variable | Default | Helm value | Purpose |
|---|---|---|---|
| `PALANTARR_MEDIA_ADDRESS` | *(unset)* | `ingress.media.host`, `.port` | The address large media comes by: `https://media.example.com`, with its port if not 443 (plain `http` for this machine alone). Set on the server and the web app. Only grants are answered there. |
| `PALANTARR_MEDIA_CERT_SHA256` | *(unset)* | `ingress.media.certificates` | SHA-256 fingerprints of its certificate, comma-separated: the apps trust these there and no others. Unset, the one in `PALANTARR_MEDIA_CERT_FILE`, else what the device trusts. |
| `PALANTARR_MEDIA_CERT_FILE` | *(unset)* | From `ingress.media.tls` | Its certificate (PEM), whose fingerprint the apps are told, read again as it's renewed. |
| `PALANTARR_MEDIA_FROM_MB` | `0` | `ingress.media.fromMb` | The size from which a file goes by it, in MB; `0` is every file. What's converted as it plays, and a session's stream, count as large. |
| `PALANTARR_MEDIA_TYPES` | *(unset)* | `ingress.media.types` | A media type's own rule, comma-separated: `<type>=size`, `<type>=app` (always the app's address) or `<type>=media` (always the media address). |
| `PALANTARR_MEDIA_OUT_OF_REACH` | `say` | `ingress.media.outOfReach` | Where a device can't reach it: `say` so, or use the `app`'s address. |

### Plugins & in-process host

| Variable | Default | Chart value | Purpose |
|---|---|---|---|
| `PALANTARR_DEFAULT_PLUGINS` | *(unset: none)* | `server.defaultPlugins` | Comma-separated plugins (`id` or `id@version`) installed on first start through the active installer, each once. See [Default plugins](plugins.md#default-plugins). |
| `PALANTARR_PLUGIN_HOST` | `false` *(auto `true` if `PALANTARR_PLUGINS` or `PALANTARR_PLUGINS_DIR` is set)* | `global.pluginMode: in-process` | Enables the in-process WebAssembly plugin host (`palantarr-server-wasm` only; lean `palantarr-server` refuses to start). |
| `PALANTARR_PLUGINS` | *(unset)* | `server.plugins` | Comma- or newline-separated declarative `.wasm` plugins (`id`, `id@version`, or `id=oci-or-url-ref`) reconciled on startup and locked in the UI. |
| `PALANTARR_PLUGINS_DIR` | *(unset)* | `server.pluginsDir` | Read-only directory of pre-mounted `*.wasm` plugins loaded on startup (`Managed by disk`). |
| `PALANTARR_PLUGIN_INDEXES` | *(official + bundled index; a release's bundled first)* | `server.pluginIndexes` | Comma- or newline-separated registry index URLs the server resolves `PALANTARR_DEFAULT_PLUGINS` and `PALANTARR_PLUGINS` from. |

### Branding

| Variable | Default | Chart value | Purpose |
|---|---|---|---|
| `PALANTARR_APP_NAME` | *(unset)* | `server.appName` | The app's name, over what admins set in Settings. |
| `PALANTARR_APP_LOGO` | *(unset)* | `server.appLogo` | The app's logo (a URL), over what admins set in Settings. |

### Build metadata

`PALANTARR_VERSION` and `PALANTARR_COMMIT` are stamped into the server, web and store images at build time and displayed in the UI and Doctor.

## Memory for a large library

The server keeps each plugin's library in memory, a title once however many
users see it. Measured on the release images, with made-up titles in one
manager, eight users and eight pages at once:

| Titles | The server, over what it takes idle | The manager's peak |
| --- | --- | --- |
| 3,789 | 41 MiB | 32 MiB |
| 20,000 | 89 MiB | 114 MiB |

The server takes about 122 MB idle with 70 plugins.

A manager holds its library whole while it scans and while it answers, so its
limit is above the other plugins' (`resources` in its `values.yaml`, and its
service in Compose; `plugins.pods` in the main chart). Raise it if the manager
restarts during a scan.

When the page says a library doesn't fit, raise `PALANTARR_LIBRARY_CACHE_MB`,
and the server's memory limit by as much: `server.resources.limits.memory` in
the chart, the `server` service's in Compose.

## Web proxy (`palantarr-web`)

| Variable | Default | Purpose |
|---|---|---|
| `PALANTARR_SERVER_URL` | `http://palantarr-server:8080` | Upstream `palantarr-server` app API URL proxied under `/api`. |
| `PALANTARR_MEDIA_ADDRESS` | *(unset)* | The server's own ([above](#large-medias-address)): its pages may load media from there. |
| `PALANTARR_APP_LOGIN` | `false` | `true` tells the app where to sign in, at `/app-login` ([The app's sign-in](users-and-login.md#the-apps-sign-in)). Set by the chart with `auth.bearerTokens` or `auth.external.appLogin`, by Compose with `PALANTARR_AUTH_BEARER_TOKENS`. |
| `PALANTARR_APP_LOGIN_ISSUER` | *(unset)* | The issuer it tells: the login's own provider. |
| `PALANTARR_APP_LOGIN_CLIENT_ID` | *(unset)* | The app's client there it tells (the chart: `auth.bearerTokens.appClientId`, or `auth.external.appLogin.clientId`). |
| `PALANTARR_APP_LOGIN_PER_DEVICE` | `false` | `true` tells each sign-in a client of its own, that client ID with `-000` to `-fff` after it, for a provider that keeps one login for a user at a client. Set with the bundled Dex, which has them. `1` or `2`: as many digits. |
| `PALANTARR_APP_LOGIN_SCOPE` | *(unset)* | The scope the app asks for beside the usual: with a client of its own for each sign-in, the one its token is for the client ID above by. |

## Logs and telemetry (server and plugins)

| Variable | Default | Chart value | Purpose |
|---|---|---|---|
| `PALANTARR_LOG_FORMAT` | `text` | `observability.logFormat` | `json` for structured logs on stdout (with `trace_id` / `span_id`). |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | *(unset: off)* | `observability.otlpEndpoint` | OTLP/HTTP base URL (e.g. `http://otel-lgtm:4318`) for traces, metrics and logs. See [Monitoring](monitoring.md). |
| `OTEL_SERVICE_NAME` | `palantarr-server` / `palantarr-plugin-<id>` | | The service name in the telemetry. |
| `OTEL_RESOURCE_ATTRIBUTES` | *(unset)* | | More resource attributes (`deployment.environment=prod,...`). |

`RUST_LOG` sets each target's verbosity (e.g. `palantarr_server=debug`); the
`audit` target is always on at `info`.

### Following a server

A device's server (the desktop app's, in client mode) can keep its user's
plugin documents in step with the server they use: progress, saves, notes,
marks. It pulls the other's changes and pushes its own as long as it runs,
and at once when a plugin keeps a file for the user;
what's written while the other can't be reached waits and goes when it's
back. A collection its plugin keeps on the device never leaves, and a
document changed on both sides is settled by its plugin's rule (both kept,
by default: see [Following the user](../developing/plugins/settings-and-storage.md#following-the-user)).
The user's settings (Your settings: theme, start page, the order items
are opened in) go each pass too (`POST /api/v1/sync/settings`), merged by
top-level setting: the one changed last wins, a removal included.
Where a user got to in an item (`PUT /api/v1/progress/{plugin}/{media
type}/{item}`) is kept by the server for them, and told to the plugins
offering `progress.write` whose upstream account is theirs
([Whose account it is](plugins.md#whose-account-it-is)). A device keeps it first, answers with it when
the server can't be reached, and sends it on with `reached_at`, its clock
as it's sent (`sent_at`) and whose it is (`user`). The server takes off
what that clock is out by, never dates a place after it came, and saves it
unless a later one stands (answered as `later`). One it refuses is in the
status's `refused_places` and tried again on `POST /api/v1/sync/now` or a
restart; the rest go on. A place that gives way to one reached later
though it was further on is in `passed_places`, and said in the sync's line
and as the item opens there, until there's another place in the item.
A server put back from an older backup, or begun again on empty data, is
noticed on the next pass: everything is read again, what it lost is sent
back from the devices, and an older copy there never replaces a newer one
on a device. A document deleted since the backup comes back.
A pass that stops short is logged (`following:`), and the rest goes next time.
`GET /api/v1/sync/status` says when a pass last got through, how many
changes wait to go (`pending_by_plugin`: whose they are), and why the last stopped short; `POST /api/v1/sync/now`
runs one at once, and with `?look=true` (Sync now) one that reads the
server's library and its copies of kept items too. With a data folder, it keeps a copy of the server there
too: its library, media types and calendar (30 days back, 120 ahead) as
last seen (`followed-listing.json`), in this server's library, counts,
media types, search and calendar beside its own; items kept offline
(`kept/<plugin>/<media type>/<item>`, each part percent-encoded, one past
255 bytes cut short and ended with a hash of the whole; `GET`, `PUT` and
`DELETE /api/v1/kept/...`, see the [desktop app](desktop.md#desktop-app)),
each copy in a folder of its own there, named in the item's `kept.json`;
the user's rules for what's kept without asking, and whether titles are
kept converted, and which kinds of file aren't kept (`keep-rules.json`, `PUT /api/v1/kept/rules`);
and thumbnails of art for titles held neither there nor here (wanted,
upcoming), kept as their art passes through (`art-cache/`, JPEG, 342 px on
the longest side), answering when the server can't be reached, the one
read least lately dropped past `PALANTARR_ART_CACHE_MB`, and each dropped
once its title is held there or kept here. A held title's art is never
copied: it's beside its media. The desktop app sets this itself when it
[keeps a copy](desktop.md#desktop-app) of a server, signing in there itself; the variables are for any other
device's server.

What the server's plugins add to the app (views, widgets, viewers, docs,
datasets) shows on the device too, read each pass and kept as last seen
(`followed-screens.json`). A call for a plugin that doesn't run on the
device (its screens' files and calls, its widgets, viewers and datasets, an
item's files) is passed on to the server as the user signed
in there, whose permissions decide, and only for the device's own user.
Neither the browser's cookies and identity headers nor the server's own
headers are passed on. When the server can't be reached, or wants a login,
the answer is `503` with `needs_server`. `GET /api/v1/followed` says who
the user is there; `/api/v1/followed/` `calendar`, `library/page`,
`search`, `media-types` and `tags` are the server's own merged views, which
its plugins' screens see in place of the device's. Plugin management,
settings, users and groups aren't passed on. The server's plugins' code
always runs framed on the device, with no network, however it's trusted
there.

The server's plugins made for devices (`on_devices` in their manifests)
run on the device itself, on a server that hosts plugins
(`PALANTARR_PLUGIN_HOST`): each one's module is fetched from the server
(`GET /api/v1/modules`, for a user who may keep media offline), and again
when its digest changes. One only offered (`on_request`) is
installed and updated when the device's user asks (`POST
/api/v1/sync/plugins/{plugin}`, `manage_plugins`). See [what one may do there](security.md#plugins-a-device-takes-from-its-server).

| Variable | Default | Purpose |
|---|---|---|
| `PALANTARR_FOLLOWS` | *(unset)* | The server followed: its address (`https://palantarr.example`). Only on a server without `PALANTARR_REQUIRE_AUTH`: its one user's documents follow the user the token names there. |
| `PALANTARR_FOLLOWS_TOKEN` | *(unset)* | That user's bearer token, passed on with every call (the login proxy there checks it). Without it, the server followed must take calls without login. |
| `PALANTARR_ART_CACHE_MB` | `200` | With a data folder, the most its thumbnails of art for titles not held take, in megabytes (`0` keeps none). |

## Standalone plugins

| Variable | Default | Purpose |
|---|---|---|
| `PORT` | `8080` | Port the plugin serves `/v1/*` on. |
| `PALANTARR_SERVER_URL` | *(required)* | Server plugin API URL (`http://<server>:8081`). |
| `PALANTARR_PLUGIN_URL` | *(required)* | URL where `palantarr-server` can reach this plugin. |
| `PALANTARR_PLUGIN_TOKEN` | *(unset)* | Its own token, derived for its id: `palantarr-server plugin-token <id>`. |
| `PALANTARR_PLUGIN_TOKEN_FILE` | *(unset)* | Without `PALANTARR_PLUGIN_TOKEN`, a file it's read from at each registration (it may be written after the plugin starts). |
| `PALANTARR_PLUGIN_ID` | the plugin's own | The id it registers as: a second copy of a plugin is a second id. See [Several of one service](plugins.md#several-of-one-service). |
| `PALANTARR_PLUGIN_NAME` | the plugin's own | The name it's shown by. |
| `PALANTARR_INSTALL_SOURCE` | *(unset)* | Deployment hint (`helm` or `compose`, auto-set by the chart and `compose.yaml`) used to tailor update/uninstall guidance in the Store. |
| `PALANTARR_INSTALL_NAME` | *(unset)* | Helm release name or Compose service name (auto-set by chart / `compose.yaml`). |
| `PALANTARR_INSTALL_NAMESPACE` | *(unset)* | Kubernetes namespace (auto-set by the `palantarr-plugin` chart). |
| `PALANTARR_<PLUGIN>_<SETTING>` | *(per plugin)* | Plugin-specific setting in `SCREAMING_SNAKE_CASE` (locks that setting in the UI). See [Managing plugins](plugins.md#settings-and-secrets). |
| `PALANTARR_REGISTRY_INDEXES` | *(official + bundled index)* | The plugin store's (`registry` plugin's) registry index URLs, set on its pod or service. |
| `RUST_LOG` | `info` | Its log filter: the `palantarr-plugin` chart's `logLevel`, the `palantarr` chart's `plugins.logLevel` for its plugin pods. |

## Data directory (`/data`)

When `PALANTARR_DATA_DIR` is set (default `/data` in container images), palantarr stores:

- `palantarr.db` — SQLite (WAL) database holding users, groups, per-user settings, sealed plugin settings/secrets, known plugins for the Doctor, and per-plugin document storage (including requests and reports).
- `plugins/` — cached `.wasm` components and metadata installed through the UI or reconciled from `PALANTARR_PLUGINS`.
- `files/` — what plugins keep for users that's too large for a document (saves, above all).
- `my-data/` — archives of users' data on their way in or out, each at most 6 GiB and gone within a day.

A user may keep 5 GiB: files, documents and tags together. Their places, tags
and files are read together, so there's a limit to how many: some 70,000 places
or 130,000 files. Size the volume for
your users: the chart's default is 1 GiB.

Back up with `palantarr-server backup <file|->` (a consistent copy of the live database; copying the directory isn't), and keep the sealing key with it, apart. `palantarr-server restore <file|->` stages a backup that the server swaps in when it next starts; `palantarr-server check` opens a copy of the data and exits 0 if this build opens it.
