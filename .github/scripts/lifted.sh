#!/usr/bin/env bash
# The checks of a repository lifted out of this one (tools/lift-plugin.mjs),
# run from its root by its check.sh with this repository fetched beside them
# (.palantarr): this repository's own scripts, on its plugins.
#
#   lifted.sh rust          lints, tests, components, its registry index and guides, the contract
#   lifted.sh conformance   the contract alone, by this checkout's checker
#   lifted.sh web           its screens' syntax, its docs' links, its scripts' tests
#   lifted.sh specs [args]  its browser specs, against E2E_BASE_URL; with none, that they load
#   lifted.sh images [target..]   its images (every plugin's), built, not pushed
#   lifted.sh supply-chain  licences, advisories, sources
#   lifted.sh local <dir>   builds with the crates in <dir>, uncommitted
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PALANTARR="$(cd "$HERE/../.." && pwd)"
export PALANTARR_ROOT="$PWD"
BUILT="${CARGO_TARGET_DIR:-$PWD/target}"
# palantarr's own tools, built from its checkout with its own lock file.
export PALANTARR_CONFORMANCE="$BUILT/palantarr/debug/palantarr-conformance"

# shellcheck source=.github/scripts/lib/step.sh
. "$HERE/lib/step.sh"

palantarr_tools() {
  step cargo build --locked --manifest-path "$PALANTARR/Cargo.toml" --target-dir "$BUILT/palantarr" "$@"
}

conformance() {
  step cargo build --locked --bins
  palantarr_tools -p palantarr-conformance
  step bash "$HERE/conformance.sh"
}

rust() {
  step pinned_once
  step bash "$HERE/fmt.sh"
  step cargo clippy --locked --all-targets -- -D warnings
  local -a components
  mapfile -t components < <(wasm_plugins | tr ' ' '\n')
  if [ "${#components[@]}" -gt 0 ]; then
    step cargo clippy --locked --target wasm32-wasip2 --lib "${components[@]}" -- -D warnings
    step cargo build --locked --target wasm32-wasip2 --lib "${components[@]}"
  fi
  step cargo test --locked
  # The group's tests of its plugins hosted as components.
  local -a hosted
  mapfile -t hosted < <(hosted_tests | tr ' ' '\n')
  if [ "${#hosted[@]}" -gt 0 ]; then
    step cargo clippy --locked "${hosted[@]}" --all-targets --features plugin-host -- -D warnings
    # shellcheck disable=SC2046
    step cargo test --locked "${hosted[@]}" --features plugin-host $(hosted_only)
  fi
  # Its live tests are linted; Docker and the network run them.
  mapfile -t hosted < <(live_tests | tr ' ' '\n')
  if [ "${#hosted[@]}" -gt 0 ]; then step cargo clippy --locked "${hosted[@]}" --all-targets -- -D warnings; fi
  conformance
  palantarr_tools -p palantarr-plugin-registry
  step "$BUILT/palantarr/debug/palantarr-plugin-registry" check registry/index.yaml
  step node "$HERE/registry-index.mjs" --check
  step node "$HERE/plugin-docs.mjs"
  step node "$HERE/fields-agree.mjs"
}

# ci.yml calls the workflows, and runs the scripts, of the commit Cargo.toml
# takes the crates at.
pinned_once() {
  local crates workflow
  crates="$(sed -nE 's/^palantarr-[a-z-]+ = \{ git = .* rev = "([^"]+)".*/\1/p' Cargo.toml | sort -u)"
  [ -n "$crates" ] || return 0
  workflow="$(sed -nE 's/.*\.github\/workflows\/[a-z-]+\.yml@([^ ]+).*/\1/p; s/^ +palantarr: ([^ $]+)$/\1/p' .github/workflows/ci.yml | sort -u)"
  [ "$crates" = "$workflow" ] || { echo "FAIL Cargo.toml and ci.yml name different commits of palantarr: $crates, $workflow"; return 1; }
}

web() {
  local f
  for f in plugins/*/ui/*.js; do [ ! -e "$f" ] || node --check "$f"; done
  step node "$HERE/check-doc-links.mjs"
  local -a tests
  mapfile -t tests < <(compgen -G 'plugins/*/tests/*.test.mjs' || true)
  [ "${#tests[@]}" -eq 0 ] || step node --test "${tests[@]}"
}

specs() {
  [ -f playwright.config.mjs ] || { echo "skip no browser specs"; return 0; }
  step npm install --no-package-lock --silent --no-audit --no-fund
  if [ -n "${E2E_BASE_URL:-}" ]; then
    step npx playwright test "$@"
  else
    E2E_BASE_URL=http://palantarr.invalid step npx playwright test --list
  fi
}

images() {
  RUST_IMAGE="$(sed -n 's/^# image = //p' rust-toolchain.toml)" step docker buildx bake -f docker-bake.hcl "$@"
}

supply_chain() { step cargo deny check; }

# Cargo's own local settings: every crate palantarr's folder $1 has replaces the
# one Cargo.toml names, with a lock file beside the build, not the committed one.
local_crates() {
  local at url
  at="$(cd "${1:?the folder palantarr is in}" && { pwd -W 2>/dev/null || pwd; })"
  url="$(sed -nE 's/^palantarr-sdk = \{ git = "([^"]+)".*/\1/p' Cargo.toml)"
  mkdir -p target/local
  cp Cargo.lock target/local/Cargo.lock
  {
    if [ -n "$url" ]; then echo "[patch.\"$url\"]"; else echo "[patch.crates-io]"; fi
    sed -nE 's/^(palantarr-([a-z0-9-]+)) = (\{ git|").*/\1 \2/p' Cargo.toml |
      while read -r name crate; do echo "$name = { path = \"$at/crates/$crate\" }"; done
    printf '[resolver]\nlockfile-path = "%s/target/local/Cargo.lock"\n' "$(pwd -W 2>/dev/null || pwd)"
  } > .cargo/local.toml
  echo "ok   building with palantarr's crates in $at (bash check.sh local off: with those Cargo.toml names)"
}

[ $# -gt 0 ] || { sed -n '2,14p' "${BASH_SOURCE[0]}"; exit 2; }
case "$1" in
  specs | images | local) job="$1"; shift; if [ "$job" = local ]; then local_crates "$@"; else "$job" "$@"; fi; exit ;;
esac
for job in "$@"; do
  case "$job" in
    rust | conformance | web) "$job" ;;
    supply-chain) supply_chain ;;
    *) echo "unknown job: $job" >&2; exit 2 ;;
  esac
done
echo "ok   lifted.sh $*"
exit
}
