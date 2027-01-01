#!/usr/bin/env bash
# The Linux app's package starts on a machine that isn't the one it was built
# on (starts.Dockerfile), on a screen a Steam Deck's size: setup is drawn, and
# taken as a person takes it to "this device on its own", the app's own server
# answers. `./palantarr.sh linux` runs it, once the package is built:
#   starts.sh <AppImage>
# Leaves what the screen showed beside the package (starts.png).
{
set -euo pipefail

# --- In the container ---

# The window, asked over WebDriver: what `script` returns.
ask() {
  jq -n --arg script "$1" '{script: $script, args: []}' \
    | curl -fsS -m 30 "$DRIVER/session/$session/execute/sync" -d @- | jq -r .value
}

# Waits until `script` returns `wanted`.
until_it_says() {
  local got=""
  for _ in $(seq 40); do
    got="$(ask "$1" || true)"
    [ "$got" = "$2" ] && return
    sleep 0.5
  done
  echo "FAIL the window shows \"$got\", not \"$2\""
  tail -20 app.log
  return 1
}

title='return document.querySelector(".setup h1")?.textContent ?? ""'
# Presses the answer starting with $1.
press() { ask "[...document.querySelectorAll('.setup button')].find((b) => b.textContent.startsWith('$1')).click()" >/dev/null; }

inside() {
  local app="$PWD/Applications/palantarr.AppImage" session said url
  DRIVER=http://127.0.0.1:4444
  install -D -m 755 /tmp/palantarr.AppImage "$app"
  # A container has no FUSE to mount it with: it unpacks itself.
  export APPIMAGE_EXTRACT_AND_RUN=1 TAURI_WEBVIEW_AUTOMATION=true RUST_LOG=info
  "$app" --appimage-extract >/dev/null
  Xvfb "$DISPLAY" -screen 0 1280x800x24 >/dev/null 2>&1 &
  # The driver alone has the package's libraries: in the environment, the
  # app it starts would have them from here and not from its own package.
  dbus-run-session /lib64/ld-linux-x86-64.so.2 --library-path "$PWD/squashfs-root/usr/lib" \
    /usr/local/bin/WebKitWebDriver --port=4444 >app.log 2>&1 &
  curl -fs --retry 20 --retry-delay 1 --retry-connrefused "$DRIVER/status" >/dev/null
  said="$(jq -n --arg app "$app" '{capabilities: {alwaysMatch: {"webkitgtk:browserOptions": {binary: $app, args: []}}}}' \
    | curl -sS -m 90 "$DRIVER/session" -d @-)" || true
  session="$(jq -r '.value.sessionId // empty' <<<"$said")"
  [ -n "$session" ] || { echo "FAIL the app opened no window: $said"; tail -20 app.log; return 1; }

  until_it_says "$title" 'Welcome to palantarr'
  # On the screen too, not only in the page: a blank window is one colour.
  sleep 1
  import -window root starts.png
  [ "$(magick starts.png -crop 1000x400+100+0 -format %k info:)" -gt 50 ] || { echo "FAIL the window is blank (starts.png)"; return 1; }
  echo "ok   the window opens and draws setup"

  press 'Use this device on its own'
  until_it_says "$title" 'Use this device on its own?'
  press 'Yes, use this device'
  for _ in $(seq 60); do
    url="$(grep 'embedded palantarr-server ready' app.log | grep -o 'http://127\.0\.0\.1:[0-9]*' | head -1 || true)"
    [ -n "$url" ] && break
    sleep 0.5
  done
  if [ -z "$url" ] || ! curl -fsS "$url/healthz" >/dev/null; then echo "FAIL its server doesn't answer"; tail -20 app.log; return 1; fi
  echo "ok   its own server answers /healthz"
}

if [ "${1:-}" = --inside ]; then inside; exit; fi

# --- On the host ---

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APPIMAGE="$1"
SHOT="$(dirname "$APPIMAGE")/starts.png"
BUILD_IMAGE=palantarr-linux-build
IMAGE=palantarr-linux-starts
NAME="palantarr-linux-starts-$$"

echo "starting it on another distribution"
docker build -q -f "$HERE/starts.Dockerfile" -t "$IMAGE" --build-arg BUILD_IMAGE="$BUILD_IMAGE" "$HERE" >/dev/null
trap 'docker rm -fv "$NAME" >/dev/null 2>&1' EXIT
MSYS_NO_PATHCONV=1 docker create --init --shm-size=1g --name "$NAME" "$IMAGE" bash /tmp/starts.sh --inside >/dev/null
# Docker on Windows wants Windows' paths of this machine's, and none for the container's.
at() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else printf '%s' "$1"; fi; }
export MSYS_NO_PATHCONV=1
docker cp -q "$(at "$HERE/starts.sh")" "$NAME:/tmp/starts.sh"
docker cp -q "$(at "$APPIMAGE")" "$NAME:/tmp/palantarr.AppImage"
rc=0
docker start -a "$NAME" || rc=$?
docker cp -q "$NAME:/home/deck/starts.png" "$(at "$SHOT")" 2>/dev/null || true
exit "$rc"
}
