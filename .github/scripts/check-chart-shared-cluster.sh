#!/usr/bin/env bash
# The chart on a cluster that brings its own login, media volume, registry
# and GitOps (deploy/helm/palantarr/ci/shared-cluster-values.yaml): it fits
# in beside them rather than over them.
{
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
. "$HERE/.github/scripts/lib/rendered.sh"
CHART="$HERE/deploy/helm/palantarr"
fail=0

out="$(helm template p "$CHART" -n media -f "$CHART/ci/shared-cluster-values.yaml")" || { echo "FAIL rendering"; exit 1; }

main="$(doc "$out" Ingress p-palantarr)"
has "$main" 'router.middlewares: "media-p-palantarr-strip-user@kubernetescrd,oauth2-proxy-dex-users@kubernetescrd"' \
  "the cluster's login isn't chained after the chart's header strip"
has "$main" 'dashboard.example.com/enabled: "true"' "the Ingress's own annotations are lost"
public="$(doc "$out" Ingress p-palantarr-public)"
has "$public" 'router.middlewares: "media-p-palantarr-strip-user@kubernetescrd"' "the public routes aren't stripped"
lacks "$public" 'oauth2-proxy-dex-users' "the public routes ask the login"
[ -z "$(doc "$out" Deployment p-palantarr-oauth2-proxy)" ] || { echo "FAIL the chart runs a login of its own beside the cluster's"; fail=1; }
has "$(doc "$out" Deployment p-palantarr-server | grep -A1 PALANTARR_REQUIRE_AUTH)" 'value: "true"' "the server takes requests without a user"

deny="$(doc "$out" NetworkPolicy p-palantarr-default-deny)"
has "$deny" 'app.kubernetes.io/instance: p' "the default deny isn't the release's own"
lacks "$deny" 'podSelector: {}' "the default deny cuts off the namespace's other apps"

# Traefik's pods, and no others. The selectors given are the selectors used: a
# default's label left beside them matches no pod, and every signed-in page hangs.
web="$(doc "$out" NetworkPolicy p-palantarr-web)"
has "$web" 'from: [{"namespaceSelector":{"matchExpressions":[{"key":"kubernetes.io/metadata.name","operator":"In","values":["kube-system","traefik"]}]},"podSelector":{"matchLabels":{"app.kubernetes.io/name":"traefik"}}}]' \
  "the web app isn't open to the ingress controller named, and it alone"
own="$(helm template p "$CHART" --set-json 'networkPolicy.ingressPodSelector={"matchLabels":{"app":"own"}}')" || { echo "FAIL rendering a selector"; exit 1; }
own="$(doc "$own" NetworkPolicy p-palantarr-web)"
has "$own" '"podSelector":{"matchLabels":{"app":"own"}}' "a selector given keeps the default's labels"
has "$own" '"kubernetes.io/metadata.name":"ingress-nginx"' "a selector not given loses its default"

movies="$(doc "$out" Deployment p-palantarr-plugin-palantarr-movies)"
has "$movies" 'claimName: media' "a media plugin has no media volume"
has "$movies" 'mountPath: "/data"' "the media volume isn't where the other apps have it"
has "$movies" 'runAsUser: 1000' "media files aren't written as the other apps' user"
has "$movies" 'runAsGroup: 1000' "media files aren't written as the other apps' group"
has "$movies" 'value: /data/media/movies' "a plugin's environment is lost"
lacks "$(doc "$out" Deployment p-palantarr-plugin-registry)" 'claimName: media' "a plugin not named for it gets the media volume"

# A plugin's key from a Secret the cluster holds already, beside a plain value.
keyed="$(helm template p "$CHART" -n media -f "$CHART/ci/shared-cluster-values.yaml" --set-json \
  'plugins.env.registry={"PALANTARR_A_KEY":{"valueFrom":{"secretKeyRef":{"name":"apps","key":"a"}}},"PALANTARR_A_URL":"http://a.example"}')" \
  || { echo "FAIL rendering a key from a Secret"; exit 1; }
keyed="$(doc "$keyed" Deployment p-palantarr-plugin-registry | tr -d '"' | tr -s ' \n' ' ')"
has "$keyed" 'name: PALANTARR_A_KEY valueFrom: secretKeyRef: key: a name: apps' "a plugin's environment can't come from a Secret"
has "$keyed" 'name: PALANTARR_A_URL value: http://a.example' "a plain value beside one from a Secret is lost"

# Hosted in-process, the plugins write the media volume as the server.
hosted="$(helm template p "$CHART" -n media -f "$CHART/ci/shared-cluster-values.yaml" --set global.pluginMode=in-process)" \
  || { echo "FAIL rendering in-process"; exit 1; }
server="$(doc "$hosted" Deployment p-palantarr-server)"
has "$server" 'claimName: media' "the in-process server has no media volume"
has "$server" 'runAsUser: 1000' "the in-process server's media files aren't the other apps' user"
has "$server" 'runAsGroup: 1000' "the in-process server's media files aren't the other apps' group"
has "$server" 'fsGroup: 1000' "the in-process server's volumes aren't the other apps' group"

# palantarr's own login at a provider on the LAN, its certificate by an
# authority of the cluster's own.
lan="$(helm template p "$CHART" -n media --set auth.enabled=true --set auth.oidc.issuerUrl=https://dex.example/dex --set auth.oidc.existingSecret=dex-client \
  --set 'server.admins={admin@example.com}' \
  --set auth.oidc.caConfigMap=lab-ca --set 'auth.oauth2Proxy.trustedProxies={10.244.0.0/16}' \
  --set 'networkPolicy.upstreams[0].ipBlock.cidr=192.168.1.20/32')" || { echo "FAIL rendering a provider on the LAN"; exit 1; }
login="$(doc "$lan" Deployment p-palantarr-oauth2-proxy)"
has "$login" 'name: lab-ca' "the provider's authority isn't mounted in the login"
has "$login" 'mountPath: /etc/oauth2-proxy/ca' "the provider's authority isn't where the login reads it"
has "$(doc "$lan" ConfigMap p-palantarr-oauth2-proxy)" '"caFiles":["/etc/oauth2-proxy/ca/ca.crt"]' "the login doesn't trust the provider's authority"
has "$(doc "$lan" NetworkPolicy p-palantarr-oauth2-proxy)" '192.168.1.20/32' "the login can't reach a provider on the LAN"
public="$(helm template p "$CHART" -n media --set auth.enabled=true --set auth.oidc.issuerUrl=https://dex.example/dex --set auth.oidc.existingSecret=dex-client \
  --set 'server.admins={admin@example.com}' \
  --set 'auth.oauth2Proxy.trustedProxies={10.244.0.0/16}')" || { echo "FAIL rendering a public provider"; exit 1; }
lacks "$public" 'caFiles' "a public provider's authority is asked for"
lacks "$public" '/etc/oauth2-proxy/ca' "a public provider's authority is mounted"

pods=0
while IFS= read -r -d $'\x1e' d; do
  grep -qE '^kind: (Deployment|Job)$' <<<"$d" || continue
  pods=$((pods + 1))
  grep -q -- '- name: ghcr-pull' <<<"$d" || { echo "FAIL $(sed -n 's/^  name: //p' <<<"$d" | head -1) has no pull secret"; fail=1; }
done < <(docs "$out")
[ "$pods" -gt 3 ] || { echo "FAIL only $pods pods rendered"; fail=1; }

pvc="$(doc "$out" PersistentVolumeClaim p-palantarr-server-data)"
has "$pvc" 'argocd.argoproj.io/sync-options: Prune=false,Delete=false' "the database's claim loses its annotations"
has "$pvc" 'backup.example.com/enabled: "true"' "the database's claim loses its labels"
has "$pvc" 'helm.sh/resource-policy: keep' "the database's claim isn't kept on uninstall"

plugin="$(helm template m "$HERE/deploy/helm/palantarr-plugin" -f "$HERE/plugins/palantarr-movies/values.yaml" \
  --set serverUrl=http://p-palantarr-server:8081 --set 'image.pullSecrets[0]=ghcr-pull' \
  --set mediaStorage.enabled=true --set mediaStorage.existingClaim=media --set mediaStorage.mountPath=/data \
  --set 'mediaStorage.more[0].existingClaim=other-machine' --set 'mediaStorage.more[0].mountPath=/data/library/games' \
  --set mediaStorage.runAsUser=1000 --set mediaStorage.runAsGroup=1000)" || { echo "FAIL rendering the plugin chart"; exit 1; }
has "$plugin" '- name: ghcr-pull' "the plugin chart has no pull secret"
has "$plugin" 'claimName: other-machine' "the plugin chart mounts no more volumes than the media one"
has "$plugin" 'mountPath: "/data/library/games"' "the plugin chart's other volume isn't at its path"
has "$plugin" 'runAsUser: 1000' "the plugin chart's media files aren't the other apps' user"

[ "$fail" = 0 ] && echo "ok   the chart fits a cluster with its own login, media volume, registry and GitOps"
exit "$fail"
}
