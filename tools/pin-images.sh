#!/usr/bin/env bash
# Moves each image the live tests run (tests/e2e-integration/src/images.rs)
# to the digest its tag names now. Review the diff, then run the suite.
#
#   tools/pin-images.sh
{
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
file="$root/tests/e2e-integration/src/images.rs"
grep -o '"[^"@ ]*@sha256:[0-9a-f]*"' "$file" | tr -d '"' | tr '@' ' ' |
  while read -r image old; do
    new=$(docker buildx imagetools inspect "$image" --format '{{json .Manifest.Digest}}' | tr -d '"')
    [ "$new" = "$old" ] && continue
    echo "$image: $old -> $new"
    sed -i "s|\"$image@$old\"|\"$image@$new\"|" "$file"
  done
exit
}
