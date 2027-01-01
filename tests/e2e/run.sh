#!/usr/bin/env bash
# Runs the browser specs against the stack at $1 (e.g. http://palantarr.localhost),
# in the Playwright image pinned to package.json's version; any further
# arguments go to `playwright test` (a spec's path, --grep, ...).
# Results (the report, a failure's trace and screenshot): tests/e2e/results/.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
BASE="${1:?usage: run.sh <stack url> [playwright args]}"; shift

# shellcheck source=tests/e2e/playwright.sh
. "$HERE/playwright.sh"
IMAGE="$(playwright_image)"

# The stack's host is this machine's loopback: the container is sent to the
# host for it, the browser by its own rule (it keeps *.localhost on loopback
# whatever /etc/hosts says), the specs' own requests by /etc/hosts.
HOST="$(printf '%s' "$BASE" | sed -E 's#^[a-z]+://([^/:]+).*#\1#')"

# Git Bash would rewrite the container's paths as Windows ones.
export MSYS_NO_PATHCONV=1
exec docker run --rm --ipc=host --add-host "$HOST:host-gateway" \
  -v "$REPO:/w" -v palantarr-e2e-npm:/root/.npm \
  -e E2E_BASE_URL="$BASE" -e E2E_RESOLVE="MAP $HOST host.docker.internal" \
  -e E2E_AUTH_DIR=/w/tests/e2e/results/.auth \
  -e E2E_ADMIN_EMAIL -e E2E_ADMIN_PASSWORD -e E2E_USER_EMAIL -e E2E_USER_PASSWORD \
  "$IMAGE" sh -c 'sh /w/tests/e2e/playwright-ready.sh && cd /w/tests/e2e && exec npx playwright test "$@"' run "$@"
}
