#!/usr/bin/env bash
# Every image palantarr builds from or runs is pinned by digest: each
# Dockerfile's outside bases, the images scripts and manifests run (the live
# tests' are tests/e2e-integration/src/images.rs, held by its own test), and
# the Rust image beside the toolchain in rust-toolchain.toml, which must be
# that toolchain's. No `# syntax` line fetches a frontend; BuildKit's own
# builds them.
{
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO" || exit 1
fail=0

while IFS= read -r file; do
  grep -qi '^# *syntax=' "$file" && { echo "FAIL $file: a # syntax frontend"; fail=1; }
  # The image of each FROM: another stage or bake context has no / or :.
  while read -r image; do
    image="$(sed 's/\${[A-Z_]*:-\([^}]*\)}/\1/g' <<<"$image")" # an ARG's default
    case "$image" in
      scratch | '${RUST_IMAGE}') ;;
      */* | *:*) [[ "$image" == *@sha256:* ]] || { echo "FAIL $file: $image isn't pinned by digest"; fail=1; } ;;
    esac
  done < <(sed -n 's/^FROM \(--[^ ]* \)*\([^ ]*\).*/\2/p' "$file")
done < <(git ls-files '*Dockerfile' '*.Dockerfile')

# Every outside image a script or manifest runs: a tagged name with a / or on
# a `docker run` or image line. Our own images are pinned at release, and
# made-up names (example/...) run nowhere.
while IFS=: read -r file line text; do
  [[ "$text" == */* || "$text" =~ docker\ run|image ]] || continue
  while read -r image; do
    case "$image" in
      *@sha256:* | ghcr.io/palantarr/* | *example*) ;;
      # How a signing tool is told where a password is.
      pass:*) ;;
      *) echo "FAIL $file:$line: $image isn't pinned by digest"; fail=1 ;;
    esac
  done < <(grep -oE "(^|[ =\"'])[a-z][a-z0-9.-]*(/[a-z0-9._-]+)*:[a-zA-Z0-9][a-zA-Z0-9._-]*(@sha256:[0-9a-f]{64})?([ \"']|$)" <<<"$text" |
    tr -d " =\"'")
done < <(git ls-files '*.sh' '*.yaml' '*.yml' ':!docs/' ':!registry/' | xargs grep -nE "[a-z]:[a-zA-Z0-9]")

channel="$(sed -n '/^channel/s/[^0-9.]//gp' rust-toolchain.toml)"
image="$(sed -n 's/^# image = //p' rust-toolchain.toml)"
if [[ "$image" != rust:"$channel"-*@sha256:* ]]; then
  echo "FAIL rust-toolchain.toml: its image ($image) isn't rust:$channel-…@sha256:…"
  fail=1
elif ! docker buildx imagetools inspect "$image" --format '{{json .Image}}' | grep -q "\"RUST_VERSION=$channel\""; then
  echo "FAIL rust-toolchain.toml: $image isn't Rust $channel"
  fail=1
fi

[ "$fail" = 0 ] && echo "ok   every outside image pinned by digest, the Rust image the toolchain's"
exit "$fail"
}
