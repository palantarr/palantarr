# shellcheck shell=bash
# What the scripts that run CI's checks share (ci.sh, lifted.sh, crap.sh).

# The plugins that compile to a component, as cargo's arguments.
wasm_plugins() { bash "${BASH_SOURCE[0]%/*}/../plugins.sh" wasm | sed 's/^/-p palantarr-plugin-/'; }

# The test packages (tests/*) whose manifest says $1, as cargo's -p arguments.
test_packages() {
  local m
  for m in tests/*/Cargo.toml; do
    grep -q "$1" "$m" && package "$m"
  done
  return 0
}
# The crate of manifest $1, as cargo's -p argument.
package() { sed -nE '0,/^name = "(.*)"/s//-p \1/p' "$1"; }

# Of cargo's -p arguments given, those of the crates being checked:
# PALANTARR_CRATES, every one unless it names some (or `none`).
checked() {
  local name
  for name in "$@"; do
    [ "$name" != -p ] || continue
    case " ${PALANTARR_CRATES:-all} " in *" all "* | *" $name "*) echo "-p $name" ;; esac
  done
}
# Those of plugins hosted as components, and the live ones.
hosted_tests() { test_packages '^plugin-host = '; }
# The tests only a build with the plugin host has, as cargo's --test arguments:
# of the crates being checked, as cargo refuses a name none of them has.
hosted_only() {
  local t m
  for t in tests/*/tests/*.rs; do
    m="${t%/tests/*}/Cargo.toml"
    # shellcheck disable=SC2046
    if [ -f "$m" ] && [ -z "$(checked $(package "$m"))" ]; then continue; fi
    if grep -q '^#!\[cfg(feature = "plugin-host")\]' "$t"; then t="${t##*/}"; echo "--test ${t%.rs}"; fi
  done | sort -u
}
live_tests() { test_packages '^palantarr-e2e-integration\|^name = "palantarr-e2e-integration"'; }

# The workspace's members being checked, as cargo's -p arguments (members.mjs):
# those a plain build has, or the share $1 of them, and those it leaves out,
# of which it says what can't be compiled here.
usual_members() { node "${BASH_SOURCE[0]%/*}/members.mjs" usual "$@"; }
other_members() { node "${BASH_SOURCE[0]%/*}/members.mjs" others; }

# A check of the crates in $1 (cargo's -p arguments): none when there are none.
step_for() { [ -z "$1" ] || step "${@:2}"; }

# A check, named, and how long it took.
step() {
  echo "== $*"
  local start=$SECONDS
  "$@"
  echo "   ($((SECONDS - start))s)"
}
