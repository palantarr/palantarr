# Security model

Who palantarr trusts with what. Part of the [documentation](../README.md).

## Users

palantarr has no passwords, sessions, or OIDC code. A login proxy in front of
it (`oauth2-proxy` from the Helm chart, or your own forward-auth proxy) signs
people in and passes the user on as headers:

- `X-Auth-Request-Email`: who they are. Lowercased, it is the key for anything
  per-user.
- `X-Auth-Request-Preferred-Username`: display name (optional).
- `X-Auth-Request-Picture`: their picture, an `https` URL (optional; any
  other value is ignored).

With `PALANTARR_REQUIRE_AUTH=true` (on whenever the chart's `auth.enabled` is
true), the server refuses the app API to any request without them, and
refuses to start without `PALANTARR_ADMINS`: no one is admin by signing in
first. It reads `true`, `1`, `yes` or `on` (any case) as on, and refuses to
start on a value it doesn't know, so a typo never turns the login off. Behind the
chart's nginx Ingress, the proxy's values replace whatever a browser sends
under those names, so a signed-in user cannot claim to be someone else.

Without it, everyone is the one `default` user, an admin, and user headers
are ignored: nothing vouches for them. So the server then listens on
`127.0.0.1` alone unless `PALANTARR_UI_HOST` says otherwise (Compose and
the chart do, for the web app's pod), and Compose, without its login
overlay, publishes the UI on `127.0.0.1` only; `PALANTARR_BIND` opens it
further. And it answers only by an IP address,
`localhost`, or a name in `PALANTARR_PUBLISHED_ON` (the chart's Ingress host
and `server.publishedOn`), so a page rebound to it by another name (DNS
rebinding) gets `421`.

**The server trusts those headers on the app's port only, and only beside
the login secret.** Behind a login the web app sends `X-Palantarr-Login`
(`PALANTARR_LOGIN_SECRET`) with every `/api` request it passes on, and the
server, compared in constant time, takes the user's headers only with it:
the server refuses to start behind a login without one, and without one
names no user. The chart's
bootstrap Job makes it (Secret `<release>-login`); Compose's login overlay
takes it from `.env`. The web app itself passes on what the login set, so
it is the boundary: what reaches its port past the login can claim to be
anyone. The server listens on two ports:

- **`8080`, the app API**, trusts the login proxy's headers beside the
  secret. Only the web app's pod (which proxies `/api` from behind the
  login) may reach it.
- **`8081`, the plugin API**, never trusts those headers. Plugins register
  there and act for a user only with a grant (below).

Behind the login, `/invite` is open to anyone: a page saying what to do with
an [invite](users-and-login.md#inviting-someone), and a file saying this is a
palantarr server. Both are the web app's own files, the same whatever link is
opened; whether a frontend of that name exists isn't said.

`/get/` is open too: a page offering the
[app files you put there](desktop.md#offering-the-app), with each one's name,
version, size and SHA-256. nginx gives out only files of the app's kinds from that one
folder, mounted read-only, and follows no link out of it. The apps the server
fetches itself, each only if its setting is on, are offered once they match
the SHA-256 in a listing palantarr's release signed
(`PALANTARR_VERIFY_SIGNATURES=false` leaves the signature out); opening the
page fetches none. Anyone who can reach the server can download what's there;
with no folder and no setting on, nothing is.

An invite grants nothing. Who starts in a group is set by an admin
beforehand, by the email they sign in with, never by the link, and only to a
group that may do no more than the admin may.

The app shows a server's address before anyone signs in to it: a page that
answers like a palantarr server can still be somebody else's.

Where the login takes the app's own tokens, one more path of the web app's is
open to anyone: `/app-login`, the provider's issuer and the app's client ID,
no secret. With the bundled Dex the client is one of a family, public, each
good for the device flow alone: someone still has to sign in and approve
the code ([The app's sign-in](users-and-login.md#the-apps-sign-in)).

The chart's NetworkPolicies (`networkPolicy.enabled`, on by default) enforce
this boundary: `8080` from the web app, `8081` from plugins, the web app and
login pods from the ingress controller, and each plugin from the server.
The login takes `X-Forwarded-*` (the client's address, the URL it asked
for) only from `auth.oauth2Proxy.trustedProxies`: private addresses unless
set, since these policies let only the ingress controller's pods reach it.
Where the cluster doesn't enforce them, set it to those pods' range. Compose's, only from its `login` network, which `auth-proxy`
alone shares with it besides Dex.
Outward, a plugin reaches the server, the cluster's DNS
(`networkPolicy.dns`, kube-dns's pods by default) and the public internet,
not the cluster, the LAN or metadata addresses, unless
`networkPolicy.upstreams` lets it; anything else in the namespace is refused both ways. They only
bite where the cluster's CNI enforces NetworkPolicy (`verify` tests them on
Calico); where it does not, keep the server Service unexposed yourself.

The namespace is the trust boundary. Whoever can create pods in it can label
one a plugin and reach `8081`, or mount the server's claim and read its
SQLite file; keep that to admins (RBAC). Only plugin secrets are sealed;
encryption at rest is the storage class's.

Compose draws the same boundary with two networks: `ui` (the web app, the
login proxy) and `plugins` (plugin containers). The server is on both, and
its `8080` listens only on `ui` (`PALANTARR_UI_HOST`), so a plugin
container reaches `8081` and nothing else of palantarr's. Unlike the
chart's, it doesn't keep plugins from each other: `plugins` isn't
`internal`, as they reach the internet and their upstreams through it.
`8081` has no host port but listens on every address in its container,
so the host reaches it by the container's, and its health answers without
a key.

A plugin acts only on calls the server made: every one shows the key the
plugin was issued at registration (`X-Palantarr-Key`), which no other plugin
knows, so one plugin can't send another a user's headers. The SDK refuses a
call without it, except the plugin's manifest and `/healthz`.

## Groups

Every user belongs to a group; the server checks the group's permissions on
every request, never its name. See
[Users and login](users-and-login.md#groups-and-permissions) for the group
table and admin bootstrapping rules.

A plugin acting for a user has that user's permissions, and receives them in
`X-Palantarr-User-Permissions`.

## Plugins

Plugins register themselves with the server, each presenting **its own
token**: `<id>.<HMAC-SHA256 of the id under the plugin token key>`. A token
registers its own id alone, compared in constant time, and the server
checks it before it asks the plugin anything. The key is
`PALANTARR_PLUGIN_TOKEN_KEY`, the one in `PALANTARR_PLUGIN_TOKEN_KEY_FILE`,
or, with neither, one made for the run that no outside plugin knows. No
plugin is given the key, and the key is no token. Anyone holding it derives
a plugin's token: `palantarr-server plugin-token <id>`.

The deployment hands each plugin it runs its own token: Compose mounts each
its own file, the chart's bootstrap Job derives them into a Secret under
each id, and the Kubernetes installer gives each pod a Secret of its own.

**A new plugin starts off.** One the deployment runs itself
(`PALANTARR_DEPLOYED_PLUGINS`), one the installer deployed, and one the
server hosts in-process start on; any other plugin adds nothing until an
admin [turns it on](plugins.md#plugin-token). A plugin that's off (not on for
any service it offers, or, offering none, by its own switch) adds
no screens, fills, docs or datasets, and is never asked for them, so never
given a user's grant for them.

Each registered plugin receives **a key of its own** in the registration
response, which it presents as a bearer token on the plugin API.

**A plugin acts for a user only when the server called it for that user.**
Each call the server makes to a plugin on a user's behalf carries a
**grant**: a short-lived token bound to that plugin and that user.
With its key and that grant, the plugin may call the plugin API as that user,
and with that user's permissions (below), under `/api/v1`:

- the merged views: `/calendar`, `/library/page` and `/library/summary`,
  `/search`, `/media-types`;
- `/me`, `/doctor`, `GET /plugins`, `/host`, `/datasets` and
  `/datasets/{plugin}/{id}`, `/reports/templates`, `/providers/{service}`,
  `/policy/check`;
- requests on other plugins: `/plugins/{plugin}/requests` and its
  `/allowed` and `/status`;
- what it keeps for them: `/store/user/{collection}[/{key}]`;
- an admin's, when it may act with them: `/users` (`manage_users`),
  `DELETE /plugins/{id}`, `/host/install` and `/host/plugins/{id}`
  (`manage_plugins`).

And nothing else: not as another user, not with another
plugin's grant, and not after expiry. With its key alone, for itself, it
registers, says it stopped (`/plugins/stopped`), reads its stored settings
(`/settings/plugin`), emits events and asks who would hear one
(`/events`, `/events/{id}/hearers`), calls the capabilities it was approved
for (`/broker/call`, `/broker/providers`, `/plugin-images/…`,
`/plugins/{plugin}/requests/status`), and keeps its own documents
(`/store/plugin/…`). By a user's id alone (`/store/users/{user}/…`, and
`/store/users` for who it keeps something for) it reaches what it keeps for
a user from a job or an event, and writes there only for one it already
keeps something for: it starts to only in a call for them, so what it
keeps never vouches for a user who never used it. For such a user, with
`request` approved, it asks for an item in their name
(`/plugins/{plugin}/requests[/allowed]` naming `for_user`): held to their
permissions and policies, the plugin taking it asked by the server, with
no grant to act for them. It may also ask who they are now (`/me` naming
`for_user`): their group is the server's to say, never a document's, as a
user may write any document of theirs that follows them to their devices
([Storage](../developing/plugins/settings-and-storage.md#storage)).
`/health` and `/healthz` need nothing. Grants live in server memory and are
cleared on restart. The calling plugin is excluded from merged calls so it
never calls itself, and a brokered call skips every plugin already answering
further up it (`X-Palantarr-Chain`), so no call goes round in a circle.
The chain is what the calling plugin passes on (the SDKs do): one that
drops or changes it only skips plugins in its own call, or makes a fresh
one, which it may anyway. A brokered call answers within one deadline,
fallbacks included; a provider not answered by then is reported failed.

**An upstream account's progress is one user's.** A plugin signs in to its
upstream with one account, so how far that account got (`progress`) is
shown to, and places are saved to it (`progress.write`) from, only the
palantarr user an admin says it is, under the plugin's settings (**Whose
account it is**). Until then it's nobody's: neither read nor written, for
anyone. With no login it's the one user's. It's kept by the server, by the
email they sign in with, and the plugin isn't told; it goes when the plugin
is uninstalled. Change it when you change the account the plugin signs in
with. An upstream's other accounts aren't linked to their users: everyone
else's places are palantarr's own, kept here and not sent on. A plugin
approved for `progress` (Activity's retention rules) reads the account's as
itself, whoever's it is.

The same goes for whatever else a plugin says comes from what its account
did: lists such as "because you watched", how much is unread or how often it
was played (in the library, search, datasets and reports). Everyone else gets
the rest of what it shows. A plugin reading those lists is given them only for
that user, never as itself. The server goes by what the plugin declares
([Contract](../developing/plugins/contract.md#whats-one-accounts)).

**A plugin calls another's capability only when an admin approved it.**
Each capability it uses is declared (`needs`) and refused until approved,
the same way: at install, in its details, or under **Settings → Plugin
permissions**. A refusal names the capability. No capability is named like
an approval (`acts-with.…`, `hears.…`): a plugin needing or offering one is
refused at registration.

**A plugin hears other plugins' events only when an admin approved it.**
Each subscription pattern is approved like a need (`hears.<pattern>`,
`hears.*` for every event); until then nothing matching it is delivered.
An event's `users` reach only a plugin acting with `manage_users`; others
get it without them, and asking who would hear an event, learn only of
users they keep something for (1,000 at a time). A kind others act on as said by one doing that job is
taken only from a plugin serving it: a download's end
(`download.completed`, `.failed`, `.stalled`) only from one offering
`download.submit`, switched on and set up.

**A plugin runs a program outside palantarr only on the user's own
machine, and only as approved.** The desktop app's server is the only one
with a launcher; it's never turned on by a setting, so no container
deployment has one. There an admin approves each program a plugin
declares (`runs.<program>`) with its path, or with none, where the
server fetches the download the plugin names (from the public internet,
held to its declared size and SHA-256, never on its own); the approval
pins the file's SHA-256 and the plugin's declared argument templates, and
either changing refuses launches until it's approved again. A launch fills the plugin's
values into a declared template: no shell, no value that is empty, starts
with `-` or holds a NUL or line break, a path only under a folder an admin
set, a URL not written as a local address, and only the environment a
program needs. Its requests go through an egress proxy of its own, as a
native plugin's program's do: the standard proxy environment (nothing
exempt) and its proxy option where its template has one, reaching public
addresses only, every name resolved and vetted by the proxy (no DNS
rebinding). A program that ignores its proxy settings isn't held by them.
Every launch is logged with its plugin, program and arguments. See
[Programs](../developing/plugins/plugin-api-and-policies.md#programs).

**A plugin gets the files it needs only as an admin approved them.** What
it runs in its own container or in a viewer's frame, and doesn't ship, it
declares in `file_sets`: each an address, a size and a
SHA-256. An admin approves the set (`fetches.<set>`), shown how many there
are, their size and the hosts they come from; nothing of it is run by the
server. Each is fetched when the plugin first asks, from its declared
address on the public internet only (every redirect vetted), at most 512 MiB,
and read by nothing until its size and SHA-256 match. A set declared
otherwise is refused until approved again. They're kept apart for each
plugin, and removed as the set is revoked or the plugin uninstalled.

**Acting for a user, a plugin has their everyday permissions only**:
browsing, requests, their own settings, downloads and keeping offline. An
admin's (managing
plugins or users, approving requests, running fixes) it uses only when its
manifest declares it (`acts_with`) and an admin approves it
(`acts-with.<permission>`): at install, in the plugin's details, or under
**Settings → Plugin permissions**. Reading is held to the same: a
dataset or fill gated on an admin's permission is refused to it. An
admin approves only a permission they hold themselves. No
plugin is approved for anything by being a default or the deployment's own.
A plugin asking for itself, with no user's grant, is no user. A plugin
called by another for the user (brokered, or a merged view it asked for)
acts with no more than its caller had: approved to manage users, it can't
for a caller that isn't.

**A refusal names what was refused.** A call needing a permission or
capability the plugin isn't approved for is a `403` whose body carries
`permission` (`acts-with.manage_plugins`, say, or the capability). The app
opens that plugin's details for an admin, and tells anyone else to ask one.

**Registration hardening:**
- **URL validation (SSRF guard):** the server validates every registration URL
  before probing it, allowing only `http://`/`https://` without embedded
  credentials, a path, a query or a fragment, rejecting link-local/cloud-metadata addresses (`169.254.0.0/16`,
  `fe80::/10`, `0.0.0.0/8`, `::`, `64:ff9b:1::/48`, also IPv4-mapped or
  through NAT64) written out or resolved to,
  never following a redirect, and optionally enforcing a host/domain
  allowlist via `PALANTARR_PLUGIN_ALLOWED_HOSTS` (e.g.
  `.palantarr.svc,.palantarr.svc.cluster.local`). Plugins' own upstream calls
  through the SDK refuse those addresses too, redirects included. What's
  wrong with the URL as written is told back; a name that doesn't resolve,
  or resolves somewhere refused, is told as one where nothing answers
  (`502`), so registering maps no names.
- **Duplicate live-ID refusal:** registering a plugin whose `id` is already
  live is refused: at a different URL with `409 Conflict`, and at its own URL
  with `403` unless the registration presents that plugin's key. Its token
  alone never hands over a live plugin's key, secrets or storage.
- **An id stays where it registered from:** once a plugin stops, its id
  registers again only from the URL it used (a restarted plugin does),
  across server restarts too; from another URL, `409` until an admin
  forgets it (the Doctor's fix for a plugin that stopped). The refusal
  doesn't say which URL holds it.
  A plugin the Kubernetes installer deploys is bound to its pod's Service
  as it's installed, before it first registers and before the trust its
  signature earns and its approvals are recorded: an instance live
  elsewhere loses the id then, and only the pod registers it after, so
  neither goes to another pod holding its token.

Plugins are trusted with the data they return: the app renders their titles,
labels, images and links as text, never as HTML. A plugin's image loads only
from its image proxy (`/api/v1/plugins/<id>/images/`), another site's
`http(s)` URL or a `data:image/`: nothing else on the app's origin, which
the browser asks with the login (`/oauth2/sign_out`). A Home **html** widget keeps
only an allowlist of tags and attributes, and links whose URL parses as
`http`, `https` or `mailto`, or has no scheme and stays on the app's
origin (not `//evil.example`); its images as a plugin's. A plugin's files (screens, docs, images) are
served under a policy that runs no script if one is opened on its own, its
scripts as `text/plain` (with `nosniff`, so no `<script src>` runs one), and
SVGs as attachments. A plugin's docs keep only links and images whose URL
parses as `http`, `https`, `mailto` or relative, an image's relative URL
only within the plugin's docs. A doc gated on a permission is gated
however its path is spelled to the plugin (in any case, with `\`, trailing
dots or an NTFS stream). The app itself runs only
its own scripts and plugin modules (`script-src 'self' blob:`), a plugin's
module only as the shell imports its text from a `blob:` URL, so markup
that slips through runs nothing.

**A plugin's screens run sandboxed by default, or in-app when signed.** Each
unsigned plugin's view or component fill runs in an `<iframe>` with
`sandbox="allow-scripts"` and no `allow-same-origin` (an opaque origin), so it
cannot read the app's DOM, cookies, or storage, and with a Content-Security-Policy
(`default-src 'none'`) that blocks all network fetches, sockets, and
scripts other than its own module. It reaches the app only through the allowlisted host API over
`postMessage`, as the signed-in user, and can call only its own plugin's
backend. Navigation links are restricted to app hash routes; images show only
from `data:` and `blob:` URLs, so no image URL can carry data out. Its own
requests are cross-site and go without the login, so an image on a plugin's
image proxy (`/api/v1/plugins/<id>/images/`, not the rest of the app's
routes) is fetched by the shell and handed to it as a blob: its own
plugin's, or one the host gave it (an item's in a merged view, its
context), never another it names itself: by its path, its route's
parameters or its own backend's answer. Its dialogs and
downloads are the shell's (`confirm`, `prompt`, `download`), drawn as the
app's: the sandbox has no `allow-modals` or `allow-downloads`. A download
is asked of the user first, since the screen's code may ask without a
click. The app frames only its own documents (`frame-src 'self'`), so a
screen can't send its frame elsewhere with what it read, and the shell
answers only the document it started (a nonce on every message). Its
document turns DNS prefetching off (`x-dns-prefetch-control`), so a
hostname in its markup isn't resolved ahead. Not covered: `preconnect`
hints and WebRTC, which no policy blocks: a framed screen can open a
WebRTC connection to an address it names.

That's why no framed screen has threads but a viewer an admin approved them
for (`threads.<viewer>`). Shared memory gives a screen a precise clock,
which an attack that reads its own process's memory (Spectre) needs, and a
WebRTC connection would carry what it read anywhere. So such a viewer:

- is always framed, its document sent with `Document-Isolation-Policy`,
  which has the browser give the frame a process of its own; nothing else in
  its policy differs from any viewer's;
- isn't opened where the browser doesn't isolate it (Firefox, Safari), over
  plain http, or on Android, where browsers put frames together by how much
  memory there is and the page can't tell.

Chromium started with site isolation turned off (a flag or a policy) shares
one process between the app and its frames and still says it isolates them:
approve no viewer's threads for people who run it so.

- **Themes** (`shell.theme` stylesheets) run on the app's origin, so they're
  offered only from plugins whose screens run in-app.
- **Plugins signed by a trusted signer** (verified with keyless cosign
  against the registry's declared OIDC issuer and workflow identity) default
  to running **in-app** (same-origin web component). Any registry can name
  its own signer, so a signature earns that only from a signer the
  deployment trusts: the one that signed palantarr's own registry (its CI
  on `main` and version tags only, building palantarr's own repository; a
  branch, a pull request, or another repository calling its workflow can't
  sign as it), and those in `PALANTARR_TRUSTED_SIGNERS`.
- **Other plugins** (unsigned, or signed by anyone else) default to
  **framed**, locally built images included. An admin can switch any plugin between *Default*, *In-app*, and *Framed* under
  **Plugins → Settings → Screen trust** (stored in `plugin_trust`). Allowing
  an unsigned plugin to run in-app displays an explicit warning and raises a
  persistent amber check in **Doctor** (`unsigned-in-app:<id>`). For local
  development, `PALANTARR_IN_APP_PLUGINS` accepts a comma-separated list of
  plugin ids to run in-app.
- **A followed server's plugins.** On a device following a server, that
  server's plugins' screens always run framed, without the network their
  manifests ask for. One reaches its own files, images and backend on that
  server, and that server's merged views, as the user signed in there; of
  the device, only the item it was opened for. An id also installed on the
  device is always the device's own plugin.
- **What a framed screen may reach.** A plugin declares, in its manifest's
  `connect`, the https origins its screens fetch from (where a model's
  weights are, say). For a **signed** plugin, a framed screen's policy
  allows those origins and nothing else; an unsigned plugin's declaration is
  ignored, and its frame keeps no network. The plugin's page shows what it
  declares and whether that's allowed. An in-app screen is the app's own
  page, so it isn't held to the list: running in-app is the trust.
- **Viewer frames** (a player, a reader, an emulator) get more than other
  framed screens, to play what they open: `connect-src` and `media-src`
  on the server's origin (to stream asset grant URLs), `blob:` and `data:`
  fetches, Wasm (`'wasm-unsafe-eval'`), `blob:` workers, and full screen,
  autoplay and gamepads. The sandbox and opaque origin are the same, so
  its requests to the server still go without the login: what they reach
  there is what's login-free, asset grants and public frontends.
- **Asset grants** (`/api/v1/asset-grants/<token>`) are, with session
  grants, the only login-free routes besides public frontends: the chart
  serves them from Ingresses without the login (as
  `deploy/docker/auth/nginx.conf` does), since a sandboxed frame sends no
  cookie. A token is minted for one asset of one
  item, for a user who may download or keep offline, after their login and
  the policies passed, is unguessable,
  and expires within minutes of its last use, and a day after it was minted
  at most; holding it is the whole permission, and the route serves that
  asset's bytes and nothing else. An asset its plugin converts as it plays
  is served in parts, under the same token. User headers sent to it
  are dropped.
- **Session grants** (`/api/v1/session-grants/<token>`) are the same for a
  [session](../developing/plugins/sessions.md)'s stream, the one WebSocket
  the proxies pass on. The token is minted as the session starts, after the
  login, the viewer's permission and the item's policies, and ends with the
  session. The player's frame may reach the app's own address by WebSocket
  and nothing else, and runs palantarr's code, never the plugin's.
  It never reads the clipboard: a session gets what the user pastes, and only
  if it said it takes it, and what it gives to copy is copied only when the
  user has just asked.
- **The media address** (`PALANTARR_MEDIA_ADDRESS`, if set) answers those two
  routes and refuses every other path, in the web pod and in the server, and
  takes no login. A download or a file to keep gets a grant too, good for an
  hour after its last use; each use checks that its user still may. The
  address, and so where your home is on the internet, is seen by whoever
  resolves its name. An app keeping a copy trusts there only the certificates
  the signed-in server named, by their SHA-256, whatever name or dates they
  carry (told of none, what the device and that app's user trust), and sends it
  nothing of the user's. The pages' policies allow that
  address and no other.
- **A server's own certificate**: an app's user may have it trust an authority,
  one certificate by its SHA-256, or any at all, for that server alone
  ([The app](desktop.md#a-server-with-its-own-certificate)). Whatever's said is
  kept in the app's data folder, asked only after the device's own trust, and
  holds for its calls and its window alike. Any at all leaves nothing between
  the user and whoever is on the way: the server is marked while it's on.
- **Grants in logs:** the web pod's log and Compose's auth proxy's leave a
  grant's token out. An Ingress controller or any other proxy in front logs
  paths too, tokens included: have it leave out what follows
  `/api/v1/asset-grants/` and `/api/v1/session-grants/`, or keep its logs from
  anyone who may not use what's streamed.

- **Files read by a plugin**: a plugin whose need of `assets` you approve
  reads the files of any item of its media types, other plugins' too, for a
  user who may play it and whom the item's policies let, through the server
  (`media.read` in the audit log, with `by=` the plugin). It gets no path
  and no credential of the plugin that has them.

## Signing & supply-chain verification

Official palantarr container images, OCI `.wasm` plugin components, and Helm
charts are signed in GitHub Actions with **cosign keyless OIDC** (Fulcio +
Rekor transparency log) by digest. A keyless certificate names the workflow
that signed: images and `.wasm` components are signed by the reusable
`images.yml`, so that's the identity the registry and the admission policy
expect; charts by `ci.yml`. Any repository can call a reusable workflow,
and the certificate names the workflow either way, so a signer also pins
the source the certificate names (Fulcio's source repository and ref).
`images.yml` refuses to sign unless it's building palantarr's own
repository, from `main` or a `vX.Y.Z` tag on a commit main has (before it
pushes anything), and compiles nothing in the job that can sign: the Wasm
components are built in a job without the signing token.

- **Registry signer pinning:** `registry/index.yaml` declares a top-level
  `signer` (`issuer` + `identity` pattern, `source_repository`, and a
  `source_ref` pattern) that custom registries may also set at the index or
  per-plugin level. A signer that sets no source is held to its issuer and
  identity alone. In a pattern, `*` matches within one
  segment, never across a `/` or `@`, and `{a,b}` either alternative.
- **In-process Wasm & one-click Kubernetes installs:** when installing an OCI
  artifact from a registry that declares a signer, palantarr verifies the
  cosign signature (classic `sha256-<hex>.sig` manifests and OCI 1.1
  Sigstore bundles) against Sigstore's trusted root: the certificate chains
  to Fulcio, the Rekor entry is proven, the signature fell within the
  certificate's validity, and it's over this digest. Then it checks the
  certificate's OIDC issuer, SAN workflow identity and the source the
  signer pins, and (for Kubernetes
  installs) pins the Deployment image by verified digest. The signature
  must bind the version installed (`cosign sign -a
  org.opencontainers.image.version=<version>`, which a Sigstore bundle
  carries on its DSSE statement's subject): the install's own, else its
  reference's tag. One that binds none or another is refused, as is an
  install that states neither, Kubernetes ones included, so a registry
  can't serve an older release, signed by the same signer, as a newer one.
  palantarr's CI binds a release's version, and `main-<commit>` for a build
  of main, which an index lists as `main`: never as a release.
  The trusted root is fetched through Sigstore's TUF repository and
  refreshed daily; offline, the one built into palantarr is used. A
  registry's token realm is asked on the registry's own origin, or else over
  the registry's scheme and on the public internet only.
- **Modes:** `PALANTARR_VERIFY_SIGNATURES` defaults to `auto`: remote OCI
  artifacts from signed registries are verified; local `file://` `.wasm`
  builds, `PALANTARR_PLUGINS_DIR` mounts and what's on loopback (`localhost`,
  `127.0.0.1`, `[::1]`, as a URL parser reads the host; never with a user,
  as in `http://localhost@elsewhere.example/`) run unverified, while a short name (Docker Hub's, or
  an in-cluster host's) or a `:dev` tag is remote like any other; a source
  the Plugin store allows unsigned installs from (**Manage sources**, or
  `require_signature: false` on an install) isn't checked; and any other
  install with no signer is refused. `strict` verifies every install and
  refuses what it can't: loopback, plain URLs, files, or a registry with no
  signer, waived or not. `false` disables verification
  (Doctor reports an amber warning). An index's artifacts are another
  machine's: an index naming a file, a path, loopback or a private address
  is refused, and what it lists is fetched from the public internet only,
  redirects included. A module run unverified is recorded unsigned,
  whatever an earlier install of its id was. A check that runs and fails never
  installs, and what's installed is fetched by the digest that was verified,
  its manifest and layer held to their digests. A plugin installed from the
  app starts again by the digest verified at its install, its module held
  to its hash; under `strict`, one installed unverified doesn't start.
- **The Kubernetes installer** (`server.kubernetesInstaller.enabled`) is
  held by a `ValidatingAdmissionPolicy` to the chart's plugin pod: images
  from `server.kubernetesInstaller.trustedRegistries` (default:
  `image.registry` and the folders of `admissionPolicy.trusted`'s images)
  by digest, a Deployment, Service and NetworkPolicy over
  that plugin's pods only, the NetworkPolicy the chart's, only the folders,
  shared memory, limits, groups and runtime the chart gives that id (never
  what a plugin or a registry asks for), and no node port,
  load balancer or external IP (see
  [Kubernetes](kubernetes.md#opt-in-one-click-kubernetes-pod-installer)).
- **Manual / GitOps Kubernetes installs:** because `helm install` runs outside
  palantarr, cluster-side enforcement belongs in an admission controller. The
  Helm chart ships an optional policy (`admissionPolicy.enabled: true`,
  supporting `kyverno` `Policy` or `sigstore` `ClusterImagePolicy`): every
  pod in the namespace runs only images a signer in `admissionPolicy.trusted`
  covers (palantarr's own and its plugin repositories' by default; add one
  per third-party publisher),
  signed by that signer, ephemeral containers included. A signer's
  `repository` pins the certificate's repository (Fulcio's
  `1.3.6.1.4.1.57264.1.5`, the one extension both engines match); its ref
  isn't pinned there, the subject's ref standing for it (palantarr's:
  `main` or `vX.Y.Z`; for a plugin repository's it's the workflow's commit,
  and the workflow signs only its `main` and `vX.Y.Z`). It admits any image its signer ever signed, an older
  release's too: neither engine checks the version a signature binds, so
  a rollback passes. The chart's own
  third-party images run as the chart pins them, by digest. It is off by
  default: without it, nothing in the cluster checks signatures. `sigstore`'s
  policy-controller enforces only in a namespace labelled
  `policy.sigstore.dev/include=true`, which the chart can't set: an install
  into one without it is refused. Its policies are cluster-wide, so the
  chart's pinned images pass in every opted-in namespace. The policy is an
  ordinary resource, so the bootstrap hook that runs before it on a first
  install isn't checked by it: a release's chart names its own images by
  digest, the bytes its signer signed, so that pod runs those bytes or
  none. A chart with `image.tag` set has no such pin.
- **What's in an image:** each published image carries an SBOM and build
  provenance beside its signature; its base images are pinned by digest.
- **How it's published:** CI pushes and signs only after every check
  passed, and never cancels a run on `main` or a tag (only a pull request's),
  so nothing is left pushed but unsigned. The stack checks (`verify`, the
  Compose stack) run on those signed images: a signature says palantarr's
  CI built it, not that its stack passed. A release's charts and Compose
  bundle are published only after. Actions are pinned to commits and
  the tools they install to versions; secrets reach scripts by environment.
  The desktop installers are unsigned until the project has code-signing
  certificates.

**In-process WebAssembly plugins run in a Wasmtime sandbox.** When
`palantarr-server-wasm` hosts `.wasm` components (`PALANTARR_PLUGIN_HOST=true`),
each incoming request runs with:

- **Memory cap:** 64 MiB per call, all its memories and tables
  together.
- **Instances, tables and their growth capped** per call too; growing past
  a cap traps.
- **Deadline:** a call ends after 60 seconds, computing or waiting (its own
  requests included), with a `504`, and a plugin still running then traps.
  A busy plugin keeps yielding to the server, so one in a loop holds none
  of its threads. Its requests connect within 10 seconds; a plugin
  runs 16 calls at once; an answer is capped at 128 MiB. So one plugin
  may hold up to 3.25 GiB at once (16 × (64 MiB memory, a 16 MiB request,
  a 128 MiB answer)): size the server's memory for the plugins it hosts.
- **No shell, and only the directories an admin gave it:** a plugin opens
  the directories an admin set in its `directory` settings (read and write),
  never its own defaults; nothing else on the server's filesystem.
- **Outbound HTTP allowlist:** `wasi:http/outgoing-handler` permits only hosts
  listed in the plugin manifest's `allowed_hosts` (exact host, `host:port`, or
  `*.domain` over two labels at least; never `*`, `*.com` or loopback) or in URLs an admin stored in its
  settings (never its own defaults); all other outbound requests are
  denied. Testing a list entry opens none of its hosts: a hosted plugin
  tests an entry against the hosts its saved settings open. An address is judged however it's spelled (`2130706433` and
  `127.1` are 127.0.0.1, and an IPv4 address carried in IPv6, mapped,
  compatible, SIIT, NAT64 or 6to4, is itself; Teredo's is its client's). Loopback (the server
  itself) is reached only by an exact `host:port`: the host's bridge to the
  plugin port, or an admin's URL. A host is judged by where it leads: the
  name is resolved, every address vetted, and the connection made to those
  addresses only. A host the plugin names for itself must lead to the
  public internet (not this machine, a private, site-local, benchmarking,
  discard-only, documentation or reserved network, or link-local); an admin's may lead anywhere but link-local.
  A plugin may hold a request to less than that (its client's reach, in
  `x-palantarr-reach`, taken off before it's sent); a reach the server
  doesn't know is denied.
  No proxy from the environment is used: it would resolve the name itself.
- **Plugins' own HTTP client** (the SDK's `Client`) resolves the same way:
  no name leads it to a link-local address, nor a redirect. Built with
  `Reach::Public` (for a URL a user typed), it reaches the public internet
  only; with `Reach::Network` (for a URL an admin typed), anywhere but this
  machine or a link-local address; with `only_where`, it fetches only from URLs its judge passes. Every
  redirect is held to both, and one to another host or port takes none of
  the request's own headers (its keys, however named) but `Accept`,
  `Content-Type`, `Range` and `User-Agent`, nor a `Referer`.
- **Only the server calls it:** its loopback port answers a call only with
  the key the plugin was issued (its manifest and health are anyone's), as a
  native plugin does. Its settings and its key to the server's plugin API
  come only with a call made with that key.
- **None of the server's environment:** a hosted plugin's settings are
  what an admin stored, then its defaults. The server's environment holds
  palantarr's own secrets and is never read for a plugin.
- **Integrity verification:** `wasm_sha256` digests from the registry index (or
  install request) are verified before compilation. An index's `wasm` that
  no signature or digest reference pins (a URL, or an unsigned registry's
  tag) must name one. A mismatch says so without the module's own hash.

### Plugins a device takes from its server

A device keeping a copy of its server runs that server's plugins for
devices in its own plugin host ([Desktop](desktop.md)). Following the
server approves nothing for them. One may:

- answer the device's own server, and call its plugin API as the user it's
  asked by, with their everyday permissions (browse, request, their own
  settings, keep offline, save files), as any plugin with nothing
  approved may;
- keep its own settings and documents.

All else waits for the device's user, on its **Plugins** page: acting
permissions, other plugins' capabilities, events, and serving others: one
that offers any service is off, its screens too, until switched on there.
Unlike a plugin installed there, the hosts its manifest names stay shut:
only an address the user sets in its settings opens. It gets no folder
unless one is set there. Its screens are framed: a server hands over
no signature, so `PALANTARR_VERIFY_SIGNATURES=strict` refuses it. What's
approved on the device stays approved for the same server's later versions,
and goes when the plugin does. A module is held to the digest the server
listed, which says it arrived whole, not that the server is honest: the
sandbox and these limits are what hold it. A plugin the user installed is
never replaced, and a module that isn't for devices, or says it's another
plugin than asked for, is refused.

One that's given something of the device's, its folders say
([Device folders](../../plugins/device-sync/docs/README.md)), is only
offered: the device's user installs it, held to the digest listed then, and
a later version waits to be asked for, so a server can't put its own in
place of one that holds a folder. It may do no more than the others.

## Policies (what a user sees)

Policy plugins (such as the
[Age restriction plugin](../../plugins/age-restriction/docs/README.md)) decide which items
each user may see. The server applies every policy not switched off under
**Providers** to every merged answer and request before returning it, so
hidden items reach neither the user's browser nor plugins acting for them. A
policy covers the media types its offer names (none: every type) and is told
of those items alone. Policies **fail closed**: if one cannot answer, or isn't
set up, the server hides every item it covers from that merge, with the
failure beside it, and the Doctor reports the missing settings. While the
Providers order can't be read, everything is hidden. An image is an opaque
reference: the image proxy serves any of a plugin's to a user who may
browse, and policies hide the items its references are handed out with,
not the image. Its answers run nothing opened on their own (`nosniff`, a
`sandbox` policy), and an artwork source's URL that leads to another host
as a path (`//host`) is dropped.

## Public frontends (opt-in anonymous access)

Nothing in palantarr is public by default. Every custom frontend starts with
`public: false` and requires sign-in when `PALANTARR_REQUIRE_AUTH=true`. An
admin may explicitly opt a custom frontend into unauthenticated read-only
access under **Settings → Custom frontends** (`public: true`), which exposes it
at `/p/<slug>` and `/api/v1/public/frontends/<slug>/...`.

- **Fixed anonymous principal:** every request under `/api/v1/public/...`
  ignores all incoming `X-Auth-Request-*` headers and executes strictly as
  `id: "anonymous"`, `group: "anonymous"`, with only the read-only `browse`
  permission (zero settings, request, download, or admin permissions).
- **Strict scope & read-only methods:** only `GET` requests for the target
  public frontend's declared views, widgets/fills, plugin UI assets, and theme
  stylesheets are served. Non-public frontends return `404`; out-of-scope
  plugins/fills return `403`; mutations (`POST`/`PUT`/`DELETE`) are refused.
  Scope is by plugin: a plugin in a public frontend serves every fill and
  `GET` of its backend, not only those the frontend shows, so add only
  plugins all of whose screens may be public.
  One of some media types shows those alone.
- **Policy enforcement:** active policy plugins (e.g. age/content restrictions)
  still run for the `anonymous` principal whenever a public frontend's plugin
  calls merged endpoints on the server.
- **Reverse-proxy header stripping (defense in depth):** when exposing `/p/`
  and `/api/v1/public/` without login, your ingress or proxy MUST strip all
  client-supplied `X-Auth-Request-*` headers (`X-Auth-Request-Email`,
  `X-Auth-Request-Preferred-Username`, `X-Auth-Request-Picture`,
  `X-Auth-Request-User`, `X-Auth-Request-Groups`,
  `X-Auth-Request-Access-Token`). In the Helm chart,
  set `ingress.publicRoutes.enabled: true` (off by default) to create a
  dedicated unauthenticated Ingress (Traefik and a Gateway strip the headers; nginx can't
  without a snippet, so the web app's nginx drops them on `/api/v1/public/`,
  `/api/v1/asset-grants/` and `/api/v1/session-grants/`, the login-free
  paths); `deploy/docker/auth/nginx.conf` strips those headers on `/p/` and `/api/v1/public/` automatically.
- **No dot segments:** a proxy picks a route, and whether it asks the
  login, by the path with its `.` and `..` segments resolved; the server
  routes the path as written. So a path with one (raw or `%2e`) is refused
  with `400`, by the web app's nginx and by the server, and a login-free
  prefix can't lead to another route.
- **Doctor visibility:** whenever one or more custom frontends are public,
  **Doctor** raises a persistent amber warning (`public-frontends`) listing
  every exposed `/p/<slug>` path so admins never lose track of what is public.

## Secrets

palantarr's own secrets (the plugin token key, the login client secret, the
sealing key) come from the environment.

A plugin's secret settings (API keys, passwords) come from the plugin's own
environment, or are stored by an admin in palantarr. Stored secrets are sealed
at rest with ChaCha20-Poly1305 under `PALANTARR_SECRET_KEY` (or the key in
`PALANTARR_SECRET_KEY_FILE`, made its owner's alone: mode `0600`, or on
Windows an access list of the owner), with associated data bound
to `<plugin>/<setting>` so a ciphertext cannot be moved across plugins or
settings. A server with a data directory and no key doesn't start, nor one
whose key file others can read or change (on Windows, anyone but its owner,
the system and administrators holding more than seeing it's there), and
`palantarr-server check` refuses it too. A key file inside the data directory is
accepted: the desktop app keeps its there (one user, one machine), and
`backup` copies the database and the users' own files alone. On a server keep it apart (Compose's
own volume, the chart's Secret): a copy of the folder carries what opens
its secrets.
Each plugin fetches only its own secrets using its key; the browser learns only
whether a secret is set (in a list, by the fields secret when it was sealed
as well as those declared secret now), and secrets are never logged: errors
from a plugin's
upstream calls show where they failed without the query string (where some
upstreams take their key), and settings, tokens, grants and plugins' keys
print only whether they're set. A secret kept while an admin edits a list entry stays with the
URL it was kept for: an entry pointed somewhere else needs its key again, as
does a plugin whose other settings change, its lists' keys included (a list
saved as it was changes nothing). Only a URL's scheme and host are
compared without case, and a trailing slash ignored: a path or query changed
only in case is somewhere else.

## Stored data

Each user's settings are keyed by their signed-in id. Importing a settings file
always writes into the signed-in user regardless of who exported it. Exports
contain only that user's settings, never secrets.

## The browser

The web pod sends `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`,
a referrer policy, a `Permissions-Policy` refusing the camera, microphone,
location, payments and USB, and a content security policy refusing framing,
plugins' `<object>`s, other bases and form targets, and images and
connections over plain http. HSTS is the Ingress's, with TLS: ingress-nginx
sends it itself, and the chart's Traefik Middleware does. The chart's
HTTPRoute sends it when palantarr's address is `https` (`auth.cookieSecure`,
or `ingress.publicUrl`).
The Plugin store links a registry's `source` and `docs` only when they're
`http(s)` URLs. Live events tell a browser what
changed (kind, plugin, media type), never the data: refreshing, it fetches what
its user may see. Whether a user hears of an item's event, the policies say
of the item as its plugin describes it, asked once and for no one: the
plugin is never handed a listener's grant. A plugin sending events faster
than the server takes them is refused (`429`).

The web app and `/api` share one origin (proxied by nginx), so no CORS is
needed. Without login the server answers cross-origin calls only from the
desktop and mobile apps (`tauri://localhost`, `https://tauri.localhost`), so
no other site's page can call it from a visitor's browser. Not
`http://tauri.localhost`: in a browser, that's whatever answers on loopback
port 80.

CORS keeps another site from reading; a form or `fetch` can still send. So
the app's API takes a write (anything but `GET`, `HEAD`, `OPTIONS`) only
from its own pages or those apps: `Sec-Fetch-Site` is `same-origin` (or
`none`), or, from a browser without it, `Origin` is the app's name; other
writes get `403`. A client that isn't a browser sends neither, and is let
through: so is a browser too old to send either (every current one sends
`Sec-Fetch-Site`). A write's body is JSON (`415` otherwise, as for a
bodiless one saying it's anything else), so a form can't pose as one. Under
`/api/v1/sync/files/` alone it's `application/octet-stream`, which no form
can send either. Reads
that do something are held to the same: a plugin's app, opening a viewer,
and the Doctor (which asks every plugin).
