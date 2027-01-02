#!/usr/bin/env bash
# The Compose files are closed by default: everything listens on this
# machine only, the login overlay starts only with secrets of your own and
# trusts no unverified email or default admin, and every container is
# locked down (read-only, no capabilities, no privilege gain, a memory limit).
# The repository's, or a release's bundle as it ships ($1, unpacked), whose
# images are all pinned by digest.
#   bash .github/scripts/check-compose.sh [dist/palantarr]
{
set -u
cd "${1:-$(dirname "$0")/../..}"
fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
config() { docker compose --env-file /dev/null "$@" config 2>&1; }
ports() { printf '%s' "$1" | sed -n "/^  $2:/,/^  [a-z]/p" | grep -E 'host_ip|published' | tr -d ' ' | tr '\n' ' '; }

if grep -q 'PALANTARR_TAG:?' compose.yaml; then
  untagged="$(config -f compose.yaml)"
  check "no tag, no images: it says to set one" '[[ "$untagged" == *"set PALANTARR_TAG"* ]]'
else
  check "a release's every image is pinned by digest" \
    '! config -f compose.yaml --profile "*" | grep -E "^ +image:" | grep -Eqv "@sha256:[0-9a-f]{64}$"'
fi
export PALANTARR_TAG=main

plain="$(config -f compose.yaml)"
# Unpacked anywhere (a new release, beside the old, for its `check`), it's
# the same project, with the same volumes.
elsewhere="$(mktemp -d)/palantarr-next"
mkdir -p "$elsewhere" && cp compose.yaml "$elsewhere/"
check "its project is palantarr, wherever it's unpacked"   '[ "$(docker compose --env-file /dev/null -f "$elsewhere/compose.yaml" config --format json | node -pe "JSON.parse(require(\"fs\").readFileSync(0)).name")" = palantarr ]'
rm -rf "$(dirname "$elsewhere")"
check "web listens on 127.0.0.1" '[[ "$(ports "$plain" web)" == *"host_ip:127.0.0.1"* ]]'

# Each missing alone: of several, Compose names any one.
no_cookie_secret="$(PALANTARR_OIDC_CLIENT_SECRET=s PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef \
  PALANTARR_ADMINS=you@example.org config -f compose.yaml -f compose.auth.yaml)"
check "the login overlay refuses to start without its cookie secret" \
  '[[ "$no_cookie_secret" == *PALANTARR_AUTH_COOKIE_SECRET* ]]'
no_admins="$(PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
  PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef config -f compose.yaml -f compose.auth.yaml)"
check "the login overlay refuses to start without its admins" '[[ "$no_admins" == *"set PALANTARR_ADMINS"* ]]'
no_login_secret="$(PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
  PALANTARR_ADMINS=you@example.org config -f compose.yaml -f compose.auth.yaml)"
check "the login overlay refuses to start without its login secret" \
  '[[ "$no_login_secret" == *"set PALANTARR_LOGIN_SECRET"* ]]'

with="$(PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
  PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef PALANTARR_ADMINS=you@example.org \
  config -f compose.yaml -f compose.auth.yaml)"
check "with secrets, the overlay starts" '[[ "$with" == *auth-proxy* ]]'
check "the server and web share the login secret" \
  '[ "$(grep -c "PALANTARR_LOGIN_SECRET: 0123456789abcdef0123456789abcdef" <<<"$with")" = 2 ]'
check "the login proxy listens on 127.0.0.1" '[[ "$(ports "$with" auth-proxy)" == *"host_ip:127.0.0.1"* ]]'
# The proxy listens on 8080 in its container, published on PALANTARR_PORT:
# its own redirects say only the path, or they'd send the browser to 8080.
check "the login proxy's redirects keep the browser's port" \
  'grep -qE "^ *absolute_redirect +off;" deploy/docker/auth/nginx.conf'
check "no known cookie or client secret to fall back on"   '! grep -qE "palantarr-dev-cookie-secret|palantarr-local-dex-secret" compose.auth.yaml'
check "unverified emails are refused" '[[ "$with" == *"PALANTARR_OIDC_ALLOW_UNVERIFIED_EMAIL: \"false\""* ]]'
check "no default admin" '[[ "$with" != *admin@example.com* ]]'
# The app's sign-in: the web app says where, once bearers are taken, and the
# proxy in front asks no login for it; the bundled Dex has its client.
check "the app is told where to sign in only with bearer tokens on" \
  '[[ "$with" == *"PALANTARR_APP_LOGIN: \"false\""* && "$with" == *"PALANTARR_APP_LOGIN_ISSUER: http://localhost:8080/dex"* ]]'
check "the login takes the app's tokens and the CLI's" \
  '[[ "$with" == *"PALANTARR_OIDC_EXTRA_AUDIENCES: palantarr-cli,palantarr-app"* && "$with" == *"PALANTARR_APP_LOGIN_CLIENT_ID: palantarr-app"* ]]'
check "where the app signs in is open, and Dex knows it" \
  'grep -q "location = /app-login {" deploy/docker/auth/nginx.conf && grep -q "file.Read \"/etc/dex/app-clients.tmpl\"" deploy/docker/auth/dex.yaml'
check "each of the app's sign-ins is a client of its own at the bundled Dex, not at another provider" \
  '[[ "$with" == *"PALANTARR_APP_LOGIN_PER_DEVICE: \"true\""* && "$with" == *"PALANTARR_APP_LOGIN_SCOPE: audience:server:client_id:palantarr-app"* && "$with" == *"target: /etc/dex/app-clients.tmpl"* ]] \
    && [[ "$(PALANTARR_OIDC_SKIP_DISCOVERY=false PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
      PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef PALANTARR_ADMINS=you@example.org \
      config -f compose.yaml -f compose.auth.yaml)" == *"PALANTARR_APP_LOGIN_PER_DEVICE: \"false\""* ]]'
check "an invite's page is open" 'grep -q "location /invite {" deploy/docker/auth/nginx.conf'
check "where people get the app is open" 'grep -q "location /get/ {" deploy/docker/auth/nginx.conf'
# The login's own containers (the overlay's, not compose.yaml's) say when
# they're up, and the proxy in front waits for the login behind it.
unwatched="$(PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
  PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef PALANTARR_ADMINS=you@example.org \
  docker compose --env-file /dev/null -f compose.yaml -f compose.auth.yaml config --format json 2>&1 | node -e '
  let json = "";
  process.stdin.on("data", (d) => (json += d)).on("end", () => {
    let services;
    try { services = JSON.parse(json).services; } catch { return console.log("no config: " + json.slice(0, 300)); }
    for (const name of ["auth-proxy", "oauth2-proxy", "dex"]) {
      if (!services[name]?.healthcheck?.test) console.log(name + ": no healthcheck");
    }
    const waits = services["auth-proxy"]?.depends_on?.["oauth2-proxy"]?.condition;
    if (waits !== "service_healthy") console.log("auth-proxy: starts before oauth2-proxy is healthy");
  });')"
check "the login's containers have healthchecks" '[ -z "$unwatched" ] || { echo "$unwatched"; false; }'

# Its oauth2-proxy runs the chart's alpha config, the chart's version, and
# takes X-Forwarded-* only from the login's own network, which only the
# proxy in front (and Dex) share with it.
login="$(PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
  PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef PALANTARR_ADMINS=you@example.org \
  docker compose --env-file /dev/null -f compose.yaml -f compose.auth.yaml config --format json 2>&1 | node -e '
  const fs = require("fs");
  let json = "";
  process.stdin.on("data", (d) => (json += d)).on("end", () => {
    let config;
    try { config = JSON.parse(json); } catch { return console.log("no config: " + json.slice(0, 300)); }
    const o2p = config.services["oauth2-proxy"];
    const alpha = (o2p.volumes || []).find((v) => v.target === "/etc/oauth2-proxy/alpha.yaml");
    if (!alpha || !alpha.source.replace(/\\/g, "/").endsWith("/deploy/helm/palantarr/files/oauth2-proxy.yaml"))
      console.log("oauth2-proxy: not files/oauth2-proxy.yaml, the alpha config the chart runs");
    if (!(o2p.command || []).includes("--alpha-config=/etc/oauth2-proxy/alpha.yaml")) console.log("oauth2-proxy: no --alpha-config");
    const values = "deploy/helm/palantarr/values.yaml";
    if (fs.existsSync(values)) {
      const chart = /oauth2-proxy:(v[^@]+)@/.exec(fs.readFileSync(values, "utf8"))[1];
      const own = /oauth2-proxy:(v[^@]+?)(-alpine)?@/.exec(o2p.image)?.[1];
      if (own !== chart) console.log("oauth2-proxy: " + own + ", the chart runs " + chart);
    }
    const subnet = config.networks?.login?.ipam?.config?.[0]?.subnet;
    if (!subnet) console.log("the login network has no fixed subnet");
    if (o2p.environment?.OAUTH2_PROXY_TRUSTED_PROXY_IPS !== subnet)
      console.log("oauth2-proxy trusts " + o2p.environment?.OAUTH2_PROXY_TRUSTED_PROXY_IPS + ", not the login network (" + subnet + ")");
    if (Object.keys(o2p.networks || {}).join() !== "login") console.log("oauth2-proxy: on " + Object.keys(o2p.networks || {}));
    for (const [name, svc] of Object.entries(config.services))
      if (svc.networks?.login && !["auth-proxy", "oauth2-proxy", "dex"].includes(name)) console.log(name + ": on the login network");
  });')"
check "the login runs the chart's config and version, trusting only its own network" '[ -z "$login" ] || { echo "$login"; false; }'
check "the login network's range is PALANTARR_LOGIN_SUBNET" \
  '[[ "$(PALANTARR_LOGIN_SUBNET=10.99.0.0/28 PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s \
    PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef PALANTARR_ADMINS=you@example.org config -f compose.yaml -f compose.auth.yaml \
    | grep -cE "(- subnet|OAUTH2_PROXY_TRUSTED_PROXY_IPS): 10.99.0.0/28")" = 2 ]]'

# Every service of every profile, and the overlays', locked down.
everything="$(PALANTARR_AUTH_COOKIE_SECRET=0123456789abcdef0123456789abcdef PALANTARR_OIDC_CLIENT_SECRET=s PALANTARR_LOGIN_SECRET=0123456789abcdef0123456789abcdef PALANTARR_ADMINS=you@example.org   docker compose --env-file /dev/null -f compose.yaml -f compose.auth.yaml -f compose.media.yaml --profile '*'   config --format json 2>&1)"
loose="$(printf '%s' "$everything" | node -e '
  let json = "";
  process.stdin.on("data", (d) => (json += d)).on("end", () => {
    let services;
    try { services = JSON.parse(json).services; } catch { return console.log("no config: " + json.slice(0, 300)); }
    for (const [name, s] of Object.entries(services)) {
      const why = [];
      if (s.read_only !== true) why.push("read_only");
      if (!(s.cap_drop || []).includes("ALL")) why.push("cap_drop ALL");
      if (!(s.security_opt || []).includes("no-new-privileges:true")) why.push("no-new-privileges");
      if (!s.deploy?.resources?.limits?.memory) why.push("a memory limit");
      if (why.length) console.log(name + ": " + why.join(", "));
    }
  });')"
check "every container is locked down" '[ -z "$loose" ] || { echo "$loose"; false; }'

# The server and plugins drain requests for 10 s when stopped: Compose's own
# 10 s before it kills them would cut that short.
short="$(docker compose --env-file /dev/null -f compose.yaml --profile '*' config --format json 2>&1 | node -e '
  let json = "";
  process.stdin.on("data", (d) => (json += d)).on("end", () => {
    let services;
    try { services = JSON.parse(json).services; } catch { return console.log("no config: " + json.slice(0, 300)); }
    for (const [name, s] of Object.entries(services)) {
      const m = /^(\d+)s$/.exec(s.stop_grace_period || "");
      if (!m || Number(m[1]) < 15) console.log(name + ": stop_grace_period " + (s.stop_grace_period || "unset"));
    }
  });')"
check "every container is given 15 s to stop" '[ -z "$short" ] || { echo "$short"; false; }'

# Each plugin mounts its own token, which the server writes for every plugin
# service, and only the server holds the key they're derived from.
tokens="$(docker compose --env-file /dev/null -f compose.yaml --profile '*' config --format json 2>&1 | node -e '
  let json = "";
  process.stdin.on("data", (d) => (json += d)).on("end", () => {
    let services;
    try { services = JSON.parse(json).services; } catch { return console.log("no config: " + json.slice(0, 300)); }
    const deployed = (services.server?.environment?.PALANTARR_DEPLOYED_PLUGINS || "").split(",");
    const expected = (services.server?.environment?.PALANTARR_EXPECTED_PLUGINS || "").split(",");
    for (const [name, s] of Object.entries(services)) {
      const mounts = (s.volumes || []).filter((v) => ["plugin-tokens", "secret-key"].includes(v.source));
      if (name === "server") continue;
      if (!s.environment?.PALANTARR_PLUGIN_TOKEN_FILE) {
        if (mounts.length) console.log(name + ": mounts plugin tokens or the key");
        continue;
      }
      const id = name.replace(/^plugin-/, "");
      const own = mounts.length === 1 && mounts[0].source === "plugin-tokens" && mounts[0].volume?.subpath === id && mounts[0].read_only;
      if (!own) console.log(name + ": mounts " + (JSON.stringify(mounts) || "nothing") + ", not its own token alone");
      if (!deployed.includes(id)) console.log(name + ": not in PALANTARR_DEPLOYED_PLUGINS");
      if (expected.includes(id) === !!(s.profiles || []).length) console.log(name + ": PALANTARR_EXPECTED_PLUGINS is not the services with no profile");
    }
  });')"
check "each plugin mounts its own token alone, and the server writes it" '[ -z "$tokens" ] || { echo "$tokens"; false; }'

# Whatever mounts the media volume writes it as the other apps' group.
grouped="$(PALANTARR_MEDIA_GID=1000 docker compose --env-file /dev/null -f compose.yaml -f compose.media.yaml --profile '*' \
  config --format json 2>&1 | node -e '
  let json = "";
  process.stdin.on("data", (d) => (json += d)).on("end", () => {
    let services;
    try { services = JSON.parse(json).services; } catch { return console.log("no config: " + json.slice(0, 300)); }
    for (const [name, s] of Object.entries(services)) {
      if (!(s.volumes || []).some((v) => v.target === "/media")) continue;
      if (s.user !== "65532:1000") console.log(name + ": user " + (s.user || "unset"));
    }
  });')"
check "the media volume is written as PALANTARR_MEDIA_GID" '[ -z "$grouped" ] || { echo "$grouped"; false; }'
exit "$fail"
}
