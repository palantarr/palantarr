#!/usr/bin/env bash
# Large media by an address of its own, from nothing, on the images that
# ship: the app at one address, its media at another behind TLS with a
# certificate nobody public signed. A browser that doesn't trust it, one that
# does, and a device keeping a copy, whose own server is told which
# certificate to trust; then the media address goes.
#
#   run.sh [--keep]     --keep leaves both stacks up at the end, to look at
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#
# Projects, network and volumes of its own, no port of this machine's, all
# removed at the end. Results (a report and trace each step, and on a
# failure both stacks' logs): tests/e2e/results/media-address/.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tests/e2e/scenario.sh
. "$HERE/../scenario.sh"
scenario "$HERE" "$@"

E2E_NGINX="$(pinned NGINX)"
export E2E_NGINX
# Its certificate, this run's alone, as the guide says to make one
# (docs/administering/kubernetes.md), and what the apps and a browser that
# trusts it are told of it.
CERT="$RESULTS/cert"
mkdir -p "$CERT"
MSYS_NO_PATHCONV=1 quietly openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 \
  -subj "/CN=media.test" -addext "subjectAltName=DNS:media.test" \
  -keyout "$(cygpath -m "$CERT" 2>/dev/null || echo "$CERT")/media.key" -out "$(cygpath -m "$CERT" 2>/dev/null || echo "$CERT")/media.crt"
E2E_FINGERPRINT="$(openssl x509 -in "$CERT/media.crt" -noout -fingerprint -sha256 | cut -d= -f2)"
export E2E_FINGERPRINT
openssl x509 -in "$CERT/media.crt" -noout -pubkey | openssl pkey -pubin -outform der | openssl dgst -sha256 -binary | openssl base64 >"$CERT/spki"

server() {
  COMPOSE_PROFILES=library,palantarr-videos,palantarr-player PALANTARR_MEDIA_DIR=media \
    compose -p "$E2E_HOME-server" -f compose.yaml -f compose.media.yaml -f tests/e2e/media-address/server.yaml "$@"
}
device() { compose -p "$E2E_HOME-here" -f compose.yaml -f tests/e2e/media-address/device.yaml "$@"; }
# The device's first: the network and its folder are the server project's.
down() { device down -v --remove-orphans >/dev/null 2>&1 || true; server down -v --remove-orphans >/dev/null 2>&1 || true; }
logs() {
  server logs --no-color --timestamps >"$RESULTS/server.log" 2>&1
  device logs --no-color --timestamps >"$RESULTS/device.log" 2>&1
}

begin
echo "== a new server ($PALANTARR_TAG)"
quietly server up -d --wait --wait-timeout 180 browser
browser="$(server ps -q browser)"
quietly in_browser sh /w/tests/e2e/playwright-ready.sh
quietly in_browser node /w/tests/e2e/media-address/stock.mjs
quietly server up -d --wait --wait-timeout 180
play untrusted
play trusted

echo "== a device"
quietly device up -d --wait --wait-timeout 180 server web
play device

quietly server stop front
play away "the media address went"
passed
exit
}
