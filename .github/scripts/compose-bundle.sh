#!/usr/bin/env bash
# A release's Compose bundle: compose.yaml and .env.example with each image
# by the digest its tag has now (a tag can move), and the overlays with
# their config, in $2 and packed beside it as palantarr-compose.tar.gz.
# Prints the bundle's hash, so the one published can be held to the one
# checked.
#   bash .github/scripts/compose-bundle.sh 1.2.0 dist/palantarr
{
set -euo pipefail
version="$1" out="$2"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
mkdir -p "$out/deploy/docker/auth"
node "$repo/.github/scripts/pin-digests.mjs" "$repo/compose.yaml" "$version" > "$out/compose.yaml"
node "$repo/.github/scripts/pin-digests.mjs" "$repo/.env.example" "$version" > "$out/.env.example"
cp "$repo/compose.auth.yaml" "$repo/compose.media.yaml" "$out/"
cp "$repo/deploy/docker/auth/nginx.conf" "$repo/deploy/docker/auth/dex.yaml" "$out/deploy/docker/auth/"
mkdir -p "$out/deploy/helm/palantarr/files"
cp "$repo/deploy/helm/palantarr/files/oauth2-proxy.yaml" "$repo/deploy/helm/palantarr/files/dex-app-clients.tmpl" "$out/deploy/helm/palantarr/files/"
tar -C "$out" -czf "$(dirname "$out")/palantarr-compose.tar.gz" .
(cd "$out" && find . -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -d' ' -f1)
exit
}
