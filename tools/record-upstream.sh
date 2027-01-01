#!/usr/bin/env bash
# Records what the upstreams really answer, as each integration's upstream corpus
# (plugins/<plugin>/tests/upstream/answers/; a flavour's under its plugin's:
# plugins/<plugin>/tests/upstream/<flavour>/).
#
#   tools/record-upstream.sh                  # every seeded one
#   tools/record-upstream.sh <service>...     # some, by name
#
# Each corpus says how it's recorded in its own record.env, beside its
# cases: its `service` (the name here and in its corpus test,
# `upstream_corpus::held_to_what_<service>_answers`), and for one that isn't
# seeded the `PALANTARR_RECORD_UPSTREAM` to record from ("<url> <secret>
# [<name>=<value>...]", from the plugin's own variables where it needs an
# account). Those are named only, never in the default run: their answers
# change, or they need an account.
#
# A seeded one: the e2e suite starts the upstream's container and seeds it
# through its API (tests/e2e-integration/src/seed.rs), then the plugin's
# corpus test runs its cases against it through a recording proxy, which keeps
# each answer with the secret, session and address taken out. Review the diff: cases whose
# expectations no longer hold fail, and say what they got.
{
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
export PALANTARR_SEED_OUT="$root/target/upstream-seed"
mkdir -p "$PALANTARR_SEED_OUT"

# Every corpus's record.env, and its service.
declare -A RECORD=()
for f in plugins/*/tests/upstream/record.env plugins/*/tests/upstream/*/record.env; do
  [ -f "$f" ] || continue
  s="$(sed -n 's/^service=//p' "$f")"
  [ -n "$s" ] || { echo "$f: no service=" >&2; exit 2; }
  RECORD[$s]="$f"
done
seeded() { ! grep -q '^PALANTARR_RECORD_UPSTREAM=' "${RECORD[$1]}"; }

services=("$@")
if [ ${#services[@]} -eq 0 ]; then
  for s in $(printf '%s\n' "${!RECORD[@]}" | sort); do
    if seeded "$s"; then services+=("$s"); fi
  done
fi
for s in "${services[@]}"; do
  [ -n "${RECORD[$s]-}" ] || { echo "no corpus records '$s' (one of: $(printf '%s\n' "${!RECORD[@]}" | sort | paste -sd' ' -))" >&2; exit 2; }
done

CONTAINERS=()
CONTAINER_DIRS=()
cleanup() {
  [ ${#CONTAINERS[@]} -eq 0 ] || docker rm -fv "${CONTAINERS[@]}" >/dev/null 2>&1 || true
  [ ${#CONTAINER_DIRS[@]} -eq 0 ] || rm -rf "${CONTAINER_DIRS[@]}"
  CONTAINERS=()
  CONTAINER_DIRS=()
}
trap cleanup EXIT

status=0
for s in "${services[@]}"; do
  f="${RECORD[$s]}"
  unset PALANTARR_RECORD_UPSTREAM
  if seeded "$s"; then
    echo "== $s: seeding"
    rm -f "$PALANTARR_SEED_OUT/$s.env"
    cargo test -q -p palantarr-e2e-integration --test upstream_seed -- --ignored --exact "$s" --nocapture
    # shellcheck source=/dev/null
    . "$PALANTARR_SEED_OUT/$s.env"
  else
    # shellcheck source=/dev/null
    . "$f"
  fi
  echo "== $s: recording"
  plugin="$(echo "$f" | cut -d/ -f2)"
  PALANTARR_RECORD_UPSTREAM="$PALANTARR_RECORD_UPSTREAM" \
    cargo test -q -p "palantarr-plugin-$plugin" --lib "upstream_corpus::held_to_what_${s}_answers" || status=1
  cleanup
done
exit $status
}
