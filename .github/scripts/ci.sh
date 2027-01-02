#!/usr/bin/env bash
# CI's checks, by job: ci.yml runs each job's from here, and so does
# `./palantarr.sh check` on a machine, so what passes here passes there.
# ci.yml installs the tools; elsewhere crap.sh brings its own in a
# container, and the rest are the dev loop's.
#
#   bash .github/scripts/ci.sh <rust|rust-lints|rust-hosted|rust-tests[-<share>]|rust-scores|rust-plugins|rust-windows[-<share>]|desktop|supply-chain|web|charts>...
#   bash .github/scripts/ci.sh --changed [<base>]   the jobs and crates a change since <base>
#                                                   (origin/main) can affect, committed or not
#
# The stack jobs (chart-stack, compose-stack) need images: `./palantarr.sh
# verify` and check-compose-stack.sh run them.
{
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
cd "$REPO"

# shellcheck source=.github/scripts/lib/step.sh
. "$HERE/lib/step.sh"
# shellcheck source=.github/scripts/lib/stop.sh
. "$HERE/lib/stop.sh"

# CI runs its parts side by side, each on a machine of its own, the tests
# shared out between several (rust-tests-<share>), whose coverage rust-scores
# then holds together. Each but rust_plugins checks only PALANTARR_CRATES,
# when it's set: the crates a change can affect (lib/affected.mjs).
rust() {
  rust_lints
  rust_hosted
  rust_tests
  rust_plugins
}

rust_lints() {
  local usual others server hosted components tool
  usual="$(usual_members)"
  others="$(other_members)"
  server="$(checked palantarr-server)"
  # shellcheck disable=SC2046
  hosted="$(checked $(hosted_tests))"
  # shellcheck disable=SC2046
  components="$(checked $(wasm_plugins))"
  step bash .github/scripts/fmt.sh
  # The contract's crate with none of its features, as the server's API has
  # it: in any build beside a plugin's, theirs hide what it's missing.
  tool="$(checked palantarr-sdk)"
  step_for "$tool" cargo clippy --locked -p palantarr-sdk --lib -- -D warnings
  # The services (the workspace's default members); the desktop app needs a
  # webview toolkit and builds on its own.
  # shellcheck disable=SC2086
  step_for "$usual" cargo clippy --locked $usual --all-targets -- -D warnings
  step_for "$server" cargo clippy --locked -p palantarr-server --all-targets --features plugin-host -- -D warnings
  # What a lifted repository builds from here (lifted.sh), each alone: with
  # others, their features hide one it doesn't ask for.
  tool="$(checked palantarr-conformance)"
  step_for "$tool" cargo clippy --locked -p palantarr-conformance --bins -- -D warnings
  tool="$(checked palantarr-plugin-registry)"
  step_for "$tool" cargo clippy --locked -p palantarr-plugin-registry --bins -- -D warnings
  # The members that aren't default ones, the live tests among them, are
  # held to the same lints. What only Linux compiles is compiled in crap.sh's
  # container on another machine.
  # shellcheck disable=SC2086
  step_for "$others" cargo clippy --locked $others --all-targets --all-features -- -D warnings
  # And those of plugins hosted as components, off by default.
  # shellcheck disable=SC2086
  step_for "$hosted" cargo clippy --locked $hosted --all-targets --features plugin-host -- -D warnings
  # And those of every WASI 0.2 plugin component.
  # shellcheck disable=SC2086
  step_for "$components" cargo clippy --locked --target wasm32-wasip2 --lib $components -- -D warnings
}

# The in-process host, running every WASI 0.2 plugin component.
rust_hosted() {
  local hosted components
  # shellcheck disable=SC2046
  hosted="$(checked $(hosted_tests))"
  # shellcheck disable=SC2046
  components="$(checked $(wasm_plugins))"
  # shellcheck disable=SC2086
  step_for "$components" cargo build --locked --target wasm32-wasip2 --lib $components
  # shellcheck disable=SC2046,SC2086
  step_for "$hosted" cargo test --locked $hosted --features plugin-host $(hosted_only)
}

# The tests, measured: no function's CRAP score rises. A share of them ($1)
# is only measured, its scores rust_scores' to hold.
rust_tests() {
  if [ -n "${1:-}" ]; then
    step bash .github/scripts/crap.sh --measure "$1"
  else
    step bash .github/scripts/crap.sh --check
  fi
}

# The scores of what the shares measured (crap.sh's MEASURED).
rust_scores() { step bash .github/scripts/crap.sh --measured --check; }

# What compares files across the repository with what the plugins say, and
# holds each to the contract: for any change, as no crate says it's read.
rust_plugins() {
  other_case
  local of
  # The contract's and the server API's reference pages match their types.
  # And each thing a manifest can hold is a feature, or may be dropped.
  of="$(checked palantarr-sdk)"
  step_for "$of" cargo test --locked -p palantarr-sdk --features schema --test reference --test features
  of="$(checked palantarr-api)"
  step_for "$of" cargo test --locked -p palantarr-api --features schema --test reference --test openapi
  # What each plugin offers, in the index, the deployment files and the
  # demo, is what the plugins say; every plugin serves its guides.
  step cargo build --locked --bins
  # The registry's index: valid, every icon there.
  step cargo run --locked -q -p palantarr-plugin-registry -- check registry/index.yaml
  step node .github/scripts/registry-index.mjs --check
  step node .github/scripts/listing-pictures.mjs
  step node .github/scripts/plugin-files.mjs --check
  step node .github/scripts/sync-fixtures.mjs --check
  step node .github/scripts/demo-files.mjs --check
  # The plugins agree on what each field is.
  step node .github/scripts/fields-agree.mjs
  step node .github/scripts/plugin-docs.mjs
  python_plugin
  # Every plugin that ships, as built above, registered and checked.
  step bash .github/scripts/conformance.sh
}

# What moves files, and the managers' long runs, on a disk that takes case
# the other way too: Linux's own heeds it, Windows' ignores it. Of any crate
# with a test of those names, those tests and its own.
other_case() {
  local t crate crates="" targets=""
  for t in {crates,plugins,tests}/*/tests/{replacing,histories,long_run}.rs; do
    [ -f "$t" ] || continue
    # shellcheck disable=SC2046
    crate="$(checked $(package "${t%/tests/*}/Cargo.toml"))"
    [ -n "$crate" ] || continue
    crates+=" $crate"
    t="${t##*/}"
    targets+=" --test ${t%.rs}"
  done
  # shellcheck disable=SC2086
  step_for "$crates" bash .github/scripts/other-case.sh cargo test --locked $crates --lib $targets
}

# A plugin in a second language: its own tests, then held to the contract,
# registered with the checker standing in for its server.
python_plugin() {
  (cd examples/python-plugin && step python3 -m unittest)
  PORT=8089 PALANTARR_SERVER_URL=http://127.0.0.1:8090 python3 examples/python-plugin/plugin.py &
  local plugin=$!
  local rc=0
  step target/debug/palantarr-conformance http://127.0.0.1:8089 --server 127.0.0.1:8090 --writes || rc=$?
  stop_process "$plugin"
  return "$rc"
}

# A Windows checkout (core.autocrlf) builds and tests the same as Linux:
# all of it, or a share ($1), the first with what's run once.
rust_windows() {
  local usual
  usual="$(usual_members "$@")"
  step bash .github/scripts/check-lf.sh
  # shellcheck disable=SC2086
  step_for "$usual" cargo test --locked $usual
  [ "${1:-1}" != 1 ] || other_case
}

# The desktop app and its tests, where its webview toolkit is: a machine's
# own check. CI builds the app at a release.
desktop() {
  step cargo clippy --locked -p palantarr-desktop --all-targets -- -D warnings
  step cargo test --locked -p palantarr-desktop
  # What it does on Linux alone is compiled nowhere else.
  [ "$(uname -s)" = Linux ] ||
    step bash desktop/linux/in-image.sh 'cargo test --locked -p palantarr-desktop'
}

supply_chain() {
  step cargo deny check
  # No crate declares a dependency it does not use.
  step cargo machete
  # Its own db path, so cargo-audit's clone doesn't collide with cargo-deny's.
  step cargo audit --db "${TMPDIR:-/tmp}/advisory-db"
}

# The web app is plain JS with no build step: a syntax check catches what a
# compiler would.
web() {
  for f in web/*.js web/lib/*.js plugins/*/ui/*.js web/assets/demo/ui/*/*.js; do node --check "$f"; done
  step bash .github/scripts/check-lf.sh
  step node .github/scripts/check-doc-links.mjs
  step node .github/scripts/check-config-docs.mjs
  step node .github/scripts/check-plugin-api-docs.mjs
  step node .github/scripts/check-contract-docs.mjs
  # What a plugin built on the last contract relies on is still in this one.
  step node .github/scripts/check-contract-additive.mjs
  step node .github/scripts/check-planning.mjs
  step node .github/scripts/check-changelog.mjs
  # A plugin the live suite runs is graded so, and only one it runs.
  step node .github/scripts/check-maturity.mjs
  step node .github/scripts/repo-layout.mjs --check
  step node .github/scripts/check-library-page.mjs
  # Only an integration plugin names an outside tool.
  step node .github/scripts/outside-names.mjs
  step node .github/scripts/no-special-cases.mjs
  # No failure caught and neither shown nor logged, and its baseline only shrinks.
  step node .github/scripts/silent-failures.mjs
  # No test gives what is meant to come less than a minute.
  step node .github/scripts/short-limits.mjs
  # No new copy-paste, and the baseline of old clones only shrinks.
  step bash .github/scripts/clones.sh
  step node --test web/tests/*.test.mjs .github/scripts/tests/*.test.mjs plugins/*/tests/*.test.mjs desktop/android/tests/*.test.mjs
}

charts() {
  local chart=deploy/helm/palantarr
  step helm lint "$chart" -f "$chart/ci/minikube-values.yaml"
  # Compose listens on this machine only; its login has secrets of its own.
  step bash .github/scripts/check-compose.sh
  # The documentation's examples: Compose, the charts, commands, settings.
  step node .github/scripts/check-doc-examples.mjs
  # Every pod: the default seccomp profile, no unused service-account token.
  step bash .github/scripts/check-chart-pods.sh
  # The signature policy: every image checked, none uncovered.
  step bash .github/scripts/check-chart-admission.sh
  # A plugin installed from the store has the pod it has when the chart runs it.
  step node .github/scripts/check-chart-installer.mjs
  # The chart asks only for what it can't know.
  step bash .github/scripts/check-chart-least.sh
  # Each plugin pod reads its own token, none the key it's derived from.
  step bash .github/scripts/check-chart-tokens.sh
  # The web pod sends its security headers on every page and file.
  step bash .github/scripts/check-web-headers.sh
  # Neither it nor Compose's auth proxy logs a grant's token.
  step bash .github/scripts/check-grant-logs.sh
  # Both pass a big file on as it's read, within their memory.
  step bash .github/scripts/check-big-files.sh
  # The e-reader sign-in: a session or a checked password, as that user.
  step bash .github/scripts/check-basic-auth.sh
  # docker-bake.hcl's PLUGINS is every plugin with a Dockerfile.
  step bash .github/scripts/plugins.sh check
  # Every action pinned to a commit; every build base by digest.
  step bash .github/scripts/check-action-pins.sh
  step bash .github/scripts/check-image-pins.sh
  step helm lint "$chart" --set global.pluginMode=in-process
  step helm lint "$chart" --set server.kubernetesInstaller.enabled=true
  step bash .github/scripts/check-chart-urls.sh
  step bash .github/scripts/check-chart-ingress.sh
  step bash .github/scripts/check-chart-media.sh
  step bash .github/scripts/check-chart-shared-cluster.sh
  # Packed as a release's are, they pass the release's own checks.
  step bash .github/scripts/check-chart-packaged.sh
  step helm lint "$chart" -n media -f "$chart/ci/shared-cluster-values.yaml"
  step helm lint "$chart" -f "$chart/ci/minikube-values.yaml" --set ingress.controller=traefik
  step helm lint "$chart" -f "$chart/ci/minikube-values.yaml" -f "$chart/ci/gateway-values.yaml"
  for p in plugins/*/values.yaml; do
    step helm lint deploy/helm/palantarr-plugin -f "$p" --set serverUrl=http://palantarr-server:8080
  done
}

[ $# -gt 0 ] || { sed -n '2,12p' "$0"; exit 2; }
if [ "$1" = --changed ]; then
  said="$(bash .github/scripts/code-changed.sh "$(git merge-base HEAD "${2:-origin/main}")")"
  echo "$said"
  is() { grep -qx "$1" <<<"$said"; }
  set -- web
  # What the charts and the documents' examples are held to isn't code.
  is charts=false || set -- "$@" charts supply-chain
  PALANTARR_CRATES="$(sed -n 's/^crates=//p' <<<"$said")"
  export PALANTARR_CRATES
  [ -z "$(checked palantarr-desktop)" ] || set -- "$@" desktop
  is rust=false || set -- "$@" rust
fi
for job in "$@"; do
  case "$job" in
    rust) rust ;;
    rust-lints) rust_lints ;;
    rust-hosted) rust_hosted ;;
    rust-tests) rust_tests ;;
    rust-tests-[1-9]) rust_tests "${job##*-}" ;;
    rust-scores) rust_scores ;;
    rust-plugins) rust_plugins ;;
    rust-windows) rust_windows ;;
    rust-windows-[1-9]) rust_windows "${job##*-}" ;;
    desktop) desktop ;;
    supply-chain) supply_chain ;;
    web) web ;;
    charts) charts ;;
    *) echo "unknown job: $job" >&2; exit 2 ;;
  esac
done
echo "ok   ci.sh $*"
exit
}
