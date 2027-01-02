#!/usr/bin/env bash
# Each plugin pod reads its own token, derived for its id, and none the key
# they're derived from: the chart's pods from the Secret the bootstrap Job
# derives them into, the installer's from a Secret of their own, and a
# plugin chart's from the Secret or value it's given. The server is told
# which plugins the deployment runs, so they start on.
# The repository's charts, or those given (packaged: [app chart] [plugin chart]).
{
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
. "$HERE/.github/scripts/lib/rendered.sh"
APP="${1:-$HERE/deploy/helm/palantarr}"
PLUGIN="${2:-$HERE/deploy/helm/palantarr-plugin}"
fail=0

out="$(helm template p "$APP" --set 'plugins.external={films-4k}')" || { echo "FAIL rendering"; exit 1; }
ids="registry,library,calendar,search,films-4k"

registry="$(doc "$out" Deployment p-palantarr-plugin-registry)"
has "$(env "$registry" PALANTARR_PLUGIN_TOKEN)" 'name: p-palantarr-plugin-tokens' "a plugin pod doesn't read the derived tokens"
has "$(env "$registry" PALANTARR_PLUGIN_TOKEN)" 'key: registry' "a plugin pod reads another id's token"
while IFS= read -r -d $'\x1e' d; do
  grep -q 'app.kubernetes.io/component: plugin' <<<"$d" || continue
  lacks "$d" 'p-palantarr-plugin-token-key' "a plugin pod reads the token key"
done < <(docs "$out")

server="$(doc "$out" Deployment p-palantarr-server)"
has "$(env "$server" PALANTARR_PLUGIN_TOKEN_KEY)" 'name: p-palantarr-plugin-token-key' "the server doesn't read the token key"
has "$(env "$server" PALANTARR_DEPLOYED_PLUGINS)" "value: \"$ids\"" "the server isn't told the plugins the deployment runs"

# It expects each to register (the Doctor says when one doesn't): however
# plugins run, every one named is a pod of the release or in plugins.external.
for mode in global.pluginMode=distributed global.pluginMode=in-process server.kubernetesInstaller.enabled=true; do
  each="$(helm template p "$APP" --set "$mode" --set 'plugins.external={films-4k}')" || { echo "FAIL rendering $mode"; exit 1; }
  told="$(env "$(doc "$each" Deployment p-palantarr-server)" PALANTARR_DEPLOYED_PLUGINS | sed -n 's/.*value: "\(.*\)".*/\1/p')"
  has ",$told," ",films-4k," "$mode: the server isn't told of a plugin with a chart of its own"
  for id in ${told//,/ }; do
    [ "$id" = films-4k ] || has "$(doc "$each" Deployment "p-palantarr-plugin-$id")" 'kind: Deployment' "$mode: the server expects $id, which the release doesn't run"
  done
done

job="$(doc "$out" Job p-palantarr-secret-bootstrap)"
has "$job" 'plugin-token' "the bootstrap Job derives no tokens"
has "$(env "$job" PALANTARR_DEPLOYED_PLUGINS)" "value: \"$ids\"" "the Job derives other plugins' tokens than the deployment runs"
has "$job" '- films-4k</work/tokens/films-4k/plugin-token' "a plugin with a chart of its own gets no token"
lacks "$job" '/bin/sh' "the bootstrap Job runs a shell, which kubectl's image hasn't"
has "$(doc "$out" NetworkPolicy p-palantarr-secret-bootstrap)" 'helm.sh/hook: pre-install,pre-upgrade'   "the bootstrap's network policy comes after its Job: an upgrade's default deny cuts it off"
has "$job" 'p-palantarr-plugin-tokens' "the Job writes no tokens Secret"

# The bootstrap's account reads and changes only the Secrets it makes (RBAC
# can't name one that's still to be created).
boot="$(helm template p "$APP" -f "$APP/ci/minikube-values.yaml" --set 'plugins.external={films-4k}')" \
  || { echo "FAIL rendering the bootstrap"; exit 1; }
role="$(doc "$boot" Role p-palantarr-secret-bootstrap)"
has "$role" 'resourceNames: ["p-palantarr-plugin-token-key","p-palantarr-plugin-tokens","p-palantarr-login","p-palantarr-server","p-palantarr-auth"]' \
  "the bootstrap's account isn't held to the Secrets it makes"
while IFS= read -r -d $'\x1e' rule; do
  grep -qE '"(get|patch|update|delete|list|watch)"|"\*"' <<<"$rule" && ! grep -q 'resourceNames:' <<<"$rule" \
    && { echo "FAIL the bootstrap's account reads or changes every Secret"; fail=1; }
done < <(awk 'BEGIN{RS="\n  - apiGroups"} NR > 1 {printf "%s\x1e", $0}' <<<"${role#*rules:}")

installer="$(helm template p "$APP" --set server.kubernetesInstaller.enabled=true)"
pod="$(doc "$installer" ConfigMap p-palantarr-plugin-pod)"
has "$pod" '\"kind\":\"Secret\"' "the installer makes no token Secret"
has "$pod" '\"plugin-token\":\"__TOKEN__\"' "the installer's Secret holds no derived token"
has "$pod" '\"secretKeyRef\":{\"key\":\"plugin-token\",\"name\":\"__NAME__\"' "the installer's pod doesn't read its own Secret"
lacks "$pod" 'plugin-token-key' "the installer's pod reads the token key"

given="$(helm template films "$PLUGIN" --set serverUrl=http://palantarr-server:8081 --set image.repository=x \
  --set pluginToken.existingSecret=p-palantarr-plugin-tokens --set pluginToken.key=films-4k)"
has "$(env "$given" PALANTARR_PLUGIN_TOKEN)" 'name: p-palantarr-plugin-tokens' "a plugin chart doesn't read the Secret it's given"
has "$(env "$given" PALANTARR_PLUGIN_TOKEN)" 'key: films-4k' "a plugin chart reads another key"
valued="$(helm template films "$PLUGIN" --set serverUrl=http://palantarr-server:8081 --set image.repository=x --set pluginToken.value=films-4k.abc)"
has "$(doc "$valued" Secret films-token)" 'plugin-token: ZmlsbXMtNGsuYWJj' "a plugin chart's token value isn't kept in a Secret"
has "$(env "$valued" PALANTARR_PLUGIN_TOKEN)" 'name: films-token' "a plugin chart doesn't read its token value's Secret"

[ "$fail" = 0 ] && echo "ok   each plugin pod reads its own token, none the key, and the server knows the deployment's plugins"
exit "$fail"
}
