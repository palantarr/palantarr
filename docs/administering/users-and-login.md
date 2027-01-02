# Users and login

Part of the [documentation](../README.md).

## Login

palantarr has no passwords, sessions, or OIDC code of its own. A login proxy
in front of the web app authenticates users and forwards their identity in
HTTP headers (`X-Auth-Request-Email` and optionally
`X-Auth-Request-Preferred-Username` and `X-Auth-Request-Picture`). See
[Security](security.md) for how those headers are isolated.

With no login in front, palantarr runs single-user: everyone is the local
`default` admin user.

On Docker Compose, the login overlay (`compose.auth.yaml`) puts the same
proxy in front, with a bundled Dex or your OIDC provider
([Docker Compose](docker.md#multi-user-login-forward-auth)).

On Kubernetes, one of:

1. **Your OIDC provider** (`auth.enabled=true`, `auth.oidc.*`): the Helm chart
   runs `oauth2-proxy` in front of the Ingress, wired for nginx or, with
   `ingress.className=traefik`, Traefik; with `ingress.controller=gateway`,
   an HTTPRoute's `ExternalAuth` filter, or the Gateway's own policy
   (`ingress.gateway.loginPolicy`). `auth.oidc.existingSecret`
   (`client-id`, `client-secret`) keeps your provider's client out of the
   values, and Git. See [Kubernetes](kubernetes.md). The chart's `oauth2-proxy` is set
   up by its alpha config (`files/oauth2-proxy.yaml`, Compose's too); a
   provider other than OIDC (GitHub, say) is `auth.oauth2Proxy.provider`, in
   that config's provider fields. `auth.oauth2Proxy.trustedProxies` are
   the CIDRs the ingress controller or the gateway's proxies connect from,
   the only addresses it takes `X-Forwarded-*` from: every private one unless
   set, as the chart's NetworkPolicies let only those pods reach it. Set it
   (their pods' range) where the cluster's network doesn't enforce them, and
   with `networkPolicy.enabled=false`, where it's required. A provider whose certificate is by an authority of
   your own: put its certificate in a ConfigMap under `ca.crt` and name that
   in `auth.oidc.caConfigMap`. One on the LAN also needs its address in
   `networkPolicy.upstreams`.
2. **Bundled Dex** (`auth.enabled=true`, `auth.dex.enabled=true`): local test
   accounts for trying palantarr out. `deploy/helm/palantarr/ci/minikube-values.yaml`
   is a working example.
3. **The cluster's own login** (an `oauth2-proxy` or Authelia behind a
   Traefik Middleware or an nginx auth-url): leave `auth.enabled=false` and
   name it in `auth.external` (`traefikMiddlewares`, `nginxAuthUrl` and
   `nginxSigninUrl`, or a Gateway's `gatewayFilters`). The login's answer replaces the user headers a browser
   sent (Traefik and a Gateway clear them first), and the server requires them. It must
   pass `X-Auth-Request-Email` (and `-Preferred-Username` and `-Picture`,
   if it has them).
   Behind nginx it's an auth-url: Traefik Middlewares alone set no user
   there, and the chart won't render.
4. **Any other forward-auth** (Istio ext-authz, say): leave both off and
   `ingress.enabled=false`, set `server.requireAuth=true`, and have it pass
   those headers to `palantarr-web`. The chart's nginx Ingress with nothing
   to set the user won't render.

With the first two, `auth.emailDomains` says whose emails may sign in
(Compose: `PALANTARR_OIDC_EMAIL_DOMAINS`); `["*"]`, the default, is anyone the
provider accepts.

`auth.bearerTokens.enabled` (Compose: `PALANTARR_AUTH_BEARER_TOKENS=true`)
takes OIDC ID tokens as bearers, issued to the login's client or one of
`auth.bearerTokens.audiences` (Compose: `PALANTARR_OIDC_EXTRA_AUDIENCES`),
`palantarr-cli` and `palantarr-app` by default. That is
[the command line's own login](../operating/cli.md#behind-a-login), by the
device flow, [the app's](#the-apps-sign-in), and scripts calling the
[public media API](../developing/palantarr/media-api.md). The bundled Dex
registers each audience as a public client, for the device flow alone.

### The app's sign-in

The desktop and Android app shows a server's own page, whose login works as
in a browser. To [keep a copy](desktop.md#desktop-app) of the server it signs
in itself, by the device flow, as a client of its own, so its access is
revoked apart from the command line's. That takes:

1. bearer tokens on (above);
2. with your own provider, a client `palantarr-app`: public, allowed the
   device grant and refresh tokens (`offline_access`), **several at once for
   one user**: each device holds its own. A provider that keeps one for a
   user at a client (Dex does) signs the first device out when a second
   signs in. A provider that picks
   client IDs itself: name its ID in `auth.bearerTokens.appClientId` and
   among the `audiences` (Compose: `PALANTARR_APP_LOGIN_CLIENT_ID` and
   `PALANTARR_OIDC_EXTRA_AUDIENCES`).

The web app then tells the app where to sign in, at `/app-login`: the issuer
and that client ID, no secret, readable without signing in (the chart's
Ingress or HTTPRoute, and Compose's proxy, ask no login for that one path).
With the bundled Dex, which keeps one login for a user at a client, it
hands each sign-in a client of its own, `palantarr-app-000` to `-fff`,
drawn at random, and the token is still for `palantarr-app`. Dex makes
these as it starts, a log line each. Two devices of one user can draw the
same one: 1 in 4,096 for two devices, about 1 in 90 among ten. The earlier
one is then signed out: it says so, keeps what waits to be sent, and
signing in again draws another.

`/app-login` isn't there with bearer tokens off, or in a chart whose `audiences`
leave the client out. The app then opens the server's own page to sign in, and
keeps no copy.

### The app's sign-in behind the cluster's own login

Behind `auth.external`, the chart can't see whether that login takes the app's
tokens, so it's off until you say so. The login has to:

1. take an OIDC ID token sent as `Authorization: Bearer`, checking its
   signature, issuer and expiry, for the audience `palantarr-app`, and treat
   any other as not signed in. An `oauth2-proxy`:
   `--skip-jwt-bearer-tokens=true` and `--oidc-extra-audience=palantarr-app`;
2. answer it with the same `X-Auth-Request-Email` (and the others) as a
   browser's session, in place of any the client sent: the server believes
   those headers and never looks at the token;
3. hold it to the same rules. One that lets in by group needs the groups in the
   token: `scope: groups`.

Such a login lets that token in to every site it's in front of. Where it
guards others too, give palantarr one of its own (another `oauth2-proxy`, with
its own Middleware or auth-url).

Your provider needs the client [above](#the-apps-sign-in), at an issuer that
devices reach from wherever they are. Then:

```yaml
auth:
  external:
    traefikMiddlewares: [login-palantarr@kubernetescrd]
    appLogin:
      issuerUrl: https://login.example.com/dex
      scope: groups       # only where the login goes by them
      perDevice: 1        # only for a provider that keeps one login a user at a client
```

The chart opens `/app-login`, and nothing else, without the login: the web app
answers it itself, with the issuer and the client ID. What goes wrong when the
login doesn't do its part: with 1 missing, the app signs in, and says the
server doesn't take it; with 2, anyone could pass for someone else, as they
could without the app.

`perDevice` is for Dex, where a user's second device would sign the first out:
each sign-in draws one of 16 clients (`2`: 256, `3`: 4,096), `palantarr-app-0`
to `-f`, and two devices of one user draw the same one that often. Dex's
config, with the list written out to `-f`:

```yaml unchecked: Dex's own config
staticClients:
  - id: palantarr-app
    name: palantarr app
    public: true
    redirectURIs: [/device/callback, /dex/device/callback]
    trustedPeers: [palantarr-app-0, palantarr-app-1]
  - { id: palantarr-app-0, name: palantarr app, public: true, redirectURIs: [/device/callback, /dex/device/callback] }
  - { id: palantarr-app-1, name: palantarr app, public: true, redirectURIs: [/device/callback, /dex/device/callback] }
```

### A lost device, or someone who left

A device proves who it is with an ID token, and renews it with a refresh
token when it lapses. Ending the refresh token at the provider signs the
device out; the ID token it already has works until it lapses, 24 hours at
most with the bundled Dex.

- **Your own provider**: revoke the device's session or refresh token there,
  or disable the account.
- **The bundled Dex** has no page to sign one device out, and its refresh
  tokens don't expire. It keeps them in memory: restarting it signs every
  device out, and each signs in again. Taking an account out of its config
  restarts it (the chart) or needs a restart (Compose), and that person can't
  renew or sign in again.

### Apps that sign in with a password

E-readers and other apps that can't follow the browser login send a username
and password instead. List the paths they use in `auth.basicAuth.paths` (each
plugin's guide names its own) and the accounts in `auth.basicAuth.htpasswd`
(or `existingSecret`, key `htpasswd`), each name a user's email and each
password a bcrypt hash (the chart refuses any other in `htpasswd`):

```sh
htpasswd -nbB alice@example.com 'a-password'
```

On those paths the web pod lets in a browser signed in as usual or a listed
username and password, and passes that user on, slowing a client past a
burst of tries (`429`). The list is the deployment's: palantarr still stores
no passwords. A name that's an admin's email is that admin there. On Compose, the same is
`PALANTARR_BASIC_AUTH_PATHS` and `PALANTARR_BASIC_AUTH_USERS`
([Docker Compose](docker.md#apps-that-sign-in-with-a-password)).

### The user's picture

The login's `oauth2-proxy` (the chart's and Compose's) passes the provider's `picture` claim as
`X-Auth-Request-Picture`, and the app shows it beside the user's name. Only
an `https` URL is taken; anything else is ignored. Google, Microsoft Entra ID
and Keycloak (with a picture set) send one; the bundled Dex has no pictures.
A picture chosen in **Your
settings** is shown over the login's.

## Signing in with a media server's account

Connect both to one OIDC provider: palantarr (above) and the media server,
by whatever OIDC or SSO support it has. People then sign in to each with the
same account. A media server that can't sign in by OIDC keeps its own
accounts, unless a forward-auth proxy that takes its sign-in stands in front
of palantarr and passes `X-Auth-Request-Email`.

## Groups and permissions

Every user belongs to a group. The server enforces permissions on every
request:

| Group | Permissions |
|---|---|
| `admin` | Everything: managing users and groups, installing plugins and approving their permissions, plugin settings, approving requests, and running Doctor fixes |
| `user` | Browse and search, make and withdraw their own requests, save their own settings, download, keep titles offline |
| `guest` | Browse and search; settings last for the current browser tab only |

New users are recorded automatically on first sign-in and join `user`. Admins
can change a user's group on the **Users** page; the last remaining admin
cannot be demoted.

### Groups of your own

The built-in groups can't be changed. **Users → New group** makes another,
with any of these:

| Permission | Lets them |
|---|---|
| `browse` | See the library, calendar and search, and plugins' screens |
| `request` | Ask for titles, and withdraw what they asked for |
| `own_settings` | Have their settings saved |
| `keep_offline` | Keep a title on their device, inside the app; open titles in a viewer |
| `download_media` | Save a title's files, or all of them as a zip; open titles in a viewer |
| `approve_requests` | Approve or decline anyone's requests |
| `manage_plugins` | Install, set up and remove plugins; this installation's settings |
| `manage_users` | Move people between groups, and make, change and remove groups |
| `run_fixes` | Run the Doctor's fixes and scheduled jobs |

- A group may do what's ticked and nothing else; one with neither
  `keep_offline` nor `download_media` can't open titles in a viewer that
  reads their files.
- Nobody gives a permission they don't have, by a group or by moving
  someone into one.
- A change applies at once.
- A group has an id, shown beside it (`family-3f9a1c07`), which is what a
  plugin's setting names it by. Renaming the group keeps its id; an id is
  never used again.
- A group is removed once nobody is in it. Its frontend lock goes with it,
  and a frontend open to it alone is left to admins.
- Limits and rules a plugin keeps by group (age limits, say) start empty for
  a new group.

`keep_offline` and `download_media` are what the app offers and the server
answers, not copy protection: whoever can open a file can copy it.

## A frontend for a group

A custom frontend is the app cut down for some people: the screens it has,
the media types it shows, large controls, and what a device that keeps a
copy starts by keeping offline. **Settings → Custom frontends** makes one, or
enables one a plugin has ready-made (books and audiobooks alone, say). It
opens at `/f/<slug>`.

- **Allowed groups** says who may open it. **Per-group lock-in** makes it
  all a group sees.
- Its media types are enforced by the server: to someone locked to it, any
  other type is in no list, search, calendar, download or event, nor in what
  a plugin reads for them. Someone who isn't locked to it can still open the
  whole app.
- On a device keeping a copy, the app opens in it, offline too.
- Its offline rules start a device's own once. What the person chooses on
  the device after that stays.

## Inviting someone

**Settings → Custom frontends → Invite** gives a link and a code to scan. The
link (`https://media.example.com/invite/reading`) opens in any browser with
what to do, and the app takes it in its setup. It names the server and the
frontend and nothing else: it holds no secret, lets nobody in and changes
nobody's group.

Someone new starts in `user`. To have them start in another group, add the
email they sign in with, under the invite or on the **Users** page, before
they first do. Someone who has signed in
already is moved there instead. Your login has to let them in too:
palantarr has no accounts of its own.

The invite's page links to `/get/`, where they
[get the app](desktop.md#offering-the-app) if you offer its files.

Both pages are read before signing in: the chart's Ingress or
HTTPRoute, and Compose's proxy, ask no login for `/invite` and `/get`. Behind a login of
the cluster's own (`auth.external`), leave those paths out of it; the app
otherwise can't tell a palantarr server from any other site with a login,
and says so.

## Assigning admins

`PALANTARR_ADMINS` (the chart's `server.admins`) lists the admins' emails.
Those users are always admins and cannot be demoted in the app. Behind a
login it's required: the server refuses to start without one, the chart
refuses to render, and Compose's login overlay to start. The local stacks
name the bundled Dex's `admin@example.com`.

## Age limits

To restrict what specific groups or users can see (by age rating, unrated
items, or hidden media types), install the
[Age restriction plugin](../../plugins/age-restriction/docs/README.md) from **Plugins**. An
**Age limits** view then appears for admins beside **Users**.
