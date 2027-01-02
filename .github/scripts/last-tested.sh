#!/usr/bin/env bash
# The commit a push to main is compared with (code-changed.sh): the newest
# whose whole run passed there, so a commit whose run failed, or never
# started as a newer push took its place, is tested with the next. Nothing
# when there's none or GitHub can't say, and then everything is tested.
#   GH_TOKEN, GITHUB_REPOSITORY: as a job has them (actions: read)
{
set -uo pipefail
runs="repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?branch=main&event=push&status=success&per_page=1"
if sha="$(gh api "$runs" --jq '.workflow_runs[0].head_sha // empty')" && [[ "$sha" =~ ^[0-9a-f]{40}$ ]]; then
  echo "$sha"
else
  echo "no run on main that passed was found: everything is tested" >&2
fi
exit 0
}
