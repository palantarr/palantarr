#!/usr/bin/env bash
# Every pod the charts make runs under the runtime's default seccomp profile,
# on read-only root filesystems, and without a service-account token unless
# it uses the Kubernetes API (it names a service account); each pod's DNS
# goes to the cluster's DNS only; and a plugin's log filter is a value. Renders
# both charts in their modes and checks: the repository's, or those given
# (packaged: [app chart] [plugin chart]).
{
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
. "$HERE/.github/scripts/lib/rendered.sh"
APP="${1:-$HERE/deploy/helm/palantarr}"
PLUGIN="${2:-$HERE/deploy/helm/palantarr-plugin}"
fail=0

# Whether each of a NetworkPolicy's egress rules on port 53 names where to.
dns() { # the policy
  printf '%s\n' "${1#*egress:}" | awk 'BEGIN{RS="\n    - "} /port"?: *53[^0-9]/ && !/to:/ {bad=1} END{exit bad}'
}

check() { # rendered manifests, what they are
  local doc kind name
  while IFS= read -r -d $'\x1e' doc; do
    kind="$(sed -n 's/^kind: //p' <<<"$doc" | head -1)"
    name="$(sed -n 's/^  name: //p' <<<"$doc" | head -1)"
    if [ "$kind" = NetworkPolicy ]; then
      dns "$doc" || { echo "FAIL $2: NetworkPolicy $name lets DNS out to anywhere"; fail=1; }
      continue
    fi
    case "$kind" in Deployment|Job|StatefulSet|DaemonSet) ;; *) continue ;; esac
    [ "$(grep -cE '^ +image: ' <<<"$doc")" = "$(grep -c 'readOnlyRootFilesystem: true' <<<"$doc")" ] \
      || { echo "FAIL $2: $kind $name has a container with a writable root filesystem"; fail=1; }
    grep -qE 'seccompProfile: *(\{ *type: *RuntimeDefault *\}|$)' <<<"$doc" && grep -qE 'RuntimeDefault' <<<"$doc" \
      || { echo "FAIL $2: $kind $name has no RuntimeDefault seccomp profile"; fail=1; }
    if ! grep -q 'serviceAccountName:' <<<"$doc"; then
      grep -q 'automountServiceAccountToken: false' <<<"$doc" \
        || { echo "FAIL $2: $kind $name mounts a service-account token it doesn't use"; fail=1; }
    fi
  done < <(docs "$1")
}

check "$(helm template p "$APP" -f "$HERE/deploy/helm/palantarr/ci/minikube-values.yaml")" "palantarr (local stack)"
check "$(helm template p "$APP" --set global.pluginMode=in-process)" "palantarr (in-process)"
check "$(helm template p "$APP" --set server.kubernetesInstaller.enabled=true)" "palantarr (installer)"
check "$(helm template p "$PLUGIN" -f "$HERE/plugins/demo-books/values.yaml" --set serverUrl=http://palantarr-server:8081)" "palantarr-plugin"

# Each plugin that writes in folders of its own, or needs more memory than
# most, has them from the chart that runs them all too.
every="$(helm template p "$APP" --set "server.defaultPlugins={$(cd "$HERE/plugins" && grep -lE '^(runs|resources):' */values.yaml | cut -d/ -f1 | paste -sd,)}")"
for values in "$HERE"/plugins/*/values.yaml; do
  grep -qE '^(runs|resources):' "$values" || continue
  id="$(basename "$(dirname "$values")")"
  pod="$(sed -n "/^kind: Deployment$/,/^---$/p" <<<"$every" | awk -v RS='---\n' -v n="name: p-palantarr-plugin-$id\n" 'index($0, n)')"
  for want in $(sed -nE 's/^ *- \{ path: ([^,]+),.*/mountPath:\1/p; s/^ *limits: \{ memory: ([^ ]+) \}.*/memory:\1/p' "$values"); do
    tr -d ' "' <<<"$pod" | grep -qF "$want" || { echo "FAIL palantarr runs $id without its $want"; fail=1; }
  done
done

# What a plugin running programs may ask for: off unless asked, and with it
# all the pod is as closed as ever (the checks above).
plugin() { helm template p "$PLUGIN" -f "$HERE/plugins/demo-books/values.yaml" --set serverUrl=http://palantarr-server:8081 "$@"; }
runs="$(plugin --set runs.sharedMemory=1Gi --set 'runs.writable[0].path=/tmp' --set 'runs.writable[0].sizeLimit=2Gi' \
  --set runs.programs.existingClaim=programs --set runs.programs.readOnly=true --set runs.saves.existingClaim=saves \
  --set runs.runtimeClassName=gpu --set 'runs.supplementalGroups={44,105}' --set 'resources.limits.example\.com/gpu=1')"
check "$runs" "palantarr-plugin (runs programs)"
off="$(plugin)"
for want in 'medium: Memory
            sizeLimit: 1Gi
          name: shared-memory' 'mountPath: "/dev/shm"' \
  'sizeLimit: 2Gi
          name: writable-0' 'mountPath: "/tmp"' 'claimName: programs' 'mountPath: "/programs"
              readOnly: true' 'claimName: saves' 'mountPath: "/saves"
              readOnly: false' 'runtimeClassName: gpu' 'supplementalGroups: [44,105]' 'fsGroup: 65532' 'example.com/gpu: 1'; do
  [[ "$runs" == *"$want"* ]] || { echo "FAIL a plugin that runs programs has no $want"; fail=1; }
  [[ "$off" == *"$want"* ]] && { echo "FAIL a plugin that asks for nothing has $want"; fail=1; }
done
[[ "$off" == *olumes:* ]] && { echo "FAIL a plugin that asks for nothing has a volume"; fail=1; }
plugin --set 'runs.writable[0].path=/tmp' >/dev/null 2>&1 && { echo "FAIL a writable folder without a limit renders"; fail=1; }

logs() { # rendered plugin pods, what they are
  printf '%s\n' "$1" | grep -A1 -- '- name: RUST_LOG' | grep -qF 'value: "palantarr=debug"' \
    || { echo "FAIL $2: the log level isn't the plugin's RUST_LOG"; fail=1; }
}
logs "$(helm template p "$PLUGIN" -f "$HERE/plugins/demo-books/values.yaml" --set serverUrl=http://palantarr-server:8081 \
  --set logLevel=palantarr=debug)" "palantarr-plugin's logLevel"
logs "$(helm template p "$APP" --set plugins.logLevel=palantarr=debug -s templates/plugins.yaml)" \
  "palantarr's plugins.logLevel"

[ "$fail" = 0 ] && echo "ok   every pod: RuntimeDefault seccomp, read-only root, no unused service-account token, DNS to the cluster's; plugins' log level"
exit "$fail"
}
