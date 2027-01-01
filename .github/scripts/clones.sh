#!/usr/bin/env bash
# Copy-paste detection (BACKLOG 163): jscpd over the Rust and the web's JS,
# tests and fixtures aside, held to the baseline by clones.mjs.
#
#   bash .github/scripts/clones.sh [--update]
#
# jscpd runs by npx in CI, and in a throwaway node container elsewhere.
{
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
cd "$REPO"
OUT="target/clones"
rm -rf "$OUT" && mkdir -p "$OUT"

JSCPD=(npx -y jscpd@4.3.0 --silent --reporters json --output "$OUT" --min-tokens 60
  --max-lines 100000 --max-size 10mb # jscpd skips files past 1,000 lines by default
  --format rust,javascript
  --ignore '**/target/**,**/tests/**,**/testing.rs,**/testing/**,**/node_modules/**,**/assets/demo/**,**/fixtures/**,**/vendor/**'
  crates plugins web desktop/src tools)

if [ -n "${CI:-}" ]; then
  "${JSCPD[@]}" >/dev/null
else
  MSYS_NO_PATHCONV=1 docker run --rm -e NPM_CONFIG_UPDATE_NOTIFIER=false -v "$REPO:/w" -w /w \
    node:22@sha256:452a97b71465cc1dfb61eddf8e5f3b6f156bab7de21f37d25d8a61eaccc24844 "${JSCPD[@]}" >/dev/null
fi

node "$HERE/clones.mjs" "$OUT/jscpd-report.json" "$@"
exit
}
