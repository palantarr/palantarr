#!/usr/bin/env bash
# The plugin listings' pictures no scenario or the demo has: a stack of its
# own (compose.yaml) running the plugins whose upstream isn't there. Those
# with something to show are taken by their own capture
# (plugins/<folder>/e2e/listing.capture.mjs), each on its own, over the
# answers it gives them (@palantarr/e2e/listing); the few that need no upstream by
# pictures.spec.mjs, and the rest there by their settings.
#
#   run.sh                      takes them, into registry/screenshots
#   run.sh <folder>...          those plugins' captures alone
#   run.sh --keep [<folder>...] and leaves the stack up at the end, to look at
#   PALANTARR_TAG       the images (main): `./palantarr.sh build`'s, or pulled
#
# A project, network and volumes of its own, no port of this machine's, all
# removed at the end.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tests/e2e/scenario.sh
. "$HERE/../scenario.sh"
flags=() only=()
for arg in "$@"; do case "$arg" in -*) flags+=("$arg") ;; *) only+=("$arg") ;; esac; done
scenario "$HERE" ${flags[@]+"${flags[@]}"}

# The plugins run: `images` names them all.
read -ra targets <"$HERE/images"
if [ ${#only[@]} = 0 ]; then
  for target in "${targets[@]}"; do case "$target" in plugin-*) only+=("${target#plugin-}") ;; esac; done
  all=1
fi
# The plugins one is shown beside: those its capture's first lines name, and
# who provides what it `needs` (providers.mjs).
beside() {
  local capture="$REPO/plugins/$1/e2e/listing.capture.mjs" capability provider
  sed -n 's|^// Beside: ||p' "$capture"
  for capability in $(sed -n "s/^  needs: \[\(.*\)\],$/\1/p" "$capture" | tr -d "',"); do
    provider="$(sed -n "s/^  '$capability': { plugin: '\([^']*\)'.*/\1/p" "$HERE/providers.mjs")"
    [ -n "$provider" ] || { echo "providers.mjs: nobody for $capability" >&2; return 1; }
    echo "$provider"
  done
}
# Those with a capture of their own, and the rest, but those only ever beside
# another: the demo's, and providers.
captured=() others=()
for of in "${only[@]}"; do
  if [ -f "$REPO/plugins/$of/e2e/listing.capture.mjs" ]; then captured+=("$of")
  elif [[ "$of" != demo-* ]] && ! grep -q "{ plugin: '$of'" "$HERE/providers.mjs"; then others+=("$of"); fi
done

# The store lists this checkout's index, from the stack's own web app.
export PALANTARR_PLUGIN_INDEXES=http://web:8080/registry/index.yaml

# The stack of the plugins in the folders named, beside the store's.
profiles() {
  local of
  COMPOSE_PROFILES=""
  for of in "$@"; do [ "$of" = registry ] || COMPOSE_PROFILES+="${COMPOSE_PROFILES:+,}${of%-integration}"; done
  export COMPOSE_PROFILES
}

stack() { PALANTARR_MEDIA_DIR=media compose -p "$E2E_HOME" -f compose.yaml -f compose.media.yaml -f tests/e2e/second-device/server.yaml -f tests/e2e/listings/stack.yaml "$@"; }
down() { stack down -v --remove-orphans >/dev/null 2>&1 || true; }
logs() { stack logs --no-color --timestamps >"$RESULTS/stack.log" 2>&1; }

up() {
  profiles "$@"
  echo "== a new stack ($PALANTARR_TAG)"
  quietly stack up -d --wait --wait-timeout 300
  browser="$(stack ps -q browser)"
  quietly in_browser sh -c 'cd /server/media && mkdir -p downloads library/comics library/videos && chown -R 65532:65532 .'
  quietly in_browser sh /w/tests/e2e/playwright-ready.sh
}

profiles "${only[@]}"
begin
if [ -n "${all:-}" ]; then
  up "${others[@]}"
  play pictures
fi
# Each on a stack of its own, so nothing on it is another's. The last is
# the one --keep leaves.
for of in ${captured[@]+"${captured[@]}"}; do
  [ -z "${browser:-}" ] || down
  with="$(beside "$of")"
  # shellcheck disable=SC2086 # each a plugin
  up library search dashboard activity "$of" $with
  echo "== $of's own capture"
  step="$of" in_browser sh -c 'cd /w/tests/e2e/listings && exec npx playwright test -c captures.config.mjs "$1"' run "/plugins/$of/e2e/listing.capture.mjs"
done
passed
exit
}
