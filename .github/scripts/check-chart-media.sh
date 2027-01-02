#!/usr/bin/env bash
# Large media's own address (ingress.media): with each controller, a route
# of its own that passes grants alone, with no login and the user's headers
# cleared, told to the server and the web pod. Unset, nothing of it renders.
{
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHART="$HERE/deploy/helm/palantarr"
VALUES="$CHART/ci/minikube-values.yaml"
fail=0
. "$HERE/.github/scripts/lib/rendered.sh"

render() { helm template p "$CHART" -f "$VALUES" "$@"; }
media=(--set ingress.media.host=media.example.com)
route=p-palantarr-media

off="$(render)"
lacks "$off" "PALANTARR_MEDIA" "no media address, yet its settings render"
lacks "$off" "$route" "no media address, yet its route renders"

# Only the grants' paths, whatever routes it.
alone() {
  local paths; paths="$(printf '%s\n' "$1" | sed -n 's/.*path: \({ type: PathPrefix, value: \)\{0,1\}\(\/[^ ]*\).*/\2/p' | sort | tr '\n' ' ')"
  [ "$paths" = "/api/v1/asset-grants /api/v1/session-grants " ] || { echo "FAIL $2: the media address passes \"$paths\""; fail=1; }
  lacks "$1" "auth-url" "$2: the media address asks the login"
  lacks "$1" "-login@" "$2: the media address asks the login"
  lacks "$1" "ExternalAuth" "$2: the media address asks the login"
}

n="$(render "${media[@]}" --set ingress.media.port=8443 --set 'ingress.media.tls[0].hosts[0]=media.example.com' \
  --set 'ingress.media.tls[0].secretName=media-tls' --set ingress.media.className=outside \
  --set 'ingress.annotations.of=the-app' --set 'ingress.media.annotations.of=media')"
r="$(doc "$n" Ingress "$route")"
alone "$r" nginx
has "$r" 'host: "media.example.com"' "nginx: the media address's host"
has "$r" "ingressClassName: outside" "nginx: its own class"
has "$r" "secretName: media-tls" "nginx: its own certificate"
has "$r" "of: media" "nginx: its own annotations"
lacks "$r" "the-app" "nginx: the app's annotations on it"
has "$r" 'nginx.ingress.kubernetes.io/proxy-read-timeout: "3600"' "nginx: a session's stream is cut"
has "$r" 'nginx.ingress.kubernetes.io/proxy-buffering: "off"' "nginx: a stream is buffered"
for pod in server web; do
  has "$(doc "$n" Deployment "p-palantarr-$pod")" '{ name: PALANTARR_MEDIA_ADDRESS, value: "https://media.example.com:8443" }' "the $pod isn't told the media address"
done
has "$(render "${media[@]}")" 'value: "https://media.example.com" }' "443 is named in the address"

t="$(render "${media[@]}" --set ingress.controller=traefik)"
r="$(doc "$t" Ingress "$route")"
alone "$r" traefik
has "$r" "router.middlewares: \"default-$route-strip-user@kubernetescrd\"" "traefik: the user's headers aren't cleared"
m="$(doc "$t" Middleware "$route-strip-user")"
has "$r" 'router.tls: "true"' "traefik: the media address isn't on TLS with no certificate named"
has "$(doc "$(render "${media[@]}" --set ingress.controller=traefik --set-json 'ingress.media.annotations={"traefik.ingress.kubernetes.io/router.tls":"false"}')" Ingress "$route")" \
  'router.tls: "false"' "traefik: its TLS can't be set over"
for h in Email Preferred-Username Picture User Groups Access-Token; do
  has "$m" "X-Auth-Request-$h: \"\"" "traefik: X-Auth-Request-$h isn't cleared"
done

g="$(render "${media[@]}" -f "$CHART/ci/gateway-values.yaml")"
r="$(doc "$g" HTTPRoute "$route")"
alone "$r" gateway
has "$r" 'hostnames: ["media.example.com"]' "gateway: the media address's host"
has "$r" '{"name":"public","namespace":"gateway-system"}' "gateway: the app's Gateway, with none of its own"
has "$r" "remove: [X-Auth-Request-Email," "gateway: the user's headers aren't cleared"
r="$(doc "$(render "${media[@]}" -f "$CHART/ci/gateway-values.yaml" --set 'ingress.media.gateway.parentRefs[0].name=outside' \
  --set ingress.media.gateway.timeouts.request=0s)" HTTPRoute "$route")"
has "$r" '- {"name":"outside"}' "gateway: its own Gateway"
has "$r" 'timeouts: {"request":"0s"}' "gateway: its own timeouts"

# A route apart from the app's: another controller, or the app's elsewhere
# (a tunnel), with no Ingress of its own.
mixed="$(render "${media[@]}" --set ingress.media.controller=traefik)"
has "$(doc "$mixed" Ingress "$route")" "strip-user@kubernetescrd" "its own controller"
has "$(doc "$mixed" Ingress p-palantarr)" "nginx.ingress.kubernetes.io/auth-url" "the app's controller, beside the media address's"
has "$(render "${media[@]}" --set auth.enabled=false --set ingress.enabled=false)" "name: $route" "the app's Ingress off, and the media address's with it"

# The rule: as set, and nothing of what isn't (an admin's to set then).
s="$(doc "$(render "${media[@]}" --set 'ingress.media.certificates={AA:BB,CC:DD}' --set ingress.media.fromMb=50 \
  --set ingress.media.types.film=media --set ingress.media.types.book=app --set ingress.media.outOfReach=app)" Deployment p-palantarr-server)"
has "$s" '{ name: PALANTARR_MEDIA_CERT_SHA256, value: "AA:BB,CC:DD" }' "the certificates"
has "$s" '{ name: PALANTARR_MEDIA_FROM_MB, value: "50" }' "the size"
has "$s" '{ name: PALANTARR_MEDIA_TYPES, value: "book=app,film=media" }' "the media types"
has "$s" '{ name: PALANTARR_MEDIA_OUT_OF_REACH, value: "app" }' "out of reach"
has "$(render "${media[@]}" --set ingress.media.fromMb=0)" '{ name: PALANTARR_MEDIA_FROM_MB, value: "0" }' "a size of 0 is one set"
for unset in CERT_SHA256 FROM_MB TYPES OUT_OF_REACH; do
  lacks "$(render "${media[@]}")" "PALANTARR_MEDIA_$unset" "unset, PALANTARR_MEDIA_$unset renders"
done

# Its certificate's fingerprint, from the Secret it's served from: the
# certificate alone, never its key; not where the fingerprints are given.
tls=(--set 'ingress.media.tls[0].hosts[0]=media.example.com' --set 'ingress.media.tls[0].secretName=media-tls')
s="$(doc "$(render "${media[@]}" "${tls[@]}")" Deployment p-palantarr-server)"
has "$s" '{ name: PALANTARR_MEDIA_CERT_FILE, value: /run/palantarr-media/tls.crt }' "the server isn't given its certificate"
has "$s" 'secretName: media-tls, optional: true, items: [{ key: tls.crt, path: tls.crt }]' "its certificate alone isn't what's mounted"
lacks "$s" "tls.key" "the server is given the certificate's key"
lacks "$(render "${media[@]}" "${tls[@]}" --set 'ingress.media.certificates={AA}')" "PALANTARR_MEDIA_CERT_FILE" "a file beside the fingerprints given"
lacks "$(render "${media[@]}")" "PALANTARR_MEDIA_CERT_FILE" "no certificate named, yet one is mounted"

# Refused: the app's own address (the web pod would refuse the app there),
# and an unknown controller.
for bad in ingress.media.host=palantarr.localhost ingress.media.controller=haproxy; do
  if render "${media[@]}" --set "$bad" >/dev/null 2>&1; then echo "FAIL rendered with $bad"; fail=1; fi
done

[ "$fail" = 0 ] && echo "ok   the media address has a route of its own, for grants alone"
exit "$fail"
}
