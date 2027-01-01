#!/usr/bin/env bash
# The Compose stack as it ships, asserted over HTTP the way `./palantarr.sh
# verify` asserts the chart: the in-process server image, the plugin store,
# and the demo plugins as containers. Uses the images tagged $PALANTARR_TAG
# (CI: the commit's; locally: `./palantarr.sh build`'s `main`), in its own
# project, on its own port, and removes it afterwards. Then the login
# overlay, signed in through its bundled Dex (on port 8080: its issuer's).
# The repository's files, or a release's bundle as it ships ($1, unpacked,
# its images pinned; its first start too: its default plugins installed
# from its pinned index). Builds demo-games' component (cargo, the
# wasm32-wasip2 target) to install in-process.
#   bash .github/scripts/check-compose-stack.sh [dist/palantarr]
{
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# shellcheck source=.github/scripts/lib/doctor.sh
. "$HERE/lib/doctor.sh"
bundle="${1:-}"
cd "${bundle:-$REPO}" || exit 1
export COMPOSE_PROJECT_NAME="palantarr-check"
export PALANTARR_PORT="${PALANTARR_PORT:-18090}"
export PALANTARR_TAG="${PALANTARR_TAG:-main}"
# The demo plugins as containers, but demo-games: it's installed in-process.
export COMPOSE_PROFILES=demo-books,demo-manga-comics
# The repository's files: no store installs, the check mustn't depend on
# what a registry serves today. A release's bundle keeps its own defaults:
# its index pins what they install.
if [ -n "$bundle" ]; then unset PALANTARR_DEFAULT_PLUGINS; else export PALANTARR_DEFAULT_PLUGINS=; fi
# The login overlay's own secrets, made for this run.
PALANTARR_AUTH_COOKIE_SECRET="$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
PALANTARR_LOGIN_SECRET="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
export PALANTARR_AUTH_COOKIE_SECRET PALANTARR_LOGIN_SECRET PALANTARR_OIDC_CLIENT_SECRET=check
# Its admin: the bundled Dex's test account.
export PALANTARR_ADMINS=admin@example.com
# A path as Docker takes it (Git Bash's /c/... as C:/...).
host_path() { cygpath -m "$1" 2>/dev/null || printf '%s' "$1"; }
work="$(mktemp -d)"
# demo-games' component, readable by the server's user at /plugin-src: a
# local source to install from. And the same plugin in another module (a
# custom section more), as another release's would be.
src="$work/src"
mkdir -p "$src"
(cd "$REPO" && rustup target add wasm32-wasip2 >/dev/null 2>&1
  cargo build --locked -q --target wasm32-wasip2 --lib -p palantarr-plugin-demo-games) \
  || { echo "FAIL building demo-games' component"; exit 1; }
cp "${CARGO_TARGET_DIR:-$REPO/target}/wasm32-wasip2/debug/palantarr_plugin_demo_games.wasm" "$src/demo-games.wasm"
{ cat "$src/demo-games.wasm"; printf '\000\007\005checkb'; } >"$src/demo-games-other.wasm"
chmod 755 "$src" && chmod 644 "$src"/*.wasm
printf 'services:\n  server:\n    volumes: [{ type: bind, source: "%s", target: /plugin-src, read_only: true }]\n' \
  "$(host_path "$src")" >"$work/source.yaml"
dc() { docker compose --env-file /dev/null -f compose.yaml -f "$work/source.yaml" "$@"; }
auth() { docker compose --env-file /dev/null -f compose.yaml -f "$work/source.yaml" -f compose.auth.yaml "$@"; }
base="http://127.0.0.1:$PALANTARR_PORT"
fail=0
ok()   { echo "ok   $1"; }
bad()  { echo "FAIL $1"; fail=1; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }
get()  { curl -fsS --max-time 10 "$base$1"; }
# Waits up to $2 seconds for $1 (a command) to succeed.
until_ok() { local i; for ((i = 0; i < $2; i += 2)); do eval "$1" >/dev/null 2>&1 && return 0; sleep 2; done; return 1; }

trap 'auth down -v >/dev/null 2>&1; rm -rf "$work"' EXIT
auth down -v >/dev/null 2>&1
dc up -d --quiet-pull >/dev/null 2>&1 || { dc logs --tail=40; echo "FAIL compose up"; exit 1; }

check "the server is healthy (its image's healthcheck)" \
  'until_ok "[ \"\$(docker inspect -f {{.State.Health.Status}} \$(dc ps -q server))\" = healthy ]" 90'
check "the web app answers, and passes /api through" 'until_ok "get /api/v1/health" 60'
registered() { get /api/v1/plugins | grep -q "\"id\":\"$1\""; }
PLUGINS=(registry demo-books demo-manga-comics)
all_registered() { local p; for p in "${PLUGINS[@]}"; do registered "$p" || return 1; done; }
for p in "${PLUGINS[@]}"; do
  check "plugin $p registered" "until_ok 'registered $p' 90"
done
# A restarted server asks each plugin it knew to register: once it answers,
# every plugin is back within about 10 s, and nothing's missing from the
# calendar.
back_after_restart() {
  check "$1: the server answers again" 'until_ok "get /api/v1/health" 60'
  check "$1: every plugin is back within 10 s" 'until_ok all_registered 10'
  check "$1: the calendar has no failures" '[[ "$(get /api/v1/calendar)" == *"\"failures\":[]"* ]]'
}
check "every container with a healthcheck is healthy" \
  'until_ok "! dc ps --format \"{{.Health}}\" | grep -v \"^\$\" | grep -qvx healthy" 90'

cal="$(get /api/v1/calendar || true)"
count() { printf '%s' "$cal" | grep -o "\"plugin\":\"$1\"" | wc -l | tr -d ' '; }
check "calendar: 3 demo-books entries" '[ "$(count demo-books)" = 3 ]'
check "calendar: 5 demo-manga-comics entries" '[ "$(count demo-manga-comics)" = 5 ]'
check "calendar: no plugin failures" '[[ "$cal" == *"\"failures\":[]"* ]]'
# A plugin container is on the plugins' network: it reaches the server's
# plugin port, and neither the UI's port nor the web app, where a header
# would make it any user.
from_plugins() { docker run --rm --network "${COMPOSE_PROJECT_NAME}_plugins" curlimages/curl:8.11.1@sha256:c1fe1679c34d9784c1b0d1e5f62ac0a79fca01fb6377cdd33e90473c6f9f9a69 -fsS --max-time 5 -o /dev/null "$1" >/dev/null 2>&1; }
check "a plugin reaches the server's plugin port" 'from_plugins http://server:8081/healthz'
# (Only once it reaches the plugin port: a missing network reaches nothing.)
check "a plugin can't reach the server's UI port" 'from_plugins http://server:8081/healthz && ! from_plugins http://server:8080/healthz'
check "a plugin can't reach the web app" 'from_plugins http://server:8081/healthz && ! from_plugins http://web:8080/'
check "the in-process plugin host is on" 'get /api/v1/doctor | grep -q "Enabled (in-process Wasm"'
# A release's first start: each default plugin the server was given
# installed from the bundle's pinned index, its signature verified by a
# trusted signer, and registered; the Doctor's default-plugins check passes.
defaults_installed() {
  get /api/v1/plugins >"$work/plugins.json" && get /api/v1/host >"$work/host.json" \
    && get /api/v1/doctor >"$work/doctor.ndjson" \
    && node "$HERE/default-plugins.mjs" "$defaults" "$work/plugins.json" "$work/host.json" "$work/doctor.ndjson"
}
if [ -n "$bundle" ]; then
  defaults="$(docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$(dc ps -q server)" \
    | sed -n 's/^PALANTARR_DEFAULT_PLUGINS=//p')"
  if until_ok defaults_installed 180; then
    ok "first start: the default plugins ($defaults) installed verified from the pinned index, and registered"
  else
    bad "first start: the default plugins ($defaults) installed verified from the pinned index, and registered:"
    defaults_installed
  fi
fi
check "the Doctor is healthy" 'until_ok "doctor_healthy \"\$(get /api/v1/doctor)\"" 60'

curl -fsS -X PUT -H 'Content-Type: application/json' -d '{"check":"kept"}' "$base/api/v1/settings" >/dev/null || bad "storing a setting"
dc restart server >/dev/null 2>&1
back_after_restart "restarted"
check "settings survive the server restarting" 'until_ok "get /api/v1/settings | grep -q kept" 60'

backup="$(mktemp)"
dc exec -T server palantarr-server backup - >"$backup" 2>/dev/null
check "backup writes a SQLite database" '[ "$(head -c 15 "$backup")" = "SQLite format 3" ]'
curl -fsS -X PUT -H 'Content-Type: application/json' -d '{"check":"changed"}' "$base/api/v1/settings" >/dev/null || bad "changing a setting"
dc exec -T server palantarr-server restore - <"$backup" >/dev/null 2>&1 || bad "restore"
dc restart server >/dev/null 2>&1
back_after_restart "restored"
check "a restore brings the backup back" 'until_ok "get /api/v1/settings | grep -q kept" 60'
rm -f "$backup"

# A restore onto fresh volumes, in docker.md's order: a plugin installed
# in-process from the app and a plugin secret stored, backed up, and the
# sealing key saved; the volumes removed; the key put in the environment
# first, the server started (that plugin installed again from another
# module, as a new release's defaults would be), then the backup restored.
install() {
  curl -fsS -X POST -H 'Content-Type: application/json' \
    -d "{\"id\":\"demo-games\",\"wasm\":\"file:///plugin-src/$1\"}" "$base/api/v1/host/install" >/dev/null
}
check "an in-process plugin installs from the app" 'install demo-games.wasm'
check "the in-process plugin registered" "until_ok 'registered demo-games' 30"
curl -fsS -X PUT -H 'Content-Type: application/json' -d '{"check":"fresh"}' "$base/api/v1/settings" >/dev/null || bad "storing a setting"
curl -fsS -X PUT -H 'Content-Type: application/json' -d '{"values":{"catalogueKey":"check-secret"}}' \
  "$base/api/v1/plugins/demo-books/settings" >/dev/null || bad "storing a plugin secret"
backup="$work/backup"
mkdir -p "$backup"
dc exec -T server palantarr-server backup - >"$backup/palantarr.db" 2>/dev/null || bad "backup"
dc cp server:/run/palantarr-key/secret-key "$backup/secret-key" >/dev/null 2>&1 || bad "saving the sealing key"
# Both of the docs' `check` forms: on the stack's data, and on a backup in
# the current directory.
check "check opens the data and its secrets (docker compose run)" 'dc run --rm server check >/dev/null 2>&1 </dev/null'
server_image="$(docker inspect -f '{{.Config.Image}}' "$(dc ps -q server)")"
check "check opens a backup and its secrets (docker run)" \
  '(cd "$backup" && MSYS_NO_PATHCONV=1 docker run --rm --user "$(id -u)" -v "$(host_path "$PWD"):/data" \
    -e PALANTARR_SECRET_KEY="$(cat secret-key)" "$server_image" check >/dev/null 2>&1)'

dc down -v >/dev/null 2>&1
PALANTARR_SECRET_KEY="$(cat "$backup/secret-key")"
export PALANTARR_SECRET_KEY
dc up -d --quiet-pull >/dev/null 2>&1 || { dc logs --tail=40; echo "FAIL compose up on fresh volumes"; exit 1; }
check "fresh volumes: the server answers" 'until_ok "get /api/v1/health" 90'
check "fresh volumes: another module of the plugin installs" 'until_ok "install demo-games-other.wasm" 30'
dc exec -T server palantarr-server restore - <"$backup/palantarr.db" >/dev/null 2>&1 || bad "fresh volumes: restore"
dc restart server >/dev/null 2>&1
back_after_restart "restored onto fresh volumes"
check "fresh volumes: the backup's setting is back" 'until_ok "get /api/v1/settings | grep -q fresh" 60'
recorded="$(sha256sum "$src/demo-games.wasm" | cut -d' ' -f1)"
check "fresh volumes: the plugin is back, its module the backup's" \
  'until_ok "registered demo-games && get /api/v1/host | grep -q \"sha256:$recorded\"" 30'
check "fresh volumes: check opens the data and its secrets" 'dc run --rm server check >/dev/null 2>&1 </dev/null'

# The login overlay over the same stack: an anonymous request is sent to
# log in, Dex's form takes a test account's password, and the API then
# knows the user.
login="http://localhost:8080"
sent_to_login() { [ "$(curl -s -o /dev/null -w '%{http_code}' "$login/api/v1/me")" = 302 ]; }
signed_in() { curl -s -b "$jar" "$login$1" | grep -q "$2"; }
if PALANTARR_PORT=8080 auth up -d --quiet-pull >/dev/null 2>&1; then
  check "login: anonymous requests are sent to log in" 'until_ok sent_to_login 90'
  jar="$(mktemp)"
  form="$(curl -s -L -c "$jar" -b "$jar" -o /dev/null -w '%{url_effective}' "$login/")"
  curl -s -L -c "$jar" -b "$jar" -o /dev/null \
    --data-urlencode login=admin@example.com --data-urlencode password=password "$form"
  check "login: signed in through Dex, the API knows the user" \
    'signed_in /api/v1/me "\"id\":\"admin@example.com\""'
  check "login: the signed-in calendar carries the demo plugins" \
    'signed_in /api/v1/calendar "\"plugin\":\"demo-books\""'
  rm -f "$jar"
else
  bad "login: the login overlay starts (port 8080, its Dex's issuer, must be free)"
fi

[ "$fail" = 0 ] || auth logs --tail=40
exit "$fail"
}
