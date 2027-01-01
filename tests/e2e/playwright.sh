# shellcheck shell=bash
# The Playwright image the browser tests run in, sourced by the scripts that
# start it. It's the test runner's own version: the two move together.
playwright_image() {
  local e2e="${BASH_SOURCE[0]%/*}"
  printf 'mcr.microsoft.com/playwright:v%s-noble' "$(sed -n 's/.*"@playwright\/test": "\(.*\)".*/\1/p' "$e2e/package.json")"
}
