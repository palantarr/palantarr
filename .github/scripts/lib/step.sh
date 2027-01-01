# shellcheck shell=bash
# What the scripts that run CI's checks share (ci.sh, lifted.sh, crap.sh).

# The plugins that compile to a component, as cargo's arguments.
wasm_plugins() { bash "${BASH_SOURCE[0]%/*}/../plugins.sh" wasm | sed 's/^/-p palantarr-plugin-/'; }

# The test packages (tests/*) whose manifest says $1, as cargo's -p arguments.
test_packages() {
  local m
  for m in tests/*/Cargo.toml; do
    grep -q "$1" "$m" && sed -nE '0,/^name = "(.*)"/s//-p \1/p' "$m"
  done
  return 0
}
# Those of plugins hosted as components, and the live ones.
hosted_tests() { test_packages '^plugin-host = '; }
# The tests only a build with the plugin host has, as cargo's --test arguments.
hosted_only() {
  local t
  for t in tests/*/tests/*.rs; do
    if grep -q '^#!\[cfg(feature = "plugin-host")\]' "$t"; then t="${t##*/}"; echo "--test ${t%.rs}"; fi
  done | sort -u
}
live_tests() { test_packages '^palantarr-e2e-integration\|^name = "palantarr-e2e-integration"'; }

# The workspace's members a plain build leaves out, as cargo's -p arguments;
# those that can't be compiled here are said (members.mjs).
other_members() { node "${BASH_SOURCE[0]%/*}/members.mjs"; }

# A check, named, and how long it took.
step() {
  echo "== $*"
  local start=$SECONDS
  "$@"
  echo "   ($((SECONDS - start))s)"
}
