#!/usr/bin/env bash
# What changed since BASE ($1), for CI's `changes` job and ci.sh --changed:
#   crates=       the crates it can affect (lib/affected.mjs): all, none or names
#   parts=        ci.sh's Rust jobs that check them, as JSON
#   full=true     nothing is narrowed: a release's commit (the workspace's
#                 version changed), or BASE can't be found (a new branch, a
#                 tag, a force push). Every line here is then true
#   code=false    every file is under docs/ and no Rust test reads it
#   rust=false    every file is docs/ or the web app's own (web/, but its
#                 demo answers, which are held to the plugins), and no
#                 Rust test reads it
#   charts=false  every file is a program's source (.rs, .js, .css)
#   mobile=true   the app (desktop/) or the toolchain changed: the mobile
#                 builds' business
#   deploy=true   a file of what deploys changed: the charts, Compose, the
#                 image builds, palantarr.sh or the stack checks (outside a
#                 release those run for these alone)
{
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
base="${1:-}"
deploys='^(deploy/|compose[^/]*\.yaml$|\.env\.example$|docker-bake\.hcl$|palantarr\.sh$|web/nginx\.conf\.template$|\.github/scripts/(check-compose-stack\.sh|check-app-login\.sh|lib/))|(^|/)(Dockerfile|[^/]*\.Dockerfile|\.dockerignore|[^/]*\.dockerignore)$'

everything() {
  echo crates=all
  echo "parts=$(PALANTARR_CRATES=all node "$here/lib/members.mjs" parts)"
  printf '%s=true\n' full code rust charts mobile deploy
  exit
}

if [ -z "$base" ] || [ "$base" = 0000000000000000000000000000000000000000 ] ||
  ! { git cat-file -e "$base^{commit}" 2>/dev/null || git fetch -q --depth=1 origin "$base" 2>/dev/null; }; then
  everything
fi
affected="$(node "$here/lib/affected.mjs" "$base")"
! grep -qx 'release=true' <<<"$affected" || everything
crates="$(sed -n 's/^crates=//p' <<<"$affected")"
parts="$(PALANTARR_CRATES="$crates" node "$here/lib/members.mjs" parts)"
changed="$({ git diff --name-only --no-renames "$base"; git ls-files -o --exclude-standard; } | sort -u)"

# Whether every file changed matches $1, and no crate CI compiles reads one.
only() {
  [ -n "$changed" ] && [ "$parts" = '["rust-plugins"]' ] && ! grep -Evq "$1" <<<"$changed"
}
echo "crates=$crates"
echo "parts=$parts"
echo full=false
if only '^docs/'; then echo code=false; else echo code=true; fi
if only '^(docs|web)/' && ! grep -q '^web/assets/demo/' <<<"$changed"; then echo rust=false; else echo rust=true; fi
if [ -n "$changed" ] && ! grep -Evq '\.(rs|js|css)$' <<<"$changed"; then echo charts=false; else echo charts=true; fi
if grep -Eq '^(desktop/|Cargo\.lock$|rust-toolchain\.toml$)' <<<"$changed"; then echo mobile=true; else echo mobile=false; fi
if grep -Eq "$deploys" <<<"$changed"; then echo deploy=true; else echo deploy=false; fi
exit
}
