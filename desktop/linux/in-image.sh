#!/usr/bin/env bash
# Runs a command in the Linux app's build image (desktop/linux.Dockerfile),
# built first if it isn't, in desktop/ of this checkout:
#   in-image.sh <sh command>
# What it compiles is kept in volumes for the next (`./palantarr.sh linux`,
# and `ci.sh desktop` on a machine that isn't Linux).
{
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
image=palantarr-linux-build
rust="$(sed -n 's/^# image = //p' "$REPO/rust-toolchain.toml")"
[ -n "$rust" ] || { echo "FAIL no image in rust-toolchain.toml" >&2; exit 1; }
echo "the Linux build image (${rust%@*})"
docker build -q -f "$REPO/desktop/linux.Dockerfile" -t "$image" --build-arg RUST_IMAGE="$rust" "$REPO/desktop" >/dev/null
# Docker on Windows wants a Windows path for the mount.
src="$REPO"; ! command -v cygpath >/dev/null || src="$(cygpath -w "$REPO")"
MSYS_NO_PATHCONV=1 docker run --rm --init --memory=10g -v "$src:/w" \
  -v palantarr-linux-cargo:/usr/local/cargo/registry -v palantarr-linux-target:/target \
  -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS -e PALANTARR_VERSION -e PALANTARR_COMMIT "$image" \
  sh -ec "$1"
exit
}
