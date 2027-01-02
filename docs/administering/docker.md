# Running with Docker Compose

Part of the [documentation](../README.md).

The best way to host palantarr on one machine. Plugins run
**in-process** by default; [Deployment modes](deployment-modes.md) compares
that with containers of their own.

## Start palantarr

<!-- tabs -->

### Latest release

Unpack the release's Compose files (`compose.yaml`, the login and media
overlays, and `.env.example`) into a new directory:

```sh
mkdir palantarr && cd palantarr
curl -L https://github.com/palantarr/palantarr/releases/latest/download/palantarr-compose.tar.gz | tar xz
cp .env.example .env
```

Its images are pinned by digest, so it runs exactly what was released;
`PALANTARR_TAG` doesn't change them.

### Git

```sh
git clone https://github.com/palantarr/palantarr.git
cd palantarr
cp .env.example .env
```

<!-- /tabs -->

`.env` works as it is: it sets the images' tag, and has every other setting
commented out ([below](#configuring-env)). Pull and start:

```sh
docker compose pull
docker compose up -d
```

To run images you build yourself, use Git and build them in place of the
pull (bash and Docker; the first build is slow). The Plugin store has nothing
of yours to install, so the default plugins run as containers. In `.env`:

```dotenv
PALANTARR_DEFAULT_PLUGINS=
COMPOSE_PROFILES=defaults
```

```sh
./palantarr.sh build server-wasm web plugin-registry plugin-library plugin-calendar plugin-search
docker compose up -d
```

Another plugin is built the same way (`plugin-<name>`), its profile added to
`COMPOSE_PROFILES`.

Open `http://localhost:8080` and add plugins ([below](#plugin-configuration)).
`COMPOSE_PROFILES=demo` runs the demo plugins, sample data to look around
with.

Only this machine can open it. Without login ([multi-user login](#multi-user-login-forward-auth))
everyone is the one admin, who can install plugins, so the UI listens on
`127.0.0.1`: set `PALANTARR_BIND=0.0.0.0` to open it to your network, with login
on or on a network you trust. Reached by a name (`nas.lan`), add it:
`PALANTARR_PUBLISHED_ON=0.0.0.0,nas.lan`.

### Large media by an address of its own

Where a tunnel or proxy in front of the UI won't carry video, films, downloads
and streams can come by another name, pointing straight at your machine. In
`.env`:

```dotenv
PALANTARR_MEDIA_ADDRESS=https://media.example.com
# Its certificate, if it's self-signed or by an authority of yours:
PALANTARR_MEDIA_CERT_FILE=./media.crt
```

Behind it goes a proxy of yours that ends TLS and passes everything to `web`
(or to the login's proxy) with the `Host` header, port included, as it came,
and WebSockets passed on. palantarr answers nothing there but short-lived
grants. The server tells the apps the certificate's
fingerprint: restart it after a renewal. What trusts the certificate, and the rest of the rule are as
[on Kubernetes](kubernetes.md#large-media-by-an-address-of-its-own); each
variable is in [Configuration](configuration.md#large-medias-address).

## Configuring `.env`

`.env` holds your settings beside `compose.yaml`, which an upgrade replaces.

### Settings

Only `PALANTARR_TAG` is required, and `.env.example` sets it. Every other
setting is in there too, commented out: take the `#` off a line to change it.

| Variable | Default | Purpose |
|---|---|---|
| `PALANTARR_TAG` | `main` in `.env.example` | The images' tag: a release's version, or `main` for the latest build. |
| `PALANTARR_PORT` | `8080` | Port the web UI listens on on your machine. |
| `PALANTARR_BIND` | `127.0.0.1` | Address the web UI listens on: `0.0.0.0` opens it to your network. |
| `PALANTARR_APPS` | *(none)* | A folder of the app files people get at `/get/`, with no login ([Offering the app](desktop.md#offering-the-app)). |
| `PALANTARR_CLIENT_ANDROID_ENABLED`, `_LINUX_`, `_WINDOWS_`, `_MACOS_` | `false` | `true` has the server fetch that app from its release and offer it at `/get/` ([Offering the app](desktop.md#offering-the-app)). |
| `PALANTARR_SECRET_KEY` | *(made in the `secret-key` volume)* | The key sealing secrets saved from the UI (`openssl rand -hex 32`), kept apart from the data. |
| `PALANTARR_PLUGIN_TOKEN_KEY` | *(made in the `secret-key` volume)* | The key each container plugin's token is derived from. No plugin gets it: the server writes each plugin service its own token into the `plugin-tokens` volume, and each mounts only its own (Docker Engine 26 or later). |

What each does, and the rest: [Configuration](configuration.md).

### Plugin configuration

<!-- tabs -->

#### In-process

The default: WebAssembly plugins inside the server's container. Install them
from **Plugins**, or declare them in `.env`. On first start the server
installs the [default plugins](plugins.md#default-plugins) from the store:

```dotenv
PALANTARR_PLUGIN_HOST=true
PALANTARR_DEFAULT_PLUGINS=calendar,library,search
# Optional: declare plugins to load on startup (comma-separated)
# PALANTARR_PLUGINS=reports,palantarr-requests
```

The plugin store itself is a container of its own (`plugin-registry`),
always on.

Configure each plugin's URL and API key in the app under **Plugins → Settings**
(secrets are sealed at rest, with the key in the `secret-key` volume or `PALANTARR_SECRET_KEY`).

#### Distributed

Runs plugins as containers alongside `palantarr-server`, each under a
Compose profile: `.env.example` names every plugin's, beside its settings
(`demo` starts every demo plugin).
To run the lean server with container plugins only, switch the server image
(uncomment `.env.example`'s `PALANTARR_SERVER_IMAGE` line: a release's names
its digest), disable the in-process host, and enable the Compose profiles
you want in `.env`, then re-run `docker compose pull && docker compose up -d`:

```dotenv
PALANTARR_SERVER_IMAGE=ghcr.io/palantarr/images/palantarr-server
PALANTARR_PLUGIN_HOST=false
PALANTARR_DEFAULT_PLUGINS=
COMPOSE_PROFILES=defaults,reports,palantarr-requests
```

The lean server can't install the
[default plugins](plugins.md#default-plugins), so the `defaults` profile
runs them as containers, with `PALANTARR_DEFAULT_PLUGINS` left blank.

Enter each plugin's settings (a URL, an API key) under **Plugins →
Settings**, where secrets are sealed, or set them in `.env`, which locks them
in the app: `.env.example` lists every plugin's.

URLs are as the plugin container reaches the upstream service (on Docker
Desktop, a service on your host machine is `http://host.docker.internal:<port>`).
Optionally set its `PUBLIC_URL` for browser links.

A plugin service you add yourself isn't one the server writes a token for:
give it its own, `docker compose exec server palantarr-server plugin-token <id>`,
as `PALANTARR_PLUGIN_TOKEN`. It starts off until an admin
[turns it on](plugins.md#plugin-token).

<!-- /tabs -->

## Multi-user login (forward-auth)

By default, Docker Compose runs palantarr in single-user mode (`default` admin
user, no login). To enable multi-user accounts, roles, per-user settings, and
request approvals, layer `compose.auth.yaml` on top of `compose.yaml`. It
starts only with an admin and secrets of your own, so make a cookie secret,
and a login secret the same way:

```sh
openssl rand -base64 32 | tr -- '+/' '-_'
```

In `.env`, to try it with the bundled accounts below (any value does for the
client secret):

```dotenv
PALANTARR_ADMINS=admin@example.com
PALANTARR_AUTH_COOKIE_SECRET=<generated-cookie-secret>
PALANTARR_LOGIN_SECRET=<generated-login-secret>
PALANTARR_OIDC_CLIENT_SECRET=<client-secret>
```

```sh
docker compose -f compose.yaml -f compose.auth.yaml up -d
```

This adds three services in front of `web`:

- **`auth-proxy`** (`nginx`): listens on `${PALANTARR_PORT:-8080}`, checks every
  request with `oauth2-proxy`, strips any client-supplied `X-Auth-Request-*`
  headers, and forwards only the verified `X-Auth-Request-Email`,
  `X-Auth-Request-Preferred-Username` and `X-Auth-Request-Picture` headers
  to `web`.
- **`oauth2-proxy`**: handles the OIDC login flow and session cookies, by
  the chart's alpha config (`deploy/helm/palantarr/files/oauth2-proxy.yaml`),
  its provider from `PALANTARR_OIDC_*`. It takes `X-Forwarded-*` only from
  the login's own network (`login`: `auth-proxy`, `oauth2-proxy`, `dex`).
- **`dex`**: a bundled local OIDC provider with two in-memory test accounts so
  you can try multi-user mode immediately on `http://localhost:8080`:
  - `admin@example.com` / `password`
  - `user@example.com` / `password`

`compose.auth.yaml` also sets `PALANTARR_REQUIRE_AUTH=true` on `server` and
removes `web`'s published host port (`ports: !reset []`) so browsers can only
reach palantarr through `auth-proxy`. `web` sends `PALANTARR_LOGIN_SECRET`
beside the user's headers, and `server` takes them only with it.

Plugin containers are on their own network (`plugins`), apart from `web`
and the login (`ui`, and `login` behind `auth-proxy`): they reach the server's plugin port and nothing else of
palantarr's. A service you add that talks to plugins goes on `plugins`; one
in front of `web`, on `ui`.

> **Security:** Never expose `server` (ports `8080` / `8081`) or `web` (port
> `8080`) directly on the host or LAN when auth is enabled. `server` trusts
> `X-Auth-Request-Email` as forwarded by `web`; anything that reaches `web`
> past `auth-proxy` can impersonate any user. See [Security model](security.md) and
> [Users and login](users-and-login.md).

### Switching to an external OIDC provider

Do not use the bundled Dex test accounts on a shared or internet-facing
instance. To connect **Authentik**, **Authelia**, **Keycloak**, **Pocket ID**,
or any other OIDC provider:

1. Create an OIDC client in your provider with redirect URI:
   `https://<your-palantarr-host>/oauth2/callback`
2. Set these in `.env`, the two secrets generated as above:
   ```dotenv
   PALANTARR_PUBLIC_URL=https://palantarr.example.com
   PALANTARR_AUTH_COOKIE_SECURE=true
   PALANTARR_AUTH_COOKIE_SECRET=<generated-cookie-secret>
   PALANTARR_LOGIN_SECRET=<generated-login-secret>
   PALANTARR_ADMINS=you@example.com

   PALANTARR_OIDC_ISSUER_URL=https://auth.example.com/application/o/palantarr/
   PALANTARR_OIDC_CLIENT_ID=<client-id>
   PALANTARR_OIDC_CLIENT_SECRET=<client-secret>
   PALANTARR_OIDC_EMAIL_DOMAINS=*
   PALANTARR_OIDC_SKIP_DISCOVERY=false
   PALANTARR_OIDC_LOGIN_URL=
   PALANTARR_OIDC_REDEEM_URL=
   PALANTARR_OIDC_JWKS_URL=
   ```

   Only verified emails are accepted. A provider that doesn't verify them
   needs `PALANTARR_OIDC_ALLOW_UNVERIFIED_EMAIL=true`, and then anyone can
   claim any email there.
3. Start the stack without the bundled Dex container:
   ```sh
   docker compose -f compose.yaml -f compose.auth.yaml up -d --scale dex=0
   ```

Terminate TLS in front of `auth-proxy` (for example with Caddy, Traefik, nginx,
or Cloudflare Tunnel) when `PALANTARR_AUTH_COOKIE_SECURE=true`.

| Variable | Default (local Dex) | Purpose |
|---|---|---|
| `PALANTARR_ADMINS` | *(required)* | Comma-separated emails that always have the `admin` role. |
| `PALANTARR_PUBLIC_URL` | `http://localhost:8080` | Public base URL (no trailing slash) used to build the `/oauth2/callback` redirect URI. |
| `PALANTARR_AUTH_COOKIE_SECRET` | *(required)* | 32-byte secret signing `oauth2-proxy` session cookies. |
| `PALANTARR_LOGIN_SECRET` | *(required)* | 32 characters at least: `web` sends it beside the user's headers, and `server` takes them only with it. Generate it as the cookie secret. |
| `PALANTARR_AUTH_COOKIE_SECURE` | `false` | Require HTTPS for session cookies. Set `true` behind TLS. |
| `PALANTARR_OIDC_ISSUER_URL` | `http://localhost:8080/dex` | OIDC issuer URL of your identity provider. |
| `PALANTARR_OIDC_CLIENT_ID` | `palantarr` | OIDC client ID. |
| `PALANTARR_OIDC_CLIENT_SECRET` | *(required)* | OIDC client secret; for the bundled Dex, any value. |
| `PALANTARR_OIDC_EMAIL_DOMAINS` | `*` | Allowed email domains (`*` allows anyone accepted by the provider). |
| `PALANTARR_OIDC_SKIP_DISCOVERY` | `true` | Set `false` for external OIDC providers so `oauth2-proxy` uses `.well-known/openid-configuration`. |
| `PALANTARR_OIDC_PROVIDER` | `oidc` | `oauth2-proxy`'s provider type, for a provider it has its own for. |
| `PALANTARR_OIDC_LOGIN_URL` | `http://localhost:8080/dex/auth` | Where the browser signs in, without discovery. Set empty, none. |
| `PALANTARR_OIDC_REDEEM_URL` | `http://dex:5556/dex/token` | Where `oauth2-proxy` redeems the code, without discovery. Set empty, none. |
| `PALANTARR_OIDC_JWKS_URL` | `http://dex:5556/dex/keys` | The provider's signing keys, without discovery. Set empty, none. |
| `PALANTARR_OIDC_ALLOW_UNVERIFIED_EMAIL` | `false` | Accept emails the provider hasn't verified: then anyone can claim any email there. |
| `PALANTARR_AUTH_BEARER_TOKENS` | `false` | `true`: take OIDC ID tokens as bearers: [the command line's own login](../operating/cli.md#behind-a-login), [the app's](users-and-login.md#the-apps-sign-in) and scripts on the [media API](../developing/palantarr/media-api.md). |
| `PALANTARR_OIDC_EXTRA_AUDIENCES` | `palantarr-cli,palantarr-app` | Client IDs, comma-separated, whose tokens are taken beside the login's own: public, allowed the device grant. The bundled Dex has these two. |
| `PALANTARR_APP_LOGIN_CLIENT_ID` | `palantarr-app` | The app's client, one of `PALANTARR_OIDC_EXTRA_AUDIENCES`: told to the app, with the issuer, at `/app-login` ([The app's sign-in](users-and-login.md#the-apps-sign-in)). |
| `PALANTARR_LOGIN_SUBNET` | `172.31.255.0/28` | The `login` network's range, the only one `oauth2-proxy` takes `X-Forwarded-*` from. Another if Docker has this one in use. |
| `PALANTARR_BASIC_AUTH_PATHS` | *(none)* | Paths for apps that sign in with a password, as prefixes (regular expressions) with `\|` between them. |
| `PALANTARR_BASIC_AUTH_USERS` | *(none)* | The htpasswd file listing their accounts, each name a user's email and each password bcrypt (`htpasswd -B`). |

### Apps that sign in with a password

On `PALANTARR_BASIC_AUTH_PATHS`, `auth-proxy` lets in a browser signed in as
usual, or a username and password from `PALANTARR_BASIC_AUTH_USERS`, as
that user ([Users and login](users-and-login.md#apps-that-sign-in-with-a-password)),
slowing a client past a burst of tries. Each plugin's guide names its paths:

```dotenv
PALANTARR_BASIC_AUTH_PATHS=/api/v1/plugins/palantarr-opds/app|/api/v1/downloads|/api/v1/plugins/[^/]+/images
PALANTARR_BASIC_AUTH_USERS=./htpasswd
```

## Storage and upgrades

Data (user settings, plugin settings, requests and plugin storage) lives in the
`server-data` Docker volume mounted at `/data`.

- **Upgrade**: back up (below), run **Check the data** with the new
  release's images, then unpack the new release's `palantarr-compose.tar.gz`
  over the old (your `.env` stays; compare it with the new `.env.example`)
  and `docker compose up -d --remove-orphans`. A release names its images by
  digest, so `pull` alone changes nothing. From Git: `git pull`, then
  `docker compose pull && docker compose up -d --remove-orphans`.
  (`--remove-orphans` stops a service the new files no longer have.)
- **Roll back**: the previous release's files, and the backup taken before
  the upgrade restored (below). The old images on the upgraded data aren't
  a rollback: at best they refuse to start.
- **Reset all data**: `docker compose down -v`
- **Back up**: `docker compose exec -T server palantarr-server backup - > palantarr.db`
  (a consistent copy while it runs). The sealing key is apart, in the
  `secret-key` volume (or `PALANTARR_SECRET_KEY`): keep it too, separately,
  with `docker compose cp server:/run/palantarr-key/secret-key ./secret-key`.
  Plugins installed in-process are in it by their source and hash: restored,
  each module the volume doesn't hold (missing, or another release's) is
  fetched again from its source and checked.
- **Restore**: `docker compose exec -T server palantarr-server restore - < palantarr.db`,
  then `docker compose restart server`. On fresh volumes the server makes a
  new sealing key, which opens none of the stored secrets: first put the
  saved one in `.env` (`PALANTARR_SECRET_KEY=` its value, which wins over
  the volume's), then start it and restore.
- **Check the data**: `docker compose run --rm server check` opens a copy
  of the data with the image, and tries the stored secrets with the key the
  server uses (`PALANTARR_SECRET_KEY`, else its key file): it exits 0 if it
  opens both. Before an upgrade,
  run it with the new release's images (unpacked apart, with your `.env`).
- **Space**: `backup -` and `check` copy the database inside `server-data`
  first, and a staged restore waits there until the restart: each needs the
  database's size free on that volume, and for a backup or a restore the
  size of the users' own files too (`files` there), which are in it.
- **Health**: the server's and plugins' images carry a healthcheck (the
  binary run with `--healthcheck` asks its own `/healthz`; the server's checks
  its database), and plugins and the web app start once the server is healthy.
  `docker compose ps` shows it.
