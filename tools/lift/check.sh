#!/usr/bin/env bash
# This repository's checks, as its CI runs them. The scripts are palantarr's
# own, at the commit Cargo.toml names, fetched into .palantarr as git is set
# up to (a private repository's login is git's).
#
#   bash check.sh rust|web|images|specs|supply-chain...   check this repository
#   bash check.sh conformance        its plugins, held to that commit's contract
#   PALANTARR_AT=main bash check.sh conformance     to main's (release: the last release's)
#   bash check.sh local <folder>     build with the palantarr in <folder>, uncommitted; `local off` stops
{
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
palantarr=@PALANTARR@

if [ "${1:-}" = local ]; then
  [ "${2:?the folder palantarr is in, or off}" != off ] || { rm -f .cargo/local.toml; exit 0; }
  exec bash "$2/.github/scripts/lifted.sh" "$@"
fi

at="${PALANTARR_AT:-$(sed -nE 's/^palantarr-sdk = \{.* rev = "([^"]+)".*/\1/p; s/^palantarr-sdk = "([^"]+)"$/v\1/p' Cargo.toml)}"
if [ "$at" = release ]; then
  at="$(git ls-remote --refs --tags --sort=-v:refname "$palantarr" 'v*' | sed -n '1s/.*refs.tags.//p')"
  [ -n "$at" ] || { echo "skip palantarr has no release yet"; exit 0; }
fi
[ -d .palantarr/.git ] || git init -q .palantarr
git -C .palantarr fetch -q --depth 1 "$palantarr" "$at"
git -C .palantarr checkout -q --force FETCH_HEAD
exec bash .palantarr/.github/scripts/lifted.sh "$@"
}
