#!/usr/bin/env bash
# Someone keeps the managers they have and adds palantarr beside them, on
# the images that ship: Radarr, Sonarr, a download client, an indexer's
# stand-in and Jellyfin come first, set up by their own APIs, with films and
# a series on disk. Then a Compose stack behind its login (compose.yaml,
# compose.auth.yaml), which an admin sets up in its pages; someone who isn't
# one watches, and asks. Then the server restarts with a download under way,
# Radarr goes, the media server goes, and every container is made again over
# the same data. Every file is held to its SHA-256, and to not having been
# written again.
#
#   run.sh [--keep]     --keep leaves the stack up at the end, to look at
#   run.sh --pictures   takes the plugin listings' pictures once set up, and stops
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#
# A project, networks and volumes of its own, no port of this machine's, all
# removed at the end. Results (a report and trace each step, and on a
# failure the stack's logs): tests/e2e/results/own-managers/.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tests/e2e/scenario.sh
. "$HERE/../scenario.sh"
scenario "$HERE" "$@"

E2E_JELLYFIN="$(pinned JELLYFIN)" E2E_NGINX="$(pinned NGINX)"
E2E_RADARR="$(pinned RADARR)" E2E_SONARR="$(pinned SONARR)" E2E_QBITTORRENT="$(pinned QBITTORRENT)"
E2E_KEY="$(openssl rand -hex 16)"
export E2E_JELLYFIN E2E_NGINX E2E_RADARR E2E_SONARR E2E_QBITTORRENT E2E_KEY
login 172.31.253.0/28
export COMPOSE_PROFILES=library,activity,palantarr-requests,palantarr-player,radarr,sonarr,qbittorrent,jellyfin

stack() {
  compose -p "$E2E_HOME" -f compose.yaml -f compose.auth.yaml -f tests/e2e/scenario/watching.yaml -f tests/e2e/own-managers/stack.yaml "$@"
}
up() { quietly stack up -d --wait --wait-timeout 240 "$@"; }
down() { stack down -v --remove-orphans >/dev/null 2>&1 || true; }
logs() { stack logs --no-color --timestamps >"$RESULTS/stack.log" 2>&1; }

begin
echo "== the programs already there"
up browser
browser="$(stack ps -q browser)"
quietly in_browser sh /w/tests/e2e/playwright-ready.sh
quietly in_browser node /w/tests/e2e/own-managers/stock.mjs
up source indexer qbittorrent radarr sonarr jellyfin
play before

echo "== a new stack beside them ($PALANTARR_TAG)"
up
play setup
play request

play underway
pictured
quietly stack restart server
play settled "the server restarted with a download under way"

play asked
quietly stack stop radarr
play unmanaged
quietly stack start radarr
play managed
play settled "Radarr was gone while a film was asked for"

quietly stack stop jellyfin
play unwatched
quietly stack start jellyfin
play rewatched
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
