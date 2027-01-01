# shellcheck shell=bash
# What the scenarios of tests/e2e share, sourced by each one's
# run.sh: the images that ship, on Compose projects, a network and
# volumes of its own, publishing no port of this machine's and reading none
# of its .env; steps played one at a time in a browser there; all of it
# removed at the end.
#
#   . "$HERE/../scenario.sh"
#   scenario "$HERE" "$@"      # its folder, and its arguments (--keep, --pictures)
#
# Its run.sh says how to take its projects down (`down`) and gather their
# logs (`logs`), sets `browser` to the browser's container, then calls
# `begin`, `play` for each step, and `passed`.
#
# Results (a report and trace each step, the logs after a failure):
# tests/e2e/results/<its folder's name>/.

# shellcheck source=tests/e2e/playwright.sh
. "${BASH_SOURCE[0]%/*}/playwright.sh"

scenario() {
  KEEP=""
  PICTURES=""
  steps=0
  SCENARIO="$(basename "$1")"
  REPO="$(cd "$1/../../.." && pwd)"
  RESULTS="$REPO/tests/e2e/results/$SCENARIO"
  E2E_IMAGE="$(playwright_image)"
  export E2E_IMAGE E2E_HOME="palantarr-$SCENARIO" E2E_SCENARIO="$SCENARIO"
  export PALANTARR_TAG="${PALANTARR_TAG:-main}" PALANTARR_DEFAULT_PLUGINS=
  local arg
  for arg in "${@:2}"; do
    case "$arg" in
      --keep) KEEP=1 ;;
      --pictures) PICTURES=1 ;;
      *) echo "run.sh: no $arg (--keep, --pictures, or nothing)" >&2; exit 1 ;;
    esac
  done
}

# An upstream image, as the live tests pin it.
pinned() { sed -n "s/^ *$1 = \"\(.*\)\";/\1/p" "$REPO/tests/e2e-integration/src/images.rs"; }

# The login's settings, this run's alone, on the network `$1`: another than a
# stack beside this has, or another scenario's.
login() {
  PALANTARR_AUTH_COOKIE_SECRET="$(openssl rand -hex 16)"
  PALANTARR_OIDC_CLIENT_SECRET="$(openssl rand -hex 16)"
  PALANTARR_LOGIN_SECRET="$(openssl rand -hex 16)"
  export PALANTARR_AUTH_COOKIE_SECRET PALANTARR_OIDC_CLIENT_SECRET PALANTARR_LOGIN_SECRET
  export PALANTARR_ADMINS=admin@example.com PALANTARR_LOGIN_SUBNET="$1"
}

# Nothing of this machine's .env is read (Git Bash has to hand Compose
# /dev/null as Windows' own).
compose() { (cd "$REPO" && docker compose --env-file /dev/null "$@"); }

# In the browser's container, whose paths Git Bash would rewrite as Windows'.
# shellcheck disable=SC2154 # `browser` is its run.sh's to set
in_browser() { MSYS_NO_PATHCONV=1 docker exec -e E2E_AFTER="${after:-}" -e E2E_STEP="${step:-}" -e E2E_SINCE="${since:-}" "$browser" "$@"; }
# The time there, in seconds: for `since`, when what a step is after began.
now() { in_browser date -u +%s; }

# From nothing: what an interrupted run left is taken down first.
begin() {
  mkdir -p "$RESULTS"
  down
  trap finish EXIT
  quietly docker volume create palantarr-e2e-npm
}

finish() {
  local rc=$?
  if [ "$rc" != 0 ]; then
    logs || true
    echo "FAILED: $RESULTS (each step's report, and the logs)" >&2
  fi
  [ -n "$KEEP" ] || down
  exit "$rc"
}

# With --pictures: takes the plugin listings' pictures of the stack as it is
# now (its folder's pictures.spec.mjs), and ends the run there.
pictured() {
  [ -n "$PICTURES" ] || return 0
  play pictures
  passed
  exit 0
}

passed() { echo "== passed in $SECONDS s"; }

# Has `$@` done quietly; what it said is shown if it fails.
quietly() {
  local said
  said="$("$@" 2>&1)" || { printf '%s\n' "$said" | tail -30 >&2; echo "failed: $*" >&2; return 1; }
}

# A step's specs, what came before it said to them, and how long it took.
play() {
  local spec="$1" after="${2:-}" began=$SECONDS step
  step="$((steps += 1))-$spec"
  echo "== $spec${after:+, after $after}"
  # By its path: the name alone is any that ends in it, too.
  in_browser sh -c 'cd "/w/tests/e2e/$1" && exec npx playwright test "$2"' run "$SCENARIO" "/$spec.spec.mjs"
  echo "   ($((SECONDS - began)) s)"
}
