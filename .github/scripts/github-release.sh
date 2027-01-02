#!/usr/bin/env bash
# Files on the GitHub release of the tag a job runs for, made if it isn't there.
#   bash .github/scripts/github-release.sh dist/palantarr-compose.tar.gz
{
set -euo pipefail
tag="${GITHUB_REF_NAME:?}"
if gh release view "$tag" >/dev/null 2>&1; then
  gh release upload "$tag" "$@" --clobber
else
  gh release create "$tag" "$@" --title "$tag" --generate-notes
fi
exit
}
