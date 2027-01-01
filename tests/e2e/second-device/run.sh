#!/usr/bin/env bash
# Games on a second device, from nothing, on the images that ship: a server
# and a device each a Compose stack (compose.yaml), set up in their pages as
# a person would, then the server restarted, out of the device's reach, and
# updated (its containers made again over the same data). Every file on both
# sides is held to its SHA-256.
#
#   run.sh [--keep]     --keep leaves both stacks up at the end, to look at
#   run.sh --pictures   takes the plugin listings' pictures once set up, and stops
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#
# Projects, network and volumes of its own, no port of this machine's, all
# removed at the end. Results (a report and trace each step, and on a
# failure both stacks' logs): tests/e2e/results/second-device/.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tests/e2e/scenario.sh
. "$HERE/../scenario.sh"
scenario "$HERE" "$@"

server() {
  COMPOSE_PROFILES=library,palantarr-games,device-sync,emulatorjs PALANTARR_MEDIA_DIR=media \
    compose -p "$E2E_HOME-server" -f compose.yaml -f compose.media.yaml -f tests/e2e/second-device/server.yaml "$@"
}
device() { compose -p "$E2E_HOME-here" -f compose.yaml -f tests/e2e/second-device/device.yaml "$@"; }
# The device's first: the network and its folder are the server project's.
down() { device down -v --remove-orphans >/dev/null 2>&1 || true; server down -v --remove-orphans >/dev/null 2>&1 || true; }
logs() {
  server logs --no-color --timestamps >"$RESULTS/server.log" 2>&1
  device logs --no-color --timestamps >"$RESULTS/device.log" 2>&1
}

begin
echo "== a new server ($PALANTARR_TAG)"
quietly server up -d --wait --wait-timeout 180
browser="$(server ps -q browser)"
quietly in_browser sh /w/tests/e2e/playwright-ready.sh
play server

echo "== a new device"
quietly device up -d --wait --wait-timeout 180 server web
play device
pictured

quietly server restart server
play settled "the server restarted"

# The device's own server alone leaves the network: both pages stay open to
# the browser.
here="$(device ps -q server)"
quietly docker network disconnect "$E2E_HOME" "$here"
play away
quietly docker network connect "$E2E_HOME" "$here"
play back

# As an update does: every container of the server's made again, over the
# data it left. The browser's stays.
mapfile -t services < <(server config --services | grep -vx browser)
quietly server up -d --wait --wait-timeout 180 --force-recreate "${services[@]}"
play settled "the server was updated"
passed
exit
}
