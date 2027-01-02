#!/usr/bin/env bash
# What changed since BASE ($1), for CI's `changes` job:
#   code=false    every file is under docs/ and no Rust test reads it
#   rust=false    every file is docs/ or the web app's own (web/, but its
#                 demo answers, which Rust tests hold to the plugins)
#   mobile=true   the app (desktop/) or the toolchain changed: the mobile
#                 builds' business
#   deploy=true   a file of what deploys changed: the charts, Compose, the
#                 image builds, palantarr.sh or the stack checks (outside a
#                 release those run for these alone)
# All true when BASE can't be found (a new branch, a tag, a force push).
{
set -euo pipefail

base="${1:-}"
# The pages Rust tests hold to the code.
read_by_tests='^docs/developing/(plugins/reference\.md|plugins/contract\.schema\.json|palantarr/server-api\.md)$'
deploys='^(deploy/|compose[^/]*\.yaml$|\.env\.example$|docker-bake\.hcl$|palantarr\.sh$|web/nginx\.conf\.template$|\.github/scripts/(check-compose-stack\.sh|check-app-login\.sh|lib/))|(^|/)(Dockerfile|[^/]*\.Dockerfile|\.dockerignore|[^/]*\.dockerignore)$'

if [ -z "$base" ] || [ "$base" = 0000000000000000000000000000000000000000 ] ||
  ! { git cat-file -e "$base^{commit}" 2>/dev/null || git fetch -q --depth=1 origin "$base" 2>/dev/null; }; then
  echo code=true
  echo deploy=true
  echo rust=true
  echo mobile=true
  exit 0
fi
changed="$(git diff --name-only "$base" HEAD)"
if [ -n "$changed" ] && ! grep -v '^docs/' <<<"$changed" | grep -q . && ! grep -Eq "$read_by_tests" <<<"$changed"; then
  echo code=false
else
  echo code=true
fi
if grep -Eq "$deploys" <<<"$changed"; then echo deploy=true; else echo deploy=false; fi
if [ -n "$changed" ] && ! grep -Ev '^(docs|web)/' <<<"$changed" | grep -q . &&
  ! grep -Eq "$read_by_tests|^web/assets/demo/" <<<"$changed"; then
  echo rust=false
else
  echo rust=true
fi
if grep -Eq '^(desktop/|Cargo\.lock$|rust-toolchain\.toml$)' <<<"$changed"; then echo mobile=true; else echo mobile=false; fi
exit
}
