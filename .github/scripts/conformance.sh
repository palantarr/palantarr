#!/usr/bin/env bash
# Every plugin that ships (plugins.sh images), as built by
# `cargo build --bins`, held to the contract: each registers with the
# checker standing in for its server, and is checked with the key it's
# given, its writes (a request, the events) sent: nothing real is behind
# it. With no upstream configured, an error that says why is an answer.
#   conformance.sh [plugin...]   all of them when none are named
# PALANTARR_ROOT: the repository whose plugins they are, when it isn't this
# one; PALANTARR_CONFORMANCE: the checker, when it isn't that one's.
{
set -u
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=.github/scripts/lib/stop.sh
. "$here/lib/stop.sh"
cd "${PALANTARR_ROOT:-$here/../..}"
built="${CARGO_TARGET_DIR:-$PWD/target}/debug"
checker="${PALANTARR_CONFORMANCE:-$built/palantarr-conformance}"
plugins=("$@")
[ ${#plugins[@]} -gt 0 ] || mapfile -t plugins < <(bash "$here/plugins.sh" images)
work="$(mktemp -d)"
served=()
trap 'stop_process "${served[@]}"; wait; rm -rf "$work"' EXIT

# Each checker, then its plugin, on ports of their own, all at once.
port=18100
checkers=()
for p in "${plugins[@]}"; do
  exe="$built/palantarr-plugin-$p"
  [ -x "$exe" ] || exe="$exe.exe"
  mkdir -p "$work/$p"
  if [ ! -x "$exe" ]; then
    echo "FAIL not built: palantarr-plugin-$p" > "$work/$p/findings"
    continue
  fi
  at=$port server=$((port + 1))
  port=$((port + 2))
  "$checker" "http://127.0.0.1:$at" --server "127.0.0.1:$server" --writes \
    > "$work/$p/findings" 2>&1 &
  checkers+=($!)
  (cd "$work/$p" && PORT=$at PALANTARR_SERVER_URL="http://127.0.0.1:$server" \
    PALANTARR_PLUGIN_URL="http://127.0.0.1:$at" exec "$exe") > "$work/$p/log" 2>&1 &
  served+=($!)
done
wait "${checkers[@]}" 2>/dev/null

failed=0
for p in "${plugins[@]}"; do
  if grep -q '^FAIL' "$work/$p/findings" || ! grep -q '^ok' "$work/$p/findings"; then
    failed=$((failed + 1))
    echo "FAIL $p"
    sed 's/^/  /' "$work/$p/findings"
    [ -f "$work/$p/log" ] && tail -n 20 "$work/$p/log" | sed 's/^/  log: /'
  else
    echo "ok   $p ($(grep -c '^ok' "$work/$p/findings") checks)"
  fi
done
[ "$failed" -eq 0 ] || { echo "$failed of ${#plugins[@]} plugins don't keep the contract"; exit 1; }
exit
}
