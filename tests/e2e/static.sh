#!/usr/bin/env bash
# Runs what's in a folder here against the static demo (serve-demo.mjs) in
# the Playwright image pinned by tests/e2e/package.json: `screenshots`, which
# captures the docs', or `demo`, its specs. The rest goes to Playwright.
{
set -euo pipefail

FOLDER="${1:?which folder: screenshots or demo}"
shift
E2E="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$E2E/../.." && pwd)"

# shellcheck source=tests/e2e/playwright.sh
. "$E2E/playwright.sh"
IMAGE="$(playwright_image)"

# Git Bash would rewrite the container's paths as Windows ones.
export MSYS_NO_PATHCONV=1
exec docker run --rm --ipc=host \
  -v "$REPO:/w" -v palantarr-e2e-npm:/root/.npm \
  "$IMAGE" sh -c 'sh /w/tests/e2e/playwright-ready.sh && cd "/w/tests/e2e/$0" && exec npx playwright test --config playwright.config.mjs "$@"' "$FOLDER" "$@"
}
