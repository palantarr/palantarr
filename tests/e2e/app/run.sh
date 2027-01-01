#!/usr/bin/env bash
# Drives the installed app: on the emulator adb has (`./palantarr.sh
# android-e2e` builds, boots and installs), or in its window on this Windows
# machine (`windows-e2e` builds it), from the Playwright image the
# browser specs use, with a throwaway server and the demo plugins beside it:
# the shipped Compose stack, first with no login, then with its login
# overlay. Any arguments go to `playwright test` (--grep, ...).
#   --guide             the guides' phone pictures instead, into
#                       docs/assets/screenshots (or E2E_GUIDE_DIR, a folder in
#                       the checkout)
#   E2E_DEVICE          android (the default) or windows
#   ADB                 adb, if it isn't on the PATH
#   E2E_APP             the Windows app's executable
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#   E2E_OPEN_SERVER, E2E_LOGIN_SERVER
#                       `host:port` of a server already up, on this machine,
#                       instead (its shelf included): only those given are run
# Results (each start's trace, the screen, the device's log):
# tests/e2e/results/<device>/.
# The server is localhost:8080 to the device and to the login's Dex, and port
# 8080 must be free here too:
#   E2E_PORT            another port here instead (not on Linux, where the
#                       tests' container shares this machine's ports, nor for
#                       the Windows app, which is on this machine)
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
STACK_PORT="${PALANTARR_PORT:-18091}"
# way.mjs has it too.
SERVER_PORT=8080
HERE_PORT="${E2E_PORT:-$SERVER_PORT}"
DEVICE="${E2E_DEVICE:-android}"
CONFIG=playwright.config.mjs
SERVERS=(open login)
if [ "${1:-}" = --guide ]; then shift; CONFIG=guide.config.mjs; SERVERS=(open); fi

# shellcheck source=tests/e2e/playwright.sh
. "$HERE/../playwright.sh"
IMAGE="$(playwright_image)"

# This machine from the container, where adb's server and the stack listen
# on loopback: the same network on Linux, Docker Desktop's name for it
# elsewhere, the way to the server published from the container.
if [ "$(uname -s)" = Linux ]; then
  [ "$HERE_PORT" = "$SERVER_PORT" ] || { echo "E2E_PORT: on Linux it's $SERVER_PORT, which must be free" >&2; exit 1; }
  MACHINE=127.0.0.1 LISTEN=127.0.0.1 NETWORK=(--network host)
else
  MACHINE=host.docker.internal LISTEN=0.0.0.0 NETWORK=(-p "127.0.0.1:$HERE_PORT:$SERVER_PORT")
fi

# Compose's own project, volumes and port; removed at the end.
export PALANTARR_PORT="$STACK_PORT" PALANTARR_TAG="${PALANTARR_TAG:-main}"
export COMPOSE_PROFILES=demo-books,library,palantarr-reader,palantarr-player,palantarr-http-directory PALANTARR_DEFAULT_PLUGINS=
export E2E_IMAGE="$IMAGE"
export PALANTARR_HTTP_DIRECTORY_SOURCES='[{"name":"Shelf","url":"http://shelf:8080/","media_type":"book"},{"name":"Sounds","url":"http://shelf:8080/sounds/","media_type":"music"},{"name":"Films","url":"http://shelf:8080/films/","media_type":"movie"}]'
# The login overlay's secrets, made for this run, and the bundled Dex's admin.
hex() { od -An -N"$1" -tx1 /dev/urandom | tr -d ' \n'; }
PALANTARR_AUTH_COOKIE_SECRET="$(hex 16)" PALANTARR_LOGIN_SECRET="$(hex 32)" PALANTARR_OIDC_CLIENT_SECRET="$(hex 16)"
export PALANTARR_AUTH_COOKIE_SECRET PALANTARR_LOGIN_SECRET PALANTARR_OIDC_CLIENT_SECRET
export PALANTARR_ADMINS=admin@example.com PALANTARR_AUTH_BEARER_TOKENS=true
# (Git Bash has to hand Compose /dev/null as Windows' own.)
compose() { (unset MSYS_NO_PATHCONV; cd "$REPO" && docker compose --env-file /dev/null -p palantarr-app-e2e -f compose.yaml -f tests/e2e/app/compose.yaml "$@"); }
STARTED=""
down() { [ -z "$STARTED" ] || compose -f compose.auth.yaml down -v >/dev/null 2>&1 || true; }
DEVICE_ENV=(-e E2E_DEVICE="$DEVICE")
case "$DEVICE" in
  android)
    # The device's own localhost:8080 is this machine's port while this runs
    # (`-e`: the emulator, never a phone).
    adb() { command "${ADB:-adb}" -e "$@"; }
    SOCKET="tcp:$SERVER_PORT"
    adb reverse "$SOCKET" "tcp:$HERE_PORT" >/dev/null
    let_go() { adb reverse --remove "$SOCKET" >/dev/null 2>&1 || true; }
    DEVICE_ENV+=(-e E2E_ADB="$MACHINE:5037") ;;
  windows)
    [ "$HERE_PORT" = "$SERVER_PORT" ] || { echo "E2E_PORT: for the Windows app it's $SERVER_PORT, which must be free" >&2; exit 1; }
    [ -f "${E2E_APP:-}" ] || { echo "E2E_APP: the Windows app's executable" >&2; exit 1; }
    # What starts and closes it here, until this ends.
    E2E_WINDOWS_TOKEN="$(hex 32)"
    export E2E_WINDOWS_TOKEN
    coproc HOST { exec node "$HERE/windows-host.mjs" "$E2E_APP"; }
    # Bash forgets these once it has ended.
    host_pid="$HOST_PID" host_in="${HOST[1]}"
    let_go() { exec {host_in}>&-; wait "$host_pid" 2>/dev/null || true; }
    read -r -t 20 host_port <&"${HOST[0]}" || { echo "windows-host.mjs didn't start" >&2; exit 1; }
    DEVICE_ENV+=(-e E2E_WINDOWS_HOST="$MACHINE:$host_port" -e E2E_WINDOWS_TOKEN) ;;
  *) echo "E2E_DEVICE: android or windows, not $DEVICE" >&2; exit 1 ;;
esac
trap 'down; let_go' EXIT

# The stack with or without its login, from nothing, its plugins there.
up() {
  local files=() said
  [ "$1" = open ] || files=(-f compose.auth.yaml)
  STARTED=1
  down
  said="$(compose ${files[@]+"${files[@]}"} up -d --wait --wait-timeout 180 2>&1)" && return
  printf '%s\n' "$said" | tail -20 >&2
  compose ${files[@]+"${files[@]}"} logs --tail=20 >&2 || true
  echo "the $1 stack didn't start" >&2
  return 1
}

# Git Bash would rewrite the container's paths as Windows ones.
export MSYS_NO_PATHCONV=1
playwright() {
  local server="$1" upstream="$2"; shift 2
  docker run --rm --ipc=host "${NETWORK[@]}" \
    -v "$REPO:/w" -v palantarr-e2e-npm:/root/.npm \
    "${DEVICE_ENV[@]}" -e E2E_UPSTREAM="$MACHINE:${upstream##*:}" -e E2E_LISTEN="$LISTEN" \
    -e E2E_REPORT="$server" -e E2E_GUIDE_DIR \
    "$IMAGE" sh -c 'sh /w/tests/e2e/playwright-ready.sh && cd /w/tests/e2e/app && exec npx playwright test "$@"' run --config "$CONFIG" --project="$server" --pass-with-no-tests "$@"
}

rc=0
for server in "${SERVERS[@]}"; do
  given="E2E_${server^^}_SERVER"
  if [ -n "${!given:-}" ]; then
    playwright "$server" "${!given}" "$@" || rc=1
  elif [ -z "${E2E_OPEN_SERVER:-}${E2E_LOGIN_SERVER:-}" ]; then
    echo "a server with ${server/open/no login}"
    if up "$server"; then playwright "$server" "$STACK_PORT" "$@" || rc=1; else rc=1; fi
  fi
done
exit "$rc"
}
