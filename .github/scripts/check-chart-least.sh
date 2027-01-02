#!/usr/bin/env bash
# The chart asks only for what it can't know: what follows from a value
# given isn't asked for again, and each can be set over.
{
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
. "$HERE/.github/scripts/lib/rendered.sh"
CHART="$HERE/deploy/helm/palantarr"
fail=0
render() { helm template p "$CHART" --set ingress.enabled=true --set ingress.host=palantarr.example.com "$@"; }
from() { doc "$1" NetworkPolicy p-palantarr-web | grep "from:"; }

# The controller, by the class that names it; who reaches the app, by it.
t="$(render --set ingress.className=traefik)"
has "$t" "router.middlewares:" "class traefik: not wired for Traefik"
has "$(from "$t")" '"app.kubernetes.io/name":"traefik"' "Traefik can't reach the app"
has "$(from "$t")" '"values":["kube-system","traefik"]' "Traefik's namespace"
n="$(render --set ingress.className=nginx)"
has "$(from "$n")" '"kubernetes.io/metadata.name":"ingress-nginx"' "nginx can't reach the app"
lacks "$n" "traefik.io" "class nginx: wired for Traefik"
has "$(render --set ingress.className=internal)" "nginx" "a class of another name: nginx"
has "$(render --set ingress.className=traefik --set ingress.controller=nginx --set 'server.admins={a@example.com}' \
  --set auth.external.nginxAuthUrl=http://login)" "nginx.ingress.kubernetes.io/auth-url" "the controller named isn't the one used"
g="$(render --set ingress.controller=gateway --set-json 'ingress.gateway.parentRefs=[{"name":"public","namespace":"edge"}]')"
has "$(from "$g")" '"gateway.networking.k8s.io/gateway-name":"public"' "the Gateway's proxies can't reach the app"
has "$(from "$g")" '"kubernetes.io/metadata.name":"edge"' "the Gateway's namespace"
own="$(from "$(render --set ingress.className=traefik --set-json 'networkPolicy.ingressNamespaceSelector={"matchLabels":{"own":"ns"}}')")"
has "$own" '"namespaceSelector":{"matchLabels":{"own":"ns"}}' "the namespace set over"
# Large media by another controller than the app's.
both="$(from "$(render --set ingress.className=nginx --set ingress.media.host=media.example.com --set ingress.media.className=traefik)")"
has "$both" "ingress-nginx" "the app's controller, beside the media address's"
has "$both" '"traefik"' "the media address's controller can't reach it"

# The login's proxy trusts private addresses: only the controller's pods
# reach it. With no policies to say so, it's asked.
login=(--set ingress.className=nginx --set 'server.admins={a@example.com}' --set auth.enabled=true --set auth.dex.enabled=true)
has "$(render "${login[@]}")" "--trusted-proxy-ip=10.0.0.0/8" "the login's proxy trusts no private address"
if refused="$(render "${login[@]}" --set networkPolicy.enabled=false 2>&1)"; then
  echo "FAIL no policies, and the login's proxy trusts every private address"; fail=1
else has "$refused" "auth.oauth2Proxy.trustedProxies" "what to set"; fi

# Every key is made once, by the bootstrap Job, rendered without a cluster
# (Argo CD) as with one: no Secret in the chart, and the Job gets out.
l="$(render "${login[@]}")"
[ -z "$(docs "$l" | tr -d '\036' | grep '^kind: Secret$')" ] || { echo "FAIL a Secret rendered, its keys made again each time"; fail=1; }
j="$(doc "$l" Job p-palantarr-secret-bootstrap)"
for s in server.json auth.json login.json token-key.json; do has "$j" "$s" "the Job doesn't make $s"; done
e="$(doc "$l" NetworkPolicy p-palantarr-secret-bootstrap)"
has "$e" "port: 6443" "rendered without a cluster, the Job can't reach its API"
has "$e" 'cidr: "10.0.0.0/8"' "the API's address, among private ones"
lacks "$(doc "$(render --set server.kubernetesInstaller.enabled=true)" NetworkPolicy p-palantarr-server)" 'cidr: "10.0.0.0/8"' "the server's way out is widened"

[ "$fail" = 0 ] && echo "ok   the chart asks for what it can't know, and no more"
exit "$fail"
}
