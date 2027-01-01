#!/usr/bin/env bash
# A family's books and comics read on a phone, from nothing, on the images
# that ship: a Compose stack behind its login (compose.yaml,
# compose.media.yaml, compose.auth.yaml), beside a real book server, a web
# server of comics as the download source, and a stand-in for the comics'
# catalogue. An admin sets it up in its pages, an age limit too; someone who
# isn't one reads on a phone, asks for a comic, and keeps two titles on a
# device of theirs (a second stack, the server binary following the first).
# Then the server goes out of the device's reach, restarts with a download
# under way, the source goes, the book server goes, and every container is
# made again over the same data. Every file is held to its SHA-256, and each
# person's place to where they left it.
#
#   run.sh [--keep]     --keep leaves both stacks up at the end, to look at
#   run.sh --pictures   takes the plugin listings' pictures once set up, and stops
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#
# Projects, networks and volumes of its own, no port of this machine's, all
# removed at the end. Results (a report and trace each step, and on a
# failure both stacks' logs): tests/e2e/results/family-reading/.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tests/e2e/scenario.sh
. "$HERE/../scenario.sh"
scenario "$HERE" "$@"

# watching.yaml names the media server it has, which stack.yaml drops.
E2E_KOMGA="$(pinned KOMGA)" E2E_NGINX="$(pinned NGINX)" E2E_JELLYFIN="$(pinned JELLYFIN)"
export E2E_KOMGA E2E_NGINX E2E_JELLYFIN
login 172.31.252.0/28
# The device's: said once whoever's it is has signed in on it.
export E2E_TOKEN=none

stack() {
  COMPOSE_PROFILES=library,activity,age-restriction,palantarr-comics,palantarr-reader,palantarr-requests,palantarr-quality,palantarr-http-directory,palantarr-http-download,mangadex,komga \
    PALANTARR_MEDIA_DIR=media PALANTARR_AUTH_BEARER_TOKENS=true \
    compose -p "$E2E_HOME" -f compose.yaml -f compose.media.yaml -f compose.auth.yaml -f tests/e2e/scenario/watching.yaml -f tests/e2e/family-reading/stack.yaml "$@"
}
device() { compose -p "$E2E_HOME-here" -f compose.yaml -f tests/e2e/family-reading/device.yaml "$@"; }
# Whoever's the device is signs in on it: over what it keeps, another time.
signed_in() {
  E2E_TOKEN="$(in_browser node /w/tests/e2e/family-reading/token.mjs)"
  quietly device up -d --wait --wait-timeout 180 server web
}
up() { quietly stack up -d --wait --wait-timeout 240 "$@"; }
# The device's first: the network is the stack's.
down() { device down -v --remove-orphans >/dev/null 2>&1 || true; stack down -v --remove-orphans >/dev/null 2>&1 || true; }
logs() {
  stack logs --no-color --timestamps >"$RESULTS/stack.log" 2>&1
  device logs --no-color --timestamps >"$RESULTS/device.log" 2>&1
}

begin
echo "== a new stack ($PALANTARR_TAG)"
# What's on the shelves and at the source, before anything asks.
up browser
browser="$(stack ps -q browser)"
quietly in_browser sh /w/tests/e2e/playwright-ready.sh
quietly in_browser node /w/tests/e2e/family-reading/stock.mjs
up
play setup
play read
play limited
play request
pictured

echo "== their device"
signed_in
play kept

# The device's own server alone leaves the network: both pages stay open to
# the browser.
here="$(device ps -q server)"
quietly docker network disconnect "$E2E_HOME" "$here"
play away
quietly docker network connect "$E2E_HOME" "$here"
play back

play underway
since="$(now)"
quietly stack restart server
play settled "the server restarted with a download under way"

play dropped
since="$(now)"
# As one that fails goes: nothing it was giving is finished.
quietly stack kill source
play sourceless
quietly stack start source
play settled "the source was gone with a download under way"

quietly stack stop komga
play unshelved
quietly stack start komga
play settled "the book server was gone for a while"

# As an update does: every container made again, over the data it left. The
# browser's stays.
mapfile -t services < <(stack config --services | grep -vx browser)
up --force-recreate "${services[@]}"
play settled "every container was made again"
# The login's too, which signed the device out.
play signedout
signed_in
play reopened
passed
exit
}
