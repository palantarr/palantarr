#!/usr/bin/env bash
# The commit a push to main is compared with (code-changed.sh): the newest
# whose whole run passed there, so a commit whose run failed, or never
# started as a newer push took its place, is tested with the next. Nothing
# when there's none or GitHub can't say, and then everything is tested; nor
# while the version isn't released, as its release is made from a commit
# tested in full (built-on-main.mjs).
#   GH_TOKEN, GITHUB_REPOSITORY: as a job has them (actions: read)
{
set -uo pipefail
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$(dirname "$0")/../../Cargo.toml" | head -1)"
if ! gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/v$version" --jq .ref >/dev/null 2>&1; then
  echo "$version isn't released: everything is tested" >&2
  exit 0
fi
runs="repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?branch=main&event=push&status=success&per_page=1"
if sha="$(gh api "$runs" --jq '.workflow_runs[0].head_sha // empty')" && [[ "$sha" =~ ^[0-9a-f]{40}$ ]]; then
  echo "$sha"
else
  echo "no run on main that passed was found: everything is tested" >&2
fi
exit 0
}
