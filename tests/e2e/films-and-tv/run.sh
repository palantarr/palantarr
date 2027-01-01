#!/usr/bin/env bash
# Films and TV from request to media server, from nothing, on the images
# that ship: a Compose stack behind its login (compose.yaml,
# compose.media.yaml, compose.auth.yaml), with a real Jellyfin, a web server
# of open films as the download source, and a stand-in for the catalogue
# that wants an account. An admin sets it all up in its pages; someone who
# isn't one asks, and watches. Then the server restarts with a download
# under way, the source goes, the media server goes, and every container is
# made again over the same data. Every file is held to its SHA-256.
#
#   run.sh [--keep]     --keep leaves the stack up at the end, to look at
#   run.sh --pictures   takes the plugin listings' pictures once set up, and stops
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#
# A project, networks and volumes of its own, no port of this machine's, all
# removed at the end. Results (a report and trace each step, and on a
# failure the stack's logs): tests/e2e/results/films-and-tv/.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tests/e2e/scenario.sh
. "$HERE/../scenario.sh"
scenario "$HERE" "$@"

E2E_JELLYFIN="$(pinned JELLYFIN)" E2E_NGINX="$(pinned NGINX)"
export E2E_JELLYFIN E2E_NGINX
login 172.31.254.0/28
export PALANTARR_MEDIA_DIR=media
export COMPOSE_PROFILES=library,activity,palantarr-movies,palantarr-tv,palantarr-requests,palantarr-quality,palantarr-http-directory,palantarr-http-download,palantarr-nfo,palantarr-player,tmdb,jellyfin

stack() {
  compose -p "$E2E_HOME" -f compose.yaml -f compose.media.yaml -f compose.auth.yaml -f tests/e2e/scenario/watching.yaml -f tests/e2e/films-and-tv/stack.yaml "$@"
}
up() { quietly stack up -d --wait --wait-timeout 240 "$@"; }
down() { stack down -v --remove-orphans >/dev/null 2>&1 || true; }
logs() { stack logs --no-color --timestamps >"$RESULTS/stack.log" 2>&1; }

begin
echo "== a new stack ($PALANTARR_TAG)"
# What the source has, before anything asks it.
up browser
browser="$(stack ps -q browser)"
quietly in_browser sh /w/tests/e2e/playwright-ready.sh
quietly in_browser node /w/tests/e2e/films-and-tv/stock.mjs
up
play setup
play request
pictured

play underway
since="$(now)"
quietly stack restart server
play settled "the server restarted with a download under way"

play dropped
since="$(now)"
# As one that fails goes: nothing it was giving is finished.
quietly stack kill source
play sourceless
play away
quietly stack start source
play settled "the source was gone for longer than a download is tried"

quietly stack stop jellyfin
play unwatched
quietly stack start jellyfin
play settled "the media server was gone for a while"

# As an update does: every container made again, over the data it left. The
# browser's stays.
mapfile -t services < <(stack config --services | grep -vx browser)
up --force-recreate "${services[@]}"
play settled "every container was made again"
play watched
passed
exit
}
