#!/usr/bin/env bash
# The version a CI build's signatures bind (`cosign sign -a
# org.opencontainers.image.version=...`): a release's, from its `vX.Y.Z`
# tag on a commit main has, whose Cargo.toml says that version, or main's,
# `main-<commit>`, so a build of main never stands for a release. Nothing
# else signs. A tag's commit is checked against origin's main, fetched here.
{
set -euo pipefail
case "${GITHUB_REF:?}" in
  refs/heads/main) echo "main-${GITHUB_SHA:?}" ;;
  refs/tags/v*)
    if ! [[ "$GITHUB_REF" =~ ^refs/tags/v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
      echo "signed-version.sh: ${GITHUB_REF} isn't a release's tag (vX.Y.Z)" >&2
      exit 1
    fi
    git fetch --quiet --no-tags origin +refs/heads/main:refs/remotes/origin/main
    if ! git merge-base --is-ancestor "${GITHUB_SHA:?}" refs/remotes/origin/main; then
      echo "signed-version.sh: ${GITHUB_REF} tags ${GITHUB_SHA}, which main hasn't" >&2
      exit 1
    fi
    # What the apps and every plugin say they are.
    version="$(git show "${GITHUB_SHA}:Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -n 1)"
    if [ "$version" != "${GITHUB_REF#refs/tags/v}" ]; then
      echo "signed-version.sh: ${GITHUB_REF} tags version ${version:-unknown} (Cargo.toml's): set that first" >&2
      exit 1
    fi
    echo "$version"
    ;;
  *)
    echo "signed-version.sh: ${GITHUB_REF} doesn't sign (main and vX.Y.Z tags only)" >&2
    exit 1
    ;;
esac
exit
}
