#!/usr/bin/env bash
# A release's charts as they're pushed (packaged, their values pinned): each
# lints, every image of every mode is pinned by digest, and the pod and
# signature-policy checks hold for them. Given where the images are and the
# commit's tag (sha-<commit>, the images `verify` runs), each of the release's
# own images is pinned to the digest that tag has.
#   bash .github/scripts/check-chart-pinned.sh dist [ghcr.io/<owner> sha-<commit>]
{
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
dist="$1"
images="${2:-}"
commit="${3:-}"
rendered="$(mktemp)"
trap 'rm -f "$rendered" "$rendered.digests"' EXIT
app="$(ls "$dist"/palantarr-[0-9]*.tgz)"
plugin="$(ls "$dist"/palantarr-plugin-[0-9]*.tgz)"
fail=0
pinned() { # rendered, what
  local loose
  printf "%s\n" "$1" >>"$rendered"
  loose="$(printf '%s\n' "$1" | grep -E '^ +image:' | grep -Ev '@sha256:[0-9a-f]{64}"?$')"
  [ -z "$loose" ] || { echo "FAIL $2: not pinned by digest:"; echo "$loose"; fail=1; }
}

helm lint "$app" >/dev/null || { echo "FAIL $(basename "$app") doesn't lint"; fail=1; }
helm lint "$plugin" -f "$HERE/plugins/demo-books/values.yaml" --set serverUrl=http://palantarr-server:8081 >/dev/null \
  || { echo "FAIL $(basename "$plugin") doesn't lint"; fail=1; }
pinned "$(helm template p "$app")" "palantarr"
pinned "$(helm template p "$app" --set global.pluginMode=in-process)" "palantarr (in-process)"
pinned "$(helm template p "$app" --set server.kubernetesInstaller.enabled=true)" "palantarr (installer)"
pinned "$(helm template p "$app" --set auth.enabled=true --set auth.dex.enabled=true --set secretBootstrap.enabled=true \
  --set 'auth.oauth2Proxy.trustedProxies={10.0.0.0/8}' \
  --set 'server.admins[0]=admin@example.com')" \
  "palantarr (login, Dex, secret bootstrap)"
for values in "$HERE"/plugins/*/values.yaml; do
  pinned "$(helm template p "$plugin" -f "$values" --set serverUrl=http://palantarr-server:8081)" \
    "palantarr-plugin ($(basename "$(dirname "$values")"))"
done
[ "$fail" = 0 ] && echo "ok   the packaged charts: every image pinned by digest"
if [ -n "$commit" ]; then
  : >"$rendered.digests"
  for name in $(node "$HERE/.github/scripts/chart-digests.mjs" names <"$rendered"); do
    printf "%s %s\n" "$name" \
      "$(docker buildx imagetools inspect "${images:?where the images are}/$name:$commit" --format "{{.Manifest.Digest}}")" \
      >>"$rendered.digests"
  done
  if node "$HERE/.github/scripts/chart-digests.mjs" check "$rendered.digests" <"$rendered"; then
    echo "ok   the packaged charts: every image of the release's pinned to $commit's digest"
  else
    fail=1
  fi
fi
bash "$HERE/.github/scripts/check-chart-pods.sh" "$app" "$plugin" || fail=1
bash "$HERE/.github/scripts/check-chart-admission.sh" "$app" || fail=1
node "$HERE/.github/scripts/check-chart-installer.mjs" "$app" || fail=1
exit "$fail"
}
