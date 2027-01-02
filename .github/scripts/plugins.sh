#!/usr/bin/env bash
# Which plugins CI builds, read from the tree rather than kept in a list:
#   wasm      the plugins that compile to a WebAssembly component (a cdylib crate)
#   images    the plugins that ship an image (a Dockerfile in their folder)
#   processes the plugins whose code runs a process (`process::Command`):
#             they can't run hosted, so they mustn't be a cdylib. A file
#             that says it's native only (`#![cfg(not(target_arch =
#             "wasm32"))]`, on a line of its own) isn't counted
#   matrix    the image components as JSON, for a job matrix
#   matrix-stamped, matrix-rest
#             of those, the ones whose image is a release's own (it says its
#             version, or carries registry/), and the rest, which a release
#             publishes as main built them: its index is pinned to their
#             digests, so the stamped are built last
#   published every package's name: each image's, each Wasm component's
#   released  the plugins palantarr.sh's dev stack installs with releases of
#             their own: their values.yaml's `# devStack: released`
#   demos     the demo plugins verify asserts the stack through (released
#             too): `# devStack: demo`
#   check     docker-bake.hcl's PLUGINS is the images list, and palantarr.sh
#             lists no plugin by its id (it reads them from here)
#   base      what every deployment runs: registry/index.yaml's `always: true`
#             and `default: true`, in its order
{
set -u
cd "${PALANTARR_ROOT:-$(dirname "$0")/../..}"
# The plugins whose file `$1` has a line matching `$2`: one grep of them all,
# as a process each takes seconds on Windows.
having() { grep -lsE "$2" plugins/*/"$1" | cut -d/ -f2; }
wasm() { having Cargo.toml '^crate-type *=.*"cdylib"'; }
images() { for d in plugins/*/Dockerfile; do if [ -f "$d" ]; then d="${d%/*}"; echo "${d##*/}"; fi; done; }
NATIVE_ONLY='#![cfg(not(target_arch = "wasm32"))]'
processes() {
  for d in plugins/*/; do
    while IFS= read -r f; do
      if ! grep -qsxF "$NATIVE_ONLY" "$f"; then basename "$d"; break; fi
    done < <(grep -rls 'process::Command' "$d/src")
  done
}
marked() { having values.yaml "^# devStack: $1([[:space:]]|$)"; }
# Each plugin id a list in palantarr.sh (`NAME=(...)`, `NAME+=(...)`) names.
listed() {
  [ -f palantarr.sh ] || return 0
  local ids
  ids=" $(for d in plugins/*/; do basename "$d"; done | paste -sd' ' -) "
  awk -v ids="$ids" '/^[[:space:]]*(local[[:space:]]+)?[A-Za-z_][A-Za-z0-9_]*\+?=\(/ {
      rest = substr($0, index($0, "=(") + 2); gsub(/[()"\047]/, " ", rest)
      n = split(rest, w, /[[:space:]]+/)
      for (i = 1; i <= n; i++) if (w[i] != "" && index(ids, " " w[i] " ")) print "palantarr.sh:" NR ": " w[i]
    }' palantarr.sh
}
base() { awk '/^  - id: /{id=$3} /^    (always|default): true$/{print id}' registry/index.yaml; }
# A plugin repository has plugins alone.
components() {
  [ ! -f crates/server/Dockerfile ] || printf '%s\n' server server-wasm web
  images | sed 's/^/plugin-/'
}
dockerfile() {
  case "$1" in
    server | server-wasm) echo crates/server/Dockerfile ;;
    web) echo web/Dockerfile ;;
    *) echo "plugins/${1#plugin-}/Dockerfile" ;;
  esac
}
stamped() { grep -qsE '^(COPY registry/|ARG PALANTARR_VERSION)' "$(dockerfile "$1")"; }
json() { sed 's/.*/"&"/' | paste -sd, - | sed 's/.*/[&]/'; }
case "${1:-}" in
  wasm) wasm ;;
  images) images ;;
  processes) processes ;;
  base) base ;;
  released) marked released ;;
  demos) marked demo ;;
  matrix) components | json ;;
  published) components | sed 's/^/palantarr-/'; wasm | sed 's/.*/palantarr-plugin-&-wasm/' ;;
  matrix-stamped) components | while read -r c; do if stamped "$c"; then echo "$c"; fi; done | json ;;
  matrix-rest) components | while read -r c; do if ! stamped "$c"; then echo "$c"; fi; done | json ;;
  check)
    bake="$(sed -n '/variable "PLUGINS"/,/^}/p' docker-bake.hcl | grep -oE '"[a-z0-9-]+"' | tr -d '"' | sort)"
    if [ "$bake" = "$(images | sort)" ]; then
      echo "ok   docker-bake.hcl's PLUGINS is every plugin with a Dockerfile"
    else
      echo "FAIL docker-bake.hcl's PLUGINS differs from the plugins with a Dockerfile:"
      diff <(echo "$bake") <(images | sort)
      exit 1
    fi
    named="$(listed)"
    if [ -z "$named" ]; then
      echo "ok   palantarr.sh lists no plugin by its id"
    else
      echo "FAIL palantarr.sh lists plugins by id: mark them in their values.yaml (# devStack: released|demo)"
      echo "$named"
      exit 1
    fi ;;
  *) echo "usage: $0 wasm|images|processes|matrix|matrix-stamped|matrix-rest|published|check|base|released|demos" >&2; exit 2 ;;
esac
exit
}
