#!/usr/bin/env bash
# palantarr's dev CLI: run the real stack (the images and Helm charts that ship)
# on a local minikube.
#
#   ./palantarr.sh build [target..] build every image (or bake targets), for docker compose
#   ./palantarr.sh up               build images -> minikube -> helm install -> open the UI
#   ./palantarr.sh start            resume the stopped minikube cluster and reopen the port-forward
#   ./palantarr.sh reload <name..>  rebuild, load and roll out one or more images (server, web, <plugin>)
#   ./palantarr.sh deploy [commit]  `up` from a commit (HEAD), in turn: what the post-commit hook runs
#   ./palantarr.sh verify [--media] [--gateway]
#                                   the same in a throwaway namespace, assert it over HTTP and in a browser, remove it
#                                   (its media kept on the node between runs; --media starts from none;
#                                   --gateway routes it through a Gateway API implementation, Envoy Gateway)
#   ./palantarr.sh e2e [args..]     the browser specs (tests/e2e) against the running stack
#   ./palantarr.sh screenshots      capture the docs' screenshots against the static demo
#   ./palantarr.sh demo [args..]    build what the static demo opens, and its browser specs against it
#   ./palantarr.sh down [--clean]   uninstall (--clean also stops minikube)
#   ./palantarr.sh status           what's running
#   ./palantarr.sh android          build the Android app (an APK), in a container (--release: as shipped, for a phone)
#   ./palantarr.sh android-run      run it on an emulator (ANDROID_HOME's) as the server, check /healthz
#   ./palantarr.sh android-e2e [args..]
#                                   the app's journeys on an emulator, a throwaway server beside it (--guide: the guides' pictures)
#   ./palantarr.sh windows-e2e [args..]
#                                   the same in the app's own window, on Windows
#   ./palantarr.sh second-device [--keep] [--pictures]
#                                   a server and a device from nothing, games and saves kept on both, through a restart, an outage and an update
#   ./palantarr.sh films-and-tv [--keep] [--pictures]
#                                   films and TV from nothing: requested, approved, fetched, imported, on a media server and played, through restarts and outages
#   ./palantarr.sh own-managers [--keep] [--pictures]
#                                   palantarr added beside the managers, downloader and media server someone has already
#   ./palantarr.sh family-reading [--keep] [--pictures]
#                                   a family's books and comics, read on a phone, online and away
#                                   (each of these four: --pictures takes the plugin listings' pictures, and stops)
#   ./palantarr.sh media-address [--keep]
#                                   large media by an address of its own, its certificate self-signed: in browsers and on a device
#   ./palantarr.sh listings [--keep] [<folder>...]
#                                   the listings' pictures of the plugins no scenario or the demo shows (or of those named)
#   ./palantarr.sh linux            build the Linux app (an AppImage), in a container, and check it starts
#   ./palantarr.sh apps [file..]    gather the app files built (and those given: Windows', a Mac's) to offer at /get/
#   ./palantarr.sh sweep            clear target/ once it's past PALANTARR_TARGET_MAX_GB
#   ./palantarr.sh check [job..]    CI's checks, as CI runs them (.github/scripts/ci.sh)
#   ./palantarr.sh check --changed [<base>]
#                                   those a change since <base> (origin/main) can affect, for the crates it can
#
# `up` installs the core chart and every plugin but the demo ones (they're
# the Pages demo's, and verify's), and runs real public-domain media through
# the whole loop: deploy/dev/media.json's titles requested, fetched, imported
# and listed, on a media volume kept across `up`s. A plugin's settings are given as its own
# variables (PALANTARR_<PLUGIN>_<SETTING>, the ones its values.yaml lists),
# from the environment or else the checkout's .env: a plugin given any is
# released on its own with them, its secrets in a Secret of its own.
#
# Everything goes to a minikube profile of its own (`palantarr`), addressed by
# its kube context on every call: this script never touches whatever cluster
# your current context points at.
#
# Linux, macOS, Git Bash on Windows. Overrides: PALANTARR_PROFILE,
# PALANTARR_NAMESPACE, PALANTARR_HOST, PALANTARR_HTTP_PORT, PALANTARR_MINIKUBE_CPUS,
# PALANTARR_MINIKUBE_MEMORY, PALANTARR_MINIKUBE_CNI, PALANTARR_INGRESS.
#
# Images built already (CI's, for its commit) instead of this checkout's:
#   PALANTARR_IMAGES_FROM=ghcr.io/palantarr/images PALANTARR_IMAGES_TAG=sha-abc1234 ./palantarr.sh verify
# Packaged charts instead of this checkout's:
#   PALANTARR_CHART=dist/palantarr-1.2.0.tgz PALANTARR_PLUGIN_CHART=dist/palantarr-plugin-1.2.0.tgz
#
# The ingress controller is minikube's nginx; PALANTARR_INGRESS=traefik runs
# Traefik instead, and the chart wires the login for it. On a profile of its
# own, so it doesn't replace a running stack's:
#
#   PALANTARR_PROFILE=palantarr-traefik PALANTARR_INGRESS=traefik ./palantarr.sh verify
#
# The profile runs Calico, so the NetworkPolicies are enforced and verify
# checks them (minikube's default network plugin ignores them).
#
# `verify --gateway` routes verify's stack through Gateway API instead
# (the chart's ingress.controller=gateway, ci/gateway-values.yaml): Envoy
# Gateway, installed beside the ingress controller for the run, its
# Gateway forwarded to 127.0.0.1:8090 (PALANTARR_HTTP_PORT), so it runs
# beside a stack on 80.
#
# All of it is within braces, ended by an exit: bash reads the whole before it
# runs any, and nothing after, so an edit or a commit meanwhile changes no run.
{
set -euo pipefail

# The checkout. A deploy runs a copy of the committed script from elsewhere
# (see run_committed), so it's told where the checkout is.
HERE="${PALANTARR_HOME:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
# The settings given here: a commit's export has none of its own, and is told
# the checkout's (deploy).
ENV_FILE="${PALANTARR_ENV_FILE:-$HERE/.env}"
# The charts installed: this checkout's, or packaged ones (CI's release
# check installs the .tgz it then publishes).
CORE_CHART="${PALANTARR_CHART:-$HERE/deploy/helm/palantarr}"
PLUGIN_CHART="${PALANTARR_PLUGIN_CHART:-$HERE/deploy/helm/palantarr-plugin}"
VALUES="$HERE/deploy/helm/palantarr/ci/minikube-values.yaml"
PROFILE="${PALANTARR_PROFILE:-palantarr}"
NS="${PALANTARR_NAMESPACE:-palantarr}"
HOST="${PALANTARR_HOST:-palantarr.localhost}"
HTTP_PORT="${PALANTARR_HTTP_PORT:-80}"
MK_CPUS="${PALANTARR_MINIKUBE_CPUS:-4}"
# The stack and verify's copy of it, each with its LGTM stack, need more
# than 4 GiB at once: past that the node stalls and takes the API with it.
# Less where Docker has less (ensure_cluster): minikube refuses to ask for more.
cluster_memory() {
  local want="${PALANTARR_MINIKUBE_MEMORY:-}" has
  [ -z "$want" ] || { echo "$want"; return; }
  has="$(docker info -f '{{.MemTotal}}' 2>/dev/null || echo 0)"
  has=$((${has:-0} / 1048576 - 512))
  if [ "$has" -gt 0 ] && [ "$has" -lt 16384 ]; then echo "$has"; else echo 16384; fi
}
# Pods the node runs: the stack and verify's copy, a pod a plugin each, are
# past the kubelet's 110.
MK_PODS="${PALANTARR_MINIKUBE_PODS:-250}"
# A new profile's network plugin: Calico enforces the NetworkPolicies.
MK_CNI="${PALANTARR_MINIKUBE_CNI:-calico}"
# The ingress controller: nginx (minikube's addon) or traefik (its chart).
INGRESS="${PALANTARR_INGRESS:-nginx}"
TRAEFIK_CHART_VERSION=43.0.0
# verify --gateway's: Envoy Gateway's charts (its CRDs', with the Gateway
# API's experimental channel, and its own) and its image, by digest (its
# proxy's the chart pins by digest itself).
GATEWAY=0
ENVOY_GATEWAY_CHART_VERSION=1.10.1
ENVOY_GATEWAY_IMAGE=docker.io/envoyproxy/gateway:v1.10.1@sha256:2a44052a88f02ae07e693543b19f88a8b800e6487433b9ec63d3eefff05cf9fd
case "$INGRESS" in
  nginx) INGRESS_NS=ingress-nginx; INGRESS_SVC=ingress-nginx-controller ;;
  traefik) INGRESS_NS=traefik; INGRESS_SVC=traefik ;;
  *) echo "PALANTARR_INGRESS is '$INGRESS': nginx or traefik" >&2; exit 1 ;;
esac
OBSERVABILITY="${PALANTARR_OBSERVABILITY:-true}"
# The user's headers, as a login proxy sets them: what a client sends is removed.
USER_HEADERS="X-Auth-Request-Email, X-Auth-Request-Preferred-Username, X-Auth-Request-Picture, X-Auth-Request-User, X-Auth-Request-Groups, X-Auth-Request-Access-Token"
TAG=dev
# The core release's Secret of the plugins' own tokens, each under its id:
# a plugin released on its own is in its plugins.external.
TOKEN_SECRET=palantarr-plugin-tokens
# `up` runs every plugin, so the store, the Doctor and the docs show them
# all; verify runs the few it asserts (IMAGES).
EVERY_PLUGIN=0
# The plugins palantarr.sh installs with releases of their own (deploy adds
# those given settings, CONFIGURED): their values.yaml's `# devStack: released`.
mapfile -t RELEASED < <(bash "$HERE/.github/scripts/plugins.sh" released | tr -d '\r')
# The demo plugins verify asserts the stack through (`# devStack: demo`),
# released too. `up` runs none (they're the Pages demo's): it runs real
# media instead.
mapfile -t DEMOS < <(bash "$HERE/.github/scripts/plugins.sh" demos | tr -d '\r')
WITH_DEMOS=0
# The dev stack's real media: the plugins its loop runs, the settings it
# starts them with, and the titles requested (.github/scripts/lib/media.mjs).
MEDIA_SEED="$HERE/deploy/dev/media.json"
# The shared media volume (a claim the stack makes), and the plugins that
# work on it: their values.yaml says so.
MEDIA_CLAIM=palantarr-media
# verify's media, kept on the minikube node between its namespaces (a run
# fetches only what isn't there yet); empty for a volume of its own.
MEDIA_CACHE=
MEDIA_CACHE_PV=palantarr-verify-media
# The build (bake), the images it changed (build_and_load), and the chart's
# say of which build the server and web app are.
BUILD_STAMP=
BUILD_COMMIT=
CHANGED=()
STAMP_ARGS=()
mapfile -t MEDIA_VOLUME < <(grep -l '^# mediaStorage:' "$HERE"/plugins/*/values.yaml | awk -F/ '{ print $(NF - 1) }')
# What every deployment runs (the chart's), and the stack besides.
mapfile -t BASE < <(bash "$HERE/.github/scripts/plugins.sh" base | tr -d '\r')
STACK_PLUGINS=("${BASE[@]}" "${RELEASED[@]}")
# The settings given here: a plugin's own variables, the ones its
# values.yaml lists, from the environment or else the checkout's .env (its
# plugin variables only: the rest of .env is Compose's). One per line: the
# plugin, the variable, and `secret` (its values.yaml reads it from a Secret)
# or `value`.
given_settings() {
  local -A dotenv=()
  local plugin var kind
  if [ -f "$ENV_FILE" ]; then
    while read -r var kind; do dotenv[$var]="$kind"; done < <(sed -n -E \
      "s/^(PALANTARR_[A-Z0-9_]+)=[\"']?([^\"']*)[\"']?[[:space:]]*\$/\1 \2/p" "$ENV_FILE" | tr -d '\r')
  fi
  awk 'FNR == 1 { if (v != "") print p, v, k; v = ""; n = split(FILENAME, f, "/"); p = f[n - 1] }
    /name: PALANTARR_[A-Z0-9_]+/ { if (v != "") print p, v, k
      match($0, /PALANTARR_[A-Z0-9_]+/); v = substr($0, RSTART, RLENGTH); k = "value"; next }
    /valueFrom/ { k = "secret" }
    END { if (v != "") print p, v, k }' "$HERE"/plugins/*/values.yaml | awk '!seen[$2]++' |
    while read -r plugin var kind; do
      [ -n "${!var:-}${dotenv[$var]:-}" ] && echo "$plugin $var $kind"
    done
}
# A given setting's value: the environment's, else .env's.
setting() {
  [ -n "${!1:-}" ] && { printf '%s' "${!1}"; return; }
  sed -n -E "s/^$1=[\"']?([^\"']*)[\"']?[[:space:]]*\$/\1/p" "$ENV_FILE" | tr -d '\r' | tail -n 1
}
mapfile -t GIVEN < <(given_settings)
# The plugins given settings, released on their own with them.
mapfile -t CONFIGURED < <(printf '%s\n' ${GIVEN[@]+"${GIVEN[@]}"} | awk 'NF { print $1 }' | uniq)
# Plugins' images, by their ids: none for none (printf alone prints one
# without a name, as in a checkout with no settings given).
plugin_images() { [ $# = 0 ] || printf 'plugin-%s ' "$@"; }
IMAGES=(server web $(plugin_images "${STACK_PLUGINS[@]}" ${CONFIGURED[@]+"${CONFIGURED[@]}"}))
# One per profile: each cluster's ingress has its own forward. And one per
# port: a forward on another port isn't this one.
FORWARD_PIDFILE="${TMPDIR:-/tmp}/palantarr-ingress-forward-$PROFILE.pid"
[ "$HTTP_PORT" = 80 ] || FORWARD_PIDFILE="${TMPDIR:-/tmp}/palantarr-ingress-forward-$PROFILE-$HTTP_PORT.pid"
# What it said, a connection it lost too.
FORWARD_LOG="${FORWARD_PIDFILE%.pid}.log"
# One run at a time per profile: two would replace each other's pods and
# port-forwards mid-check. A directory, since mkdir is atomic everywhere
# (Git Bash has no flock); it holds the running script's pid.
LOCKDIR="${TMPDIR:-/tmp}/palantarr-$PROFILE.lock"

info() { printf '\033[36m-> %s\033[0m\n' "$*"; }
warn() { printf '\033[33m!  %s\033[0m\n' "$*" >&2; }
die()  { printf '\033[31mx  %s\033[0m\n' "$*" >&2; exit 1; }

# Takes the profile's lock if it's free (or its run has gone: killed,
# crashed), holding this run's pid; false if another run holds it. A run
# that already holds it for us (`deploy`, running `up`) passes it down in
# PALANTARR_LOCKED.
try_lock() {
  local holder
  [ "${PALANTARR_LOCKED:-}" = "$LOCKDIR" ] && return 0
  if ! mkdir "$LOCKDIR" 2>/dev/null; then
    holder="$(cat "$LOCKDIR/pid" 2>/dev/null || true)"
    # Already ours (a deploy that re-ran itself keeps its pid).
    [ "$holder" = "$$" ] && return 0
    if [ -n "$holder" ] && kill -0 "$holder" 2>/dev/null; then
      return 1
    fi
    rm -rf "$LOCKDIR"
    mkdir "$LOCKDIR" 2>/dev/null || return 1
  fi
  echo "$$" > "$LOCKDIR/pid"
  trap 'forwards_stop; rm -rf "$LOCKDIR"' EXIT
}

# Takes the profile's lock, or refuses if another run holds it.
lock() {
  try_lock || die "another ./palantarr.sh (pid $(cat "$LOCKDIR/pid" 2>/dev/null)) is using profile '$PROFILE': let it finish first"
}
k()    { kubectl --context "$PROFILE" -n "$NS" "$@"; }

# A port-forward for a check, in the background: kubectl itself, not a
# subshell running `k` (on Git Bash, killing that subshell left kubectl
# running, a forward and its shell for every check, for good). Its pid is in
# $!, and forwards_stop ends any left open when the script exits.
FORWARDS=()
forward_bg() {
  local log="$1"; shift
  kubectl --context "$PROFILE" -n "$NS" port-forward "$@" >"$log" 2>&1 &
  FORWARDS+=("$!")
}
forwards_stop() {
  local pid
  for pid in "${FORWARDS[@]}"; do kill "$pid" 2>/dev/null || true; done
  FORWARDS=()
}
trap forwards_stop EXIT
h()    { helm --kube-context "$PROFILE" -n "$NS" "$@"; }

require() {
  local missing=0 c
  for c in "$@"; do
    command -v "$c" >/dev/null 2>&1 || { warn "'$c' is not installed"; missing=1; }
  done
  [ "$missing" -eq 0 ] || die "install the tool(s) above (minikube, helm, kubectl, docker, curl) and re-run"
}

open_url() {
  case "$(uname -s)" in
    Darwin)               open "$1" >/dev/null 2>&1 || true ;;
    MINGW*|MSYS*|CYGWIN*) cmd //c start "" "$1" >/dev/null 2>&1 || true ;;
    *)                    xdg-open "$1" >/dev/null 2>&1 || true ;;
  esac
}

# Whether the cluster is up. On a full Docker disk it is, though minikube then
# exits as for a stopped one: said here, as what follows may fail to write.
cluster_running() {
  case "$(minikube -p "$PROFILE" status --format '{{.Host}} {{.APIServer}}' 2>/dev/null)" in
    "InsufficientStorage Running"*) warn "Docker's disk is full: builds and the stack's databases may fail (docker system df says with what)" ;;
    *" Running"*) ;;
    *) return 1 ;;
  esac
}

ensure_cluster() {
  local MK_MEMORY
  MK_MEMORY="$(cluster_memory)"
  if ! cluster_running; then
    info "starting minikube profile '$PROFILE' ($MK_CPUS CPU, $MK_MEMORY MB${MK_CNI:+, $MK_CNI})"
    # --keep-context: add the context, but leave your current one alone.
    minikube -p "$PROFILE" start --keep-context --cpus="$MK_CPUS" --memory="$MK_MEMORY" \
      --extra-config=kubelet.max-pods="$MK_PODS" ${MK_CNI:+--cni="$MK_CNI"}
  fi
  # minikube can't resize a cluster: say so when this one is smaller.
  local have
  have="$(docker inspect -f '{{.HostConfig.Memory}}' "$PROFILE" 2>/dev/null || echo 0)"
  if [ "${have:-0}" -gt 0 ] && [ "$((have / 1048576))" -lt "$MK_MEMORY" ]; then
    warn "minikube profile '$PROFILE' has $((have / 1048576)) MB, less than $MK_MEMORY: verify beside the stack may run it out of memory (recreate it: minikube -p $PROFILE delete, then up)"
  fi
  have="$(kubectl --context "$PROFILE" get nodes -o jsonpath='{.items[0].status.capacity.pods}' 2>/dev/null || echo 0)"
  if [ "${have:-0}" -gt 0 ] && [ "$have" -lt "$MK_PODS" ]; then
    warn "minikube profile '$PROFILE' runs $have pods, fewer than $MK_PODS: verify beside the stack won't fit (recreate it: minikube -p $PROFILE delete, then up)"
  fi
  if [ "$MK_CNI" = calico ] && ! kubectl --context "$PROFILE" -n kube-system get daemonset calico-node >/dev/null 2>&1; then
    warn "minikube profile '$PROFILE' has no Calico: the NetworkPolicies aren't enforced or checked (recreate it: minikube -p $PROFILE delete, then up)"
  fi
  if [ "$INGRESS" = traefik ]; then
    helm --kube-context "$PROFILE" upgrade --install traefik oci://ghcr.io/traefik/helm/traefik \
      --version "$TRAEFIK_CHART_VERSION" --namespace traefik --create-namespace \
      --set service.spec.type=ClusterIP --set ingressClass.isDefaultClass=false >/dev/null
    kubectl --context "$PROFILE" -n traefik rollout status deploy/traefik --timeout=180s >/dev/null
  else
    minikube -p "$PROFILE" addons enable ingress >/dev/null
    kubectl --context "$PROFILE" -n ingress-nginx rollout status deploy/ingress-nginx-controller --timeout=180s >/dev/null
  fi
  [ "$GATEWAY" = 0 ] || ensure_gateway
  kubectl --context "$PROFILE" create namespace "$NS" >/dev/null 2>&1 || true
}

# verify --gateway's Gateway API implementation, Envoy Gateway, in its own
# namespace, and the Gateway ci/gateway-values.yaml names (public, in
# gateway-system), its proxy in that namespace, sized down (gateway_remove
# takes them away after). Envoy Gateway
# has no HTTPRoute ExternalAuth filter: its login is a SecurityPolicy (see
# gateway_login), which runs before the route's filters, so the Gateway
# removes the user's headers before it, as it reads each request.
ensure_gateway() {
  info "installing Envoy Gateway $ENVOY_GATEWAY_CHART_VERSION (namespace envoy-gateway-system)"
  # The last run's, removed without waiting: let it finish going.
  local ns
  for ns in gateway-system envoy-gateway-system; do
    [ "$(kubectl --context "$PROFILE" get namespace "$ns" -o jsonpath='{.status.phase}' 2>/dev/null)" != Terminating ] \
      || kubectl --context "$PROFILE" wait --for=delete "namespace/$ns" --timeout=180s >/dev/null 2>&1 || true
  done
  # Its CRDs and the Gateway API's (the experimental channel), applied each
  # time: Helm never updates a chart's CRDs once installed.
  helm template envoy-gateway-crds oci://docker.io/envoyproxy/gateway-crds-helm --version "$ENVOY_GATEWAY_CHART_VERSION" \
    --set crds.gatewayAPI.enabled=true --set crds.gatewayAPI.channel=experimental --set crds.envoyGateway.enabled=true 2>/dev/null \
    | kubectl --context "$PROFILE" apply --server-side --force-conflicts -f - >/dev/null
  helm --kube-context "$PROFILE" upgrade --install envoy-gateway oci://docker.io/envoyproxy/gateway-helm --skip-crds \
    --version "$ENVOY_GATEWAY_CHART_VERSION" --namespace envoy-gateway-system --create-namespace --set crds.enabled=false \
    --set "global.images.envoyGateway.image=$ENVOY_GATEWAY_IMAGE" \
    --set config.envoyGateway.provider.kubernetes.deploy.type=GatewayNamespace --set topologyInjector.enabled=false \
    --set deployment.envoyGateway.resources.requests.cpu=10m --set deployment.envoyGateway.resources.requests.memory=64Mi \
    --wait --timeout 300s >/dev/null
  kubectl --context "$PROFILE" create namespace gateway-system >/dev/null 2>&1 || true
  kubectl --context "$PROFILE" apply -f - >/dev/null <<YAML
apiVersion: gateway.envoyproxy.io/v1alpha1
kind: EnvoyProxy
metadata: { name: palantarr, namespace: envoy-gateway-system }
spec:
  provider:
    type: Kubernetes
    kubernetes:
      envoyDeployment: { container: { resources: { requests: { cpu: 10m, memory: 32Mi } } } }
      envoyService: { type: ClusterIP }
---
apiVersion: gateway.networking.k8s.io/v1
kind: GatewayClass
metadata: { name: envoy-gateway }
spec:
  controllerName: gateway.envoyproxy.io/gatewayclass-controller
  parametersRef: { group: gateway.envoyproxy.io, kind: EnvoyProxy, name: palantarr, namespace: envoy-gateway-system }
---
apiVersion: gateway.networking.k8s.io/v1
kind: Gateway
metadata: { name: public, namespace: gateway-system }
spec:
  gatewayClassName: envoy-gateway
  listeners:
    - { name: http, protocol: HTTP, port: 80, allowedRoutes: { namespaces: { from: All } } }
---
apiVersion: gateway.envoyproxy.io/v1alpha1
kind: ClientTrafficPolicy
metadata: { name: strip-user, namespace: gateway-system }
spec:
  targetRefs: [{ group: gateway.networking.k8s.io, kind: Gateway, name: public }]
  headers:
    earlyRequestHeaders:
      remove: [$USER_HEADERS]
YAML
  kubectl --context "$PROFILE" -n gateway-system wait --for=condition=Programmed gateway/public --timeout=180s >/dev/null
}

# The login on the chart's HTTPRoute (ingress.gateway.loginPolicy): Envoy
# Gateway's SecurityPolicy on its rule named app, asking oauth2-proxy, the
# user taken from its answer.
gateway_login() {
  k apply -f - >/dev/null <<YAML
apiVersion: gateway.envoyproxy.io/v1alpha1
kind: SecurityPolicy
metadata: { name: palantarr-login }
spec:
  targetRefs: [{ group: gateway.networking.k8s.io, kind: HTTPRoute, name: palantarr, sectionName: app }]
  extAuth:
    headersToExtAuth: [Cookie]
    http:
      backendRefs: [{ name: palantarr-oauth2-proxy, port: 4180 }]
      headersToBackend: [X-Auth-Request-Email, X-Auth-Request-Preferred-Username, X-Auth-Request-Picture]
YAML
}

# Images from this checkout, by docker-bake.hcl: the bases, then each app FROM
# them. The Rust version is rust-toolchain.toml's, the one pin. Images are
# named <registry>palantarr-<name>:<tag>; arguments are bake targets (every
# image if none).
bake() {
  local registry="$1" tag="$2" rust commit; shift 2
  rust="$(sed -n 's/^# image = //p' "$HERE/rust-toolchain.toml")"
  [ -n "$rust" ] || die "no image in rust-toolchain.toml"
  commit="${PALANTARR_DEPLOY_COMMIT:-$(git -C "$HERE" rev-parse --short HEAD 2>/dev/null || echo local)}"
  # A timestamp as the version (CI uses the release's), so the app's footer
  # says which build a tab is running, and a redeploy offers it a reload.
  BUILD_STAMP="local-$(date '+%Y%m%d-%H%M%S')"
  BUILD_COMMIT="$commit"
  info "building ${*:-every image} ($BUILD_STAMP, ${rust%@*})"
  local -a targets=("$@") batch
  # In batches: every image at once compiles ~60 crates side by side, which
  # runs Docker Desktop's VM out of memory and takes the engine down. The
  # images, those with tags: the bases and binaries are built as theirs.
  [ ${#targets[@]} -gt 0 ] || mapfile -t targets < <(cd "$HERE" && RUST_IMAGE="$rust" \
    docker buildx bake -f docker-bake.hcl --print 2>/dev/null |
    awk '/^  "target": \{/ { t = 1 } t && /^    "[a-z0-9-]+": \{$/ { gsub(/[" :{]/, ""); name = $0 }
      t && /^      "tags": \[/ { print name }')
  [ ${#targets[@]} -gt 0 ] || die "no targets in docker-bake.hcl"
  local size="${PALANTARR_BAKE_BATCH:-12}" i
  for ((i = 0; i < ${#targets[@]}; i += size)); do
    batch=("${targets[@]:i:size}")
    (cd "$HERE" && RUST_IMAGE="$rust" REGISTRY="$registry" TAG="$tag" \
      PALANTARR_VERSION="${BAKE_STAMP:-$BUILD_STAMP}" PALANTARR_COMMIT="${BAKE_STAMP:-$commit}" \
      docker buildx bake -f docker-bake.hcl --load --provenance=false --progress=quiet "${batch[@]}" >/dev/null) || return
  done
}

# Releases a plugin with the settings given it (GIVEN), its secrets in a
# Secret of its own.
install_configured() {
  local plugin="$1" secret="$1-settings" var kind value env="" literals=() host addresses address
  local UPSTREAM_PEERS=()
  info "installing $plugin, with its settings given here"
  while read -r var kind; do
    value="$(setting "$var")"
    [ -n "$value" ] || continue
    [ -z "$env" ] || env+=","
    if [ "$kind" = secret ]; then
      literals+=(--from-literal="$var=$value")
      env+="{\"name\":\"$var\",\"valueFrom\":{\"secretKeyRef\":{\"name\":\"$secret\",\"key\":\"$var\"}}}"
      continue
    fi
    env+="{\"name\":\"$var\",\"value\":$(json_string "$value")}"
    # An upstream is let through to its addresses (NetworkPolicy can't name
    # hosts): one by name as this machine resolves it now.
    [[ "$var" == *_URL && "$value" == *://* ]] || continue
    host="${value#*://}"; host="${host%%[:/]*}"
    addresses="$(addresses_of "$host")"
    for address in $addresses; do
      UPSTREAM_PEERS+=("{\"ipBlock\":{\"cidr\":\"$address/32\"}}")
    done
    [ -n "$addresses" ] || warn "  $plugin's upstream $host doesn't resolve here: its NetworkPolicy lets only the public internet through"
  done < <(printf '%s
' "${GIVEN[@]}" | awk -v p="$plugin" '$1 == p { print $2, $3 }')
  [ ${#literals[@]} -eq 0 ] || k create secret generic "$secret" "${literals[@]}" --dry-run=client -o yaml | k apply -f - >/dev/null
  install_plugin "$plugin" --set-json "env=[$env]"
}

# `host`'s IPv4 addresses: itself if it's one, else as this machine resolves it.
addresses_of() {
  if [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]; then echo "$1"; return; fi
  node -e 'require("dns").lookup(process.argv[1], { all: true, family: 4 }, (e, a) => console.log(e ? "" : a.map((x) => x.address).join(" ")))' "$1" | tr -d '
'
}

# A string as JSON: its backslashes and quotes escaped.
json_string() { local s="${1//\\/\\\\}"; printf '"%s"' "${s//\"/\\\"}"; }

# Every plugin with an image, the demo plugins only WITH_DEMOS.
every_plugin() {
  bash "$HERE/.github/scripts/plugins.sh" images | tr -d '\r' | { if [ "$WITH_DEMOS" = 1 ]; then cat; else grep -v '^demo-'; fi; }
}

# The plugins the dev stack's real media runs (MEDIA_SEED), into LOOP, and
# into those the stack deploys: a title needing a plugin's settings (a
# catalogue's key) runs where they're given here (CONFIGURED).
LOOP=()
LACKS=() # those of them whose provider is left out so
media_plugins() {
  require node
  mapfile -t LOOP < <(node "$HERE/.github/scripts/lib/media.mjs" plugins "$MEDIA_SEED" ${CONFIGURED[@]+"${CONFIGURED[@]}"} | tr -d '\r')
  mapfile -t LACKS < <(node "$HERE/.github/scripts/lib/media.mjs" lacks "$MEDIA_SEED" ${CONFIGURED[@]+"${CONFIGURED[@]}"} | tr -d '\r' | awk 'NF')
  STACK_PLUGINS+=("${LOOP[@]}")
  IMAGES+=($(plugin_images "${LOOP[@]}"))
}

# The shared media volume's claim: kept across `up`s, gone with the namespace;
# with MEDIA_CACHE, bound to that folder on the node, which outlives it.
media_claim() {
  [ -z "$MEDIA_CACHE" ] || { media_cache_claim; return; }
  k apply -f - >/dev/null <<YAML
apiVersion: v1
kind: PersistentVolumeClaim
metadata: { name: $MEDIA_CLAIM }
spec: { accessModes: [ReadWriteOnce], resources: { requests: { storage: 10Gi } } }
YAML
}

# The claim on MEDIA_CACHE: a volume of the node's folder, kept when the
# claim goes (Retain), made again each run for this namespace's claim.
media_cache_claim() {
  minikube -p "$PROFILE" ssh -- "sudo mkdir -p $MEDIA_CACHE && sudo chmod 0777 $MEDIA_CACHE" >/dev/null
  kubectl --context "$PROFILE" delete pv "$MEDIA_CACHE_PV" --wait=true >/dev/null 2>&1 || true
  kubectl --context "$PROFILE" apply -f - >/dev/null <<YAML
apiVersion: v1
kind: PersistentVolume
metadata: { name: $MEDIA_CACHE_PV }
spec:
  capacity: { storage: 10Gi }
  accessModes: [ReadWriteOnce]
  persistentVolumeReclaimPolicy: Retain
  storageClassName: ""
  hostPath: { path: $MEDIA_CACHE, type: DirectoryOrCreate }
  claimRef: { namespace: $NS, name: $MEDIA_CLAIM }
YAML
  k apply -f - >/dev/null <<YAML
apiVersion: v1
kind: PersistentVolumeClaim
metadata: { name: $MEDIA_CLAIM }
spec: { accessModes: [ReadWriteOnce], storageClassName: "", volumeName: $MEDIA_CACHE_PV, resources: { requests: { storage: 10Gi } } }
YAML
}

# Loads one local image (`palantarr-<target>:$TAG`) into minikube via tar,
# after removing the old copy: `minikube image load <tag>` can keep a stale
# image under a reused tag.
load_image() {
  local i="$1" tar
  info "loading palantarr-$i:$TAG into minikube"
  tar="$(mktemp)"
  docker save "palantarr-$i:$TAG" -o "$tar"
  minikube -p "$PROFILE" image rm "palantarr-$i:$TAG" >/dev/null 2>&1 || true
  minikube -p "$PROFILE" image load "$tar"
  note_loaded "palantarr-$i:$TAG" "$(image_id "palantarr-$i:$TAG")"
  rm -f "$tar"
}

# The build published images say they are, into BUILD_STAMP and BUILD_COMMIT:
# what the running stack is then held to. `published_stamp image`.
published_stamp() {
  local env
  env="$(docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$1")"
  BUILD_STAMP="$(sed -n 's/^PALANTARR_VERSION=//p' <<<"$env")"
  BUILD_COMMIT="$(sed -n 's/^PALANTARR_COMMIT=//p' <<<"$env")"
  [ -n "$BUILD_STAMP" ] || die "$1 doesn't say which build it is (PALANTARR_VERSION)"
}

# Builds every image from this checkout and loads it into minikube.
build_and_load() {
  local i
  if [ "$EVERY_PLUGIN" = 1 ]; then
    mapfile -t IMAGES < <(printf '%s\n' server web; every_plugin | sed 's/^/plugin-/')
  fi
  mapfile -t IMAGES < <(printf '%s\n' "${IMAGES[@]}" | awk '!seen[$0]++')
  if [ -n "${PALANTARR_IMAGES_FROM:-}" ]; then
    for i in "${IMAGES[@]}"; do
      docker pull -q "$PALANTARR_IMAGES_FROM/palantarr-$i:${PALANTARR_IMAGES_TAG:?with PALANTARR_IMAGES_FROM}" >/dev/null
      docker tag "$PALANTARR_IMAGES_FROM/palantarr-$i:$PALANTARR_IMAGES_TAG" "palantarr-$i:$TAG"
    done
    published_stamp "palantarr-server:$TAG"
  else
    # The stamp goes to the pods by the chart (image.version), not into the
    # images: one whose code didn't change comes out the same image.
    BAKE_STAMP=local bake "" "$TAG" "${IMAGES[@]}"
  fi
  # Only the builds minikube wasn't given are loaded (and rolled).
  local held loaded
  held="$(minikube -p "$PROFILE" image ls 2>/dev/null)"
  loaded="$(loaded_ids)"
  CHANGED=()
  for i in "${IMAGES[@]}"; do
    if unloaded "palantarr-$i:$TAG" "$held" "$loaded"; then
      load_image "$i"
      CHANGED+=("$i")
    fi
  done
  info "${#CHANGED[@]} of ${#IMAGES[@]} images changed"
}

# A local image's id, empty if there's none.

# The telemetry collector and what else a release reaches past the public
# internet (`networkPolicy.upstreams`, NetworkPolicy peers as JSON), as
# helm arguments into OBS_ARGS: `obs_args [peer...]`.
obs_args() {
  local peers=("$@")
  OBS_ARGS=()
  if [ "$OBSERVABILITY" = "true" ]; then
    OBS_ARGS+=(--set "observability.otlpEndpoint=http://otel-lgtm:4318")
    peers+=('{"podSelector":{"matchLabels":{"app.kubernetes.io/component":"observability"}}}')
  fi
  local IFS=,
  [ "${#peers[@]}" -eq 0 ] || OBS_ARGS+=(--set-json "networkPolicy.upstreams=[${peers[*]}]")
}

# helm upgrade --install for one plugin, by its folder under plugins/, with
# the NetworkPolicy peers it reaches past the public internet in UPSTREAM_PEERS.
install_plugin() {
  local name="$1" media=(); shift
  obs_args ${UPSTREAM_PEERS[@]+"${UPSTREAM_PEERS[@]}"}
  [[ " ${MEDIA_VOLUME[*]} " == *" $name "* ]] \
    && media=(--set mediaStorage.enabled=true --set "mediaStorage.existingClaim=$MEDIA_CLAIM")
  h upgrade --install "palantarr-plugin-$name" "$PLUGIN_CHART" \
    -f "$HERE/plugins/$name/values.yaml" \
    --set "image.repository=palantarr-plugin-$name" --set "image.tag=$TAG" \
    --set "serverUrl=http://palantarr-server:8081" \
    --set "pluginToken.existingSecret=$TOKEN_SECRET" --set "pluginToken.key=$name" ${media[@]+"${media[@]}"} "${OBS_ARGS[@]}" "$@" >/dev/null
}

deploy_lgtm() {
  [ "$OBSERVABILITY" = "true" ] || return 0
  info "deploying local OpenTelemetry LGTM stack (Grafana at http://grafana.$HOST)"
  k create configmap palantarr-grafana-provisioning \
    --from-file=palantarr.yaml="$HERE/deploy/observability/grafana/provisioning/dashboards/palantarr.yaml" \
    --dry-run=client -o yaml | k apply -f - >/dev/null
  k create configmap palantarr-grafana-dashboards \
    --from-file="$HERE/deploy/observability/grafana/dashboards" \
    --dry-run=client -o yaml | k apply -f - >/dev/null
  k create configmap palantarr-tempo \
    --from-file=tempo.yaml="$HERE/deploy/observability/tempo.yaml" \
    --dry-run=client -o yaml | k apply -f - >/dev/null
  sed "s/grafana\.palantarr\.localhost/grafana.$HOST/g" "$HERE/deploy/observability/lgtm.yaml" | k apply -f - >/dev/null
  k rollout status deploy/otel-lgtm --timeout=180s >/dev/null
}

deploy() {
  require docker minikube helm kubectl curl
  ensure_cluster
  build_and_load
  # The build the server and web app say they are (images built here don't
  # carry it; published ones do, and are checked for it).
  STAMP_ARGS=()
  [ -n "${PALANTARR_IMAGES_FROM:-}" ] || [ -z "${BUILD_STAMP:-}" ] || STAMP_ARGS=(--set "image.version=$BUILD_STAMP" --set "image.commit=$BUILD_COMMIT")
  deploy_lgtm
  info "installing palantarr (namespace $NS)"
  obs_args
  local ingress_args=()
  if [ "$INGRESS" = traefik ]; then
    ingress_args=(--set ingress.controller=traefik --set ingress.className=traefik
      --set "networkPolicy.ingressNamespaceSelector.matchLabels.kubernetes\.io/metadata\.name=traefik"
      --set "networkPolicy.ingressPodSelector.matchLabels.app\.kubernetes\.io/name=traefik")
  fi
  [ "$GATEWAY" = 0 ] || ingress_args=(-f "$HERE/deploy/helm/palantarr/ci/gateway-values.yaml" --set ingress.gateway.loginPolicy=true)
  # A plugin given settings below is released with them.
  local released=("${RELEASED[@]}")
  local c
  for c in ${CONFIGURED[@]+"${CONFIGURED[@]}"}; do
    [[ " ${released[*]} " == *" $c "* ]] || released+=("$c")
  done
  # The rest run as the chart's default plugins, a pod each: every plugin
  # (`up`), or the base and the real media's loop.
  local p rest=() candidates=("${BASE[@]}" ${LOOP[@]+"${LOOP[@]}"})
  [ "$EVERY_PLUGIN" = 1 ] && mapfile -t candidates < <(every_plugin)
  for p in "${candidates[@]}"; do
    [[ " ${released[*]} " == *" $p "* || " ${rest[*]} " == *" \"$p\" "* ]] || rest+=("\"$p\"")
  done
  local plugin_args=(--set-json "server.defaultPlugins=[$(IFS=,; echo "${rest[*]}")]")
  # Those working on the shared media volume get it.
  media_claim
  plugin_args+=(--set "plugins.media.existingClaim=$MEDIA_CLAIM"
    --set-json "plugins.media.plugins=[$(printf '"%s",' "${MEDIA_VOLUME[@]}" | sed 's/,$//')]")
  apps_claim
  # Those released on their own get their tokens from the core's, and start on.
  plugin_args+=(--set-json "plugins.external=[$(printf '"%s",' "${released[@]}" | sed 's/,$//')]")
  # The chart owns every field it sets: a hand edit (kubectl set, edit) is
  # taken back rather than refusing the upgrade.
  local core=(h upgrade --install --force-conflicts palantarr "$CORE_CHART" -f "$VALUES" --set "ingress.host=$HOST" "${STAMP_ARGS[@]}"
    --set "ingress.publicUrl=$(url)" "${ingress_args[@]}" "${OBS_ARGS[@]}" "${plugin_args[@]}" ${APPS_ARGS[@]+"${APPS_ARGS[@]}"})
  "${core[@]}" >/dev/null
  [ "$GATEWAY" = 0 ] || gateway_login
  info "installing the plugins released on their own"
  local r
  for r in "${RELEASED[@]}"; do
    [[ " ${CONFIGURED[*]-} " == *" $r "* ]] || install_plugin "$r"
  done
  for c in ${CONFIGURED[@]+"${CONFIGURED[@]}"}; do install_configured "$c"; done
  # A plugin released here before and no longer (a demo, settings no longer
  # given) has its release removed: the chart runs it, if anyone does.
  for r in $(h list -q | grep '^palantarr-plugin-' || true); do
    [[ " ${released[*]} " == *" ${r#palantarr-plugin-} "* ]] || { info "removing $r"; h uninstall "$r" >/dev/null; }
  done
  # A changed image keeps its tag, so its manifests are the same: its pods
  # are restarted onto it (the server and web app roll anyway, restamped).
  # So are those on another build than the node now has (it was loaded for
  # another namespace, or by a run that was cut off).
  local d id notes changed=" ${CHANGED[*]:-} "
  notes="$(rolled_ids)"
  for i in "${IMAGES[@]}"; do
    d="palantarr-$i"
    grep -q "^$d " <<<"$notes" || continue
    id="$(image_id "palantarr-$i:$TAG")"
    if [[ "$changed" == *" $i "* ]] || runs_another "$d" "$id" "$notes"; then
      info "rolling $d onto its new image"
      k rollout restart "deploy/$d" >/dev/null
    fi
    note_rolled "$d" "$id"
  done
  reset_if_schema_changed "${core[@]}"
  k rollout status deploy -l app.kubernetes.io/part-of=palantarr --timeout=180s
}

# The schema is edited in place (greenfield), so a store from before an edit
# is refused and the server never starts: rather than wait that out, its
# data is reset and the core installed again (the command given).
reset_if_schema_changed() {
  k rollout status deploy/palantarr-server --timeout=120s >/dev/null 2>&1 && return 0
  local sel=app.kubernetes.io/component=server logs
  # Read whole, then matched: piped, grep -q's early exit fails kubectl's
  # write, and pipefail took that for no match.
  logs="$(k logs -l "$sel" --tail=50 2>/dev/null; k logs -l "$sel" --previous --tail=50 2>/dev/null || true)"
  grep -q "previously applied but has been modified" <<<"$logs" || return 0
  warn "the server's store predates a schema edit: resetting its data"
  local pv dir=""
  pv="$(k get pvc palantarr-server-data -o jsonpath='{.spec.volumeName}' 2>/dev/null || true)"
  [ -z "$pv" ] || dir="$(kubectl --context "$PROFILE" get pv "$pv" -o jsonpath='{.spec.hostPath.path}' 2>/dev/null || true)"
  k delete deploy/palantarr-server --wait >/dev/null
  k delete pvc palantarr-server-data --wait >/dev/null
  [ -z "$pv" ] || kubectl --context "$PROFILE" wait --for=delete "pv/$pv" --timeout=120s >/dev/null 2>&1 || true
  # And its folder: the provisioner names it by the claim and leaves it, so
  # a claim of the same name would be given the old store again.
  [ -z "$dir" ] || minikube -p "$PROFILE" ssh -- "sudo rm -rf '$dir'" >/dev/null
  "$@" >/dev/null
}

# A port-forward straight to the server (past the login), to both its ports:
# sets SERVER to the app's API and SERVER_PLUGINS to the plugins'. One that
# ends is started again: just after the server's pod is replaced, it may
# have been given the old one. server_forward_stop ends it.
SERVER="" SERVER_PLUGINS="" SERVER_PF="" SERVER_LOG=""
server_forward_start() {
  local port="" plugin_port="" i said
  SERVER_LOG="$(mktemp)"
  for i in $(seq 1 60); do
    if [ -z "$SERVER_PF" ] || ! kill -0 "$SERVER_PF" 2>/dev/null; then
      forward_bg "$SERVER_LOG" deploy/palantarr-server :8080 :8081
      SERVER_PF=$!
    fi
    port="$(sed -n -E 's#.*127\.0\.0\.1:([0-9]+) -> 8080.*#\1#p' "$SERVER_LOG" | head -1)"
    plugin_port="$(sed -n -E 's#.*127\.0\.0\.1:([0-9]+) -> 8081.*#\1#p' "$SERVER_LOG" | head -1)"
    if [ -n "$port" ] && [ -n "$plugin_port" ] && curl -fsS "http://127.0.0.1:$port/healthz" >/dev/null 2>&1 \
      && curl -fsS "http://127.0.0.1:$plugin_port/healthz" >/dev/null 2>&1; then
      SERVER="http://127.0.0.1:$port"
      SERVER_PLUGINS="http://127.0.0.1:$plugin_port"
      return 0
    fi
    sleep 0.5
  done
  said="$(tail -3 "$SERVER_LOG")"
  server_forward_stop
  die "the server never answered; the port-forward said: ${said:-nothing}"
}
server_forward_stop() {
  [ -n "$SERVER_PF" ] && kill "$SERVER_PF" 2>/dev/null || true
  rm -f "$SERVER_LOG"
  SERVER_PF="" SERVER="" SERVER_PLUGINS=""
}

# The local stack's users get their settings from deploy/seed/*.json, each
# file into the user its `owner` names. A merge: what a user has already
# changed is kept across `up`s.
seed_users() {
  local f owner
  for f in "$HERE"/deploy/seed/*.json; do
    [ -e "$f" ] || continue
    owner="$(sed -n -E 's/.*"owner"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/p' "$f" | head -1)"
    [ -n "$owner" ] || { warn "  $(basename "$f") names no owner: skipped"; continue; }
    if curl -fsS -X POST -H "X-Auth-Request-Email: $owner" -H "X-Palantarr-Login: $LOGIN_SECRET" -H 'Content-Type: application/json' \
         --data-binary @"$f" "$SERVER/api/v1/settings/import" >/dev/null; then
      info "  seeded $owner"
    else
      warn "  seeding $owner failed"; return 1
    fi
  done
}

# Straight to the server, so past the login: say who's asking, as the
# login proxy would, with the login's secret (read by read_login_secret).
LOGIN_SECRET=""
read_login_secret() {
  LOGIN_SECRET="$(k get secret palantarr-login -o jsonpath='{.data.login-secret}' | base64 -d)" \
    || die "no login secret in namespace $NS"
}
as_user() { curl -fsS -H "X-Auth-Request-Email: verify@example.com" -H "X-Palantarr-Login: $LOGIN_SECRET" "$@"; }
as_admin() { curl -fsS -H "X-Auth-Request-Email: admin@example.com" -H "X-Palantarr-Login: $LOGIN_SECRET" "$@"; }

# How many times $1 appears in $2.
count() { printf '%s' "$2" | grep -o "$1" | wc -l | tr -d ' '; }

# Waits up to $2 seconds (three minutes) for every plugin the stack deploys
# to be registered with the server at $1. Plugins register within a few
# seconds of starting, but every plugin starting at once on one machine takes
# longer.
plugins_registered() {
  local i p plugins missing
  for i in $(seq 1 "${2:-180}"); do
    plugins="$(as_user "$1/api/v1/plugins" || true)"
    missing=0
    for p in "${STACK_PLUGINS[@]}"; do
      printf '%s' "$plugins" | grep -q "\"id\":\"$p\"" || missing=1
    done
    [ "$missing" = 0 ] && return 0
    sleep 1
  done
  return 1
}

# The plugins the Doctor ($1) shows with their settings not given, one per
# line, and a line no plugin id matches.
unconfigured() {
  printf '%s' "$1" | grep -o '"id":"plugin-config:[^"]*","label":"[^"]*","ok":false' | cut -d'"' -f4 | cut -d: -f2
  echo "-"
}

# The plugins the calendar ($1) reports failing, one per line, but those the
# Doctor ($2) shows with their settings not given.
calendar_failing() {
  printf '%s' "$1" | grep -o '{"plugin":"[^"]*","error"' | cut -d'"' -f4 \
    | grep -vxF -f <(unconfigured "$2") || true
}

# shellcheck source=.github/scripts/lib/doctor.sh
. "$HERE/.github/scripts/lib/doctor.sh"
# shellcheck source=.github/scripts/lib/images.sh
. "$HERE/.github/scripts/lib/images.sh"
# Whether the Doctor ($1) is healthy: with every plugin running (`up`), some
# have no upstream given; without the demo plugins, there's no demo check.
doctor_ok() {
  doctor_healthy "$1" "$([ "$EVERY_PLUGIN" = 1 ] && echo every-plugin) $([ "$WITH_DEMOS" = 1 ] || echo no-demo) ${LACKS[*]/#/without:}"
}

# Whether a library held to "rated for everyone" (in file $1) is that:
# every item rated for age 0, and fewer than an admin's (file $2), which
# holds the rest. Files, as a library outgrows a command line.
within_limit() {
  node -e '
    const read = (f) => JSON.parse(require("fs").readFileSync(f, "utf8") || "{}").rows || [];
    const [user, admin] = process.argv.slice(1).map(read);
    const fits = user.every((i) => i.content_rating && i.content_rating.min_age === 0);
    process.exit(fits && user.length < admin.length ? 0 : 1);
  ' "$1" "$2"
}

# Seeds the users, then checks what any stack holds to, through the
# server's port-forward ($SERVER): requests need a user, every plugin it
# deploys registers, the Doctor is healthy, plugins register only with their
# token and on their own port, and the server is this build.
assert_core() {
  local base="$SERVER" rc=0 i doctor
  seed_users || rc=1
  if [ "$(curl -s -o /dev/null -w '%{http_code}' "$base/api/v1/calendar")" = 401 ]; then
    info "  the API refuses requests with no user"
  else
    warn "  the API answered a request with no user"; rc=1
  fi
  if plugins_registered "$base"; then
    info "  every plugin it deploys registered"
  else
    warn "  not every plugin it deploys registered"; rc=1
  fi
  # The Doctor, once every plugin has re-registered with this server.
  local doctor
  for i in $(seq 1 90); do doctor_ok "$(as_user "$base/api/v1/doctor")" && break; sleep 2; done
  doctor="$(as_user "$base/api/v1/doctor")"
  if doctor_ok "$doctor"; then
    info "  the Doctor says healthy$([ "$WITH_DEMOS" = 1 ] && echo ", with demo-books' own check")"
  else
    warn "  the Doctor isn't green: $doctor"; rc=1
  fi
  if curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: application/json' \
       -d '{"url":"http://nowhere"}' "$SERVER_PLUGINS/api/v1/plugins" | grep -q 401; then
    info "  registering without the token is refused"
  else
    warn "  registering without the token was not refused"; rc=1
  fi
  # Each port trusts only its own: registering isn't on the app's port, and
  # the plugins' port ignores the login proxy's user header.
  if [ "$(curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: application/json' \
         -d '{"url":"http://nowhere"}' "$base/api/v1/plugins")" = 405 ] \
     && [ "$(curl -s -o /dev/null -w '%{http_code}' -H 'X-Auth-Request-Email: admin@example.com' -H "X-Palantarr-Login: $LOGIN_SECRET" \
         "$SERVER_PLUGINS/api/v1/calendar")" = 401 ]; then
    info "  plugins can't register on the app's port, or claim a user on theirs"
  else
    warn "  the app's and the plugins' ports aren't kept apart"; rc=1
  fi
  if curl -fsS "$base/api/v1/health" | grep -q "\"version\":\"$BUILD_STAMP\""; then
    info "  the server is this build ($BUILD_STAMP)"
  else
    warn "  the server isn't this build: $(curl -fsS "$base/api/v1/health")"; rc=1
  fi
  return "$rc"
}

# Checks the stack through a port-forward to the server: assert_core, then
# the calendar carries the demo plugins' entries, the library, search and
# requests work through them, and with `persist`, settings outlive the
# server's pod.
assert_stack() {
  local persist="${1:-}" base i cal n doctor
  read_login_secret
  server_forward_start
  base="$SERVER"
  local rc=0
  assert_core || rc=1
  doctor="$(as_user "$base/api/v1/doctor")"
  cal="$(as_user "$base/api/v1/calendar")"
  # Each demo plugin's entries in the default window (see their sources).
  local n p want
  for p in demo-books:3 demo-manga-comics:5; do
    want="${p#*:}"; p="${p%%:*}"
    n="$(count "\"plugin\":\"$p\"" "$cal")"
    if [ "$n" = "$want" ]; then info "  calendar: $n $p entries"; else warn "  calendar: $n $p entries, expected $want"; rc=1; fi
  done
  # A plugin the Doctor shows with its settings not given fails here too.
  local failing
  failing="$(calendar_failing "$cal" "$doctor")"
  if [ -z "$failing" ]; then info "  calendar: no plugin failures"; else warn "  calendar reports failures: $cal"; rc=1; fi
  # The library, search and requests, through the demo plugins.
  n="$(count '"plugin":"demo-books"' "$(as_user "$base/api/v1/library/page?media_types=book&limit=500")")"
  if [ "$n" = 6 ]; then info "  library: 6 books"; else warn "  library: $n books, expected 6"; rc=1; fi
  n="$(count '"media_type":"manga"' "$(as_user "$base/api/v1/library/page?media_types=manga&limit=500")")"
  if [ "$n" = 2 ]; then info "  library: 2 manga, from the plugin with two media types"; else warn "  library: $n manga, expected 2"; rc=1; fi
  # Each count with the values its library is browsed by, the most first.
  local summary by; summary="$(as_user "$base/api/v1/library/summary")"; by='"browse":{"field":"genre","values":\['
  if grep -q '{"media_type":"book","total":6,"available":6,'"$by"'{"value":"Gothic","total":2}' <<<"$summary" \
     && grep -q '{"media_type":"manga","total":2,"available":2,'"$by" <<<"$summary"; then
    info "  library summary: counts per media type, with their genres"
  else
    warn "  library summary: wrong counts ($summary)"; rc=1
  fi
  # demo-books' Book notes view, Home stat and item panel: merged, its data, its
  # module through the server, and its backend keeping a note for the user.
  local c; c="$(as_user "$base/api/v1/contributions")"
  if printf '%s' "$c" | grep -q '"plugin":"demo-books","id":"shelf"' \
     && printf '%s' "$c" | grep -q '"id":"wanted","slot":"home.widget"' \
     && printf '%s' "$c" | grep -q '"id":"same-author","slot":"item.panel"'; then
    info "  contributions: demo-books' view and fills"
  else
    warn "  contributions: $c"; rc=1
  fi
  if as_user "$base/api/v1/fills/demo-books/wanted" | grep -q '"kind":"stat","value":"3"' \
     && as_user "$base/api/v1/fills/demo-books/same-author?plugin=demo-books&media_type=book&item_id=b1" | grep -q 'Emma'; then
    info "  fills: a stat and an item's list, from the plugin, for the user"
  else
    warn "  fills: wrong data"; rc=1
  fi
  if as_user "$base/api/v1/plugins/demo-books/ui/shelf.js" | grep -q "customElements.define('palantarr-demo-shelf'"; then
    info "  plugin UI: the Book notes view's module, through the server"
  else
    warn "  plugin UI: the Book notes view's module didn't come through"; rc=1
  fi
  local notes="$base/api/v1/plugins/demo-books/app/notes"
  if as_user -X POST -H 'Content-Type: application/json' -d '{"text":"verify was here"}' "$notes/demo-books:b1" >/dev/null \
     && as_user "$notes" | grep -q '"demo-books:b1":"verify was here"' \
     && ! curl -fsS -H "X-Auth-Request-Email: admin@example.com" -H "X-Palantarr-Login: $LOGIN_SECRET" "$notes" | grep -q 'verify was here' \
     && as_user -X POST -H 'Content-Type: application/json' -d '{"text":""}' "$notes/demo-books:b1" >/dev/null; then
    info "  plugin backend: a note kept for one user, through its own store"
  else
    warn "  plugin backend: the Book notes view's notes didn't round-trip"; rc=1
  fi
  n="$(count '"plugin":"demo-books"' "$(as_user "$base/api/v1/search?q=austen")")"
  if [ "$n" = 3 ] && as_user "$base/api/v1/plugins/search/ui/search.js" | grep -q "customElements.define('palantarr-search'"; then
    info "  search: 3 results; the Search view, from the search plugin"
  else
    warn "  search: $n results, expected 3, or the Search view didn't come through"; rc=1
  fi
  # Home's tiles, from the library and calendar plugins.
  if as_user "$base/api/v1/fills/library/sizes" | grep -q '"label":"Books","value":"6"' \
     && as_user "$base/api/v1/fills/calendar/week" | grep -q '"kind":"list"' \
     && as_user "$base/api/v1/plugins/calendar/ui/calendar.js" | grep -q "customElements.define('palantarr-calendar'" \
     && as_user "$base/api/v1/plugins/library/ui/library.js" | grep -q "customElements.define('palantarr-library'"; then
    info "  Home, the Library and the Calendar: from the library and calendar plugins"
  else
    warn "  Home's fills: $(as_user "$base/api/v1/fills/library/sizes")"; rc=1
  fi
  # Nothing is built in: the store and the default plugins are the chart's
  # pods, unsigned here (built from the checkout), so framed.
  local live
  live="$(as_user "$base/api/v1/plugins")"
  if [ "$(count '"install":{"kind":"helm"' "$live")" -ge 4 ] \
     && as_user "$base/api/v1/contributions" | grep -q '"in_app":\[\]'; then
    info "  the store and the default plugins: their own pods, framed (unsigned)"
  else
    warn "  the store and the default plugins: not as they ship: $(as_user "$base/api/v1/contributions" | grep -o '"in_app":[^]]*]')"; rc=1
  fi
  # The plugin store: the registry plugin answers as the Plugins page
  # (`plugins_page` view + `plugins.badge` updates fill), reading the registry
  # in this checkout and listing installed plugins first; a user can't see
  # the update badge.
  local listings updates
  listings="$(as_admin "$base/api/v1/plugins/registry/app/listings")"
  updates="$(as_admin "$base/api/v1/fills/registry/updates")"
  if as_admin "$base/api/v1/plugins/registry/ui/store.js" | grep -q "customElements.define('palantarr-store'" \
     && as_admin "$base/api/v1/contributions" | grep -q '"plugins_page":true' \
     && as_admin "$base/api/v1/contributions" | grep -q '"slot":"plugins.badge"' \
     && printf '%s' "$listings" | grep -q '"url":"file:///usr/share/palantarr/registry/index.yaml"' \
     && ! printf '%s' "$listings" | grep -q '"error":' \
     && printf '%s' "$listings" | grep -q '"id":"demo-books"' \
     && printf '%s' "$listings" | grep -q '"state":"running"' \
     && printf '%s' "$updates" | grep -q '"kind":"stat"' \
     && [ "$(curl -s -o /dev/null -w '%{http_code}' -H 'X-Auth-Request-Email: verify@example.com' -H "X-Palantarr-Login: $LOGIN_SECRET" "$base/api/v1/fills/registry/updates")" = 404 ]; then
    info "  plugin store: Plugins page, update badge fill and the checkout's registry"
  else
    warn "  plugin store: the store view, badge or listings failed ($updates / $listings)"; rc=1
  fi
  # Reports (standalone plugin): a report over the demo library.
  if as_user "$base/api/v1/plugins/reports/ui/reports.js" | grep -q "customElements.define('palantarr-reports'" \
     && as_user -X POST -H 'Content-Type: application/json' \
          -d '{"spec":{"name":"v","render":"bar","series":[{"source":"library","group_by":"media_type"}]}}' \
          "$base/api/v1/plugins/reports/app/run" | grep -q '"label":"book","value":6.0'; then
    info "  reports: one runs over the library, from the reports plugin"
  else
    warn "  reports: the Reports view or a report run failed"; rc=1
  fi
  # Requests (standalone plugin): a user's request waits, an admin
  # approves it, it goes to demo-books, and the user withdraws it.
  local rq="$base/api/v1/plugins/palantarr-requests/app" made key approved
  made="$(as_user -X POST -H 'Content-Type: application/json' \
    -d '{"plugin":"demo-books","media_type":"book","item_id":"b5","title":"Alice'\''s Adventures in Wonderland"}' "$rq/requests" || true)"
  key="$(printf '%s' "$made" | sed -n -E 's/.*"key":"([^"]+)".*/\1/p')"
  approved="$(as_admin -X POST -H 'Content-Type: application/json' -d "{\"key\":\"$key\"}" "$rq/approve" || true)"
  if printf '%s' "$made" | grep -q '"status":"waiting"' \
     && printf '%s' "$approved" | grep -q '"status":"approved"' \
     && as_user "$rq/mine" | grep -q '"item_id":"b5"' \
     && ! as_admin "$rq/mine" | grep -q '"item_id":"b5"' \
     && as_user -X POST -H 'Content-Type: application/json' -d "{\"key\":\"$key\"}" -o /dev/null "$rq/withdraw"; then
    info "  requests: a user's waits, an admin approves it to the plugin, withdrawn"
  else
    warn "  requests: the request flow failed ($made / $approved)"; rc=1
    warn "    live: $(as_user "$base/api/v1/plugins" | grep -o '"id":"[^"]*","name"' | tr '\n' ' ')"
    warn "    asked: $(curl -s -w ' HTTP %{http_code}' -H 'X-Auth-Request-Email: verify@example.com' -H "X-Palantarr-Login: $LOGIN_SECRET" -X POST \
      -H 'Content-Type: application/json' -d '{"plugin":"demo-books","media_type":"book","item_id":"b5","title":"b5"}' "$rq/requests")"
  fi
  # Groups: the deployment's admin, everyone else a user; an admin makes
  # verify@ a guest (who may browse, not request), and back.
  code() { curl -s -o /dev/null -w '%{http_code}' -H "X-Auth-Request-Email: verify@example.com" -H "X-Palantarr-Login: $LOGIN_SECRET" "$@"; }
  if as_admin "$base/api/v1/me" | grep -q '"group":"admin"' \
     && as_user "$base/api/v1/me" | grep -q '"group":"user"' \
     && [ "$(code "$base/api/v1/users")" = 403 ] \
     && as_admin "$base/api/v1/users" | grep -q '"id":"admin@example.com".*"locked":true' \
     && as_admin -X PUT -H 'Content-Type: application/json' -d '{"group":"guest"}' -o /dev/null "$base/api/v1/users/verify@example.com" \
     && [ "$(code "$rq/mine")" = 403 ] && [ "$(code "$base/api/v1/calendar")" = 200 ] \
     && as_admin -X PUT -H 'Content-Type: application/json' -d '{"group":"user"}' -o /dev/null "$base/api/v1/users/verify@example.com" \
     && [ "$(code "$rq/mine")" = 200 ]; then
    info "  groups: the deployment's admin, users, and a guest who may only browse"
  else
    warn "  groups: admin, user or guest don't hold"; rc=1
  fi
  # Age restriction (standalone plugin): give verify@ (a user) a limit of
  # their own: what's rated for everyone. verify@ sees only that, and the
  # admin still sees what's unrated or older too. Then the limit is
  # removed. Only verify@'s own limit is touched, and against the version
  # read first: on a kept stack, limits set by an admin stay as they were.
  # A plugin acting for an admin has their everyday permissions only, until
  # an admin approves what it declares: age restriction and requests list
  # the users (manage_users).
  local acting
  for acting in age-restriction palantarr-requests; do
    as_admin -X PUT -H 'Content-Type: application/json' -d '{"approved":true}' -o /dev/null \
      "$base/api/v1/broker/grants/$acting/acts-with.manage_users" \
      || { warn "  approving $acting's manage_users failed"; rc=1; }
  done
  local ar="$base/api/v1/plugins/age-restriction/app/limits" limited=0 version=""
  version="$(as_admin "$ar" | sed -n -E 's/.*"version":([0-9]+).*/\1/p')"
  local set=""
  set="$(as_admin -X POST -H 'Content-Type: application/json' \
    -d "{\"scope\":\"user\",\"id\":\"verify@example.com\",\"version\":${version:-0},\"limit\":{\"max_age\":0,\"hide_unrated\":true}}" "$ar" || true)"
  local seen; seen="$(mktemp -d)"
  as_user "$base/api/v1/library/page?limit=500" > "$seen/user.json" || true
  as_admin "$base/api/v1/library/page?limit=500" > "$seen/admin.json" || true
  if [ -n "$set" ] && within_limit "$seen/user.json" "$seen/admin.json"; then
    limited=1
  fi
  rm -rf "$seen"
  version="$(printf '%s' "$set" | sed -n -E 's/.*"version":([0-9]+).*/\1/p')"
  [ -n "$version" ] && as_admin -X POST -H 'Content-Type: application/json' \
    -d "{\"scope\":\"user\",\"id\":\"verify@example.com\",\"version\":$version,\"limit\":null}" -o /dev/null "$ar" || true
  if [ "$limited" = 1 ] && ! as_user "$base/api/v1/library/page?limit=500" | grep -q '"rows":\[\]'; then
    info "  age restriction: a user's limit held (they saw only what's rated for them); removed"
  else
    warn "  age restriction: verify@'s limit didn't hold"; rc=1
  fi
  # Plugin settings: the admin stores demo-books' caption and a secret; the
  # secret never comes back; the plugin fetches both on its next heartbeat.
  local ps="$base/api/v1/plugins/demo-books/settings" stored=""
  stored="$(as_admin -X PUT -H 'Content-Type: application/json' \
    -d '{"values":{"wantedCaption":"verify","catalogueKey":"verify-secret-value"}}' "$ps" || true)"
  for i in $(seq 1 45); do
    as_user "$base/api/v1/fills/demo-books/wanted" | grep -q '"caption":"verify · key set"' && break
    sleep 1
  done
  if printf '%s' "$stored" | grep -q '"id":"catalogueKey"' && ! printf '%s' "$stored" | grep -q 'verify-secret-value' \
     && as_user "$base/api/v1/fills/demo-books/wanted" | grep -q '"caption":"verify · key set"' \
     && [ "$(code -X PUT -H 'Content-Type: application/json' -d '{"values":{"wantedCaption":"no"}}' "$ps")" = 403 ]; then
    info "  plugin settings: stored by the admin, a secret kept back, fetched by the plugin"
  else
    warn "  plugin settings: didn't reach the plugin ($stored)"; rc=1
  fi
  as_admin -X PUT -H 'Content-Type: application/json' -d '{"values":{"wantedCaption":null,"catalogueKey":null}}' -o /dev/null "$ps" || true
  if curl -fsS -H "X-Auth-Request-Email: admin@example.com" -H "X-Palantarr-Login: $LOGIN_SECRET" "$base/api/v1/settings" | grep -q '"start_page":"calendar"' \
     && as_user "$base/api/v1/settings" | grep -qx '{}'; then
    info "  settings: seeded, and per user"
  else
    warn "  settings: not seeded, or not per user"; rc=1
  fi
  # The admin commands, in the server's pod: a read-only root, /data writable.
  if [ "$(k exec deploy/palantarr-server -- palantarr-server backup - 2>/dev/null | head -c 15)" = "SQLite format 3" ] \
     && k exec deploy/palantarr-server -- palantarr-server check >/dev/null 2>&1; then
    info "  backup and check: run in the server's pod"
  else
    warn "  backup and check: failed in the server's pod"; rc=1
  fi
  # Observability: when the local LGTM stack is deployed, assert that a traced
  # calendar call reaches Tempo (spanning server + plugin), Prometheus/Mimir,
  # and Loki.
  if [ "$OBSERVABILITY" = "true" ]; then
    local tid tp lgtm_log lgtm_pf tempo_p prom_p loki_p
    tid="$(printf '%016x%016x' "$RANDOM$RANDOM" "$RANDOM$RANDOM" | cut -c1-32)"
    tp="00-${tid}-00f067aa0ba902b7-01"
    as_user -H "traceparent: $tp" "$base/api/v1/calendar" >/dev/null
    lgtm_log="$(mktemp)"
    forward_bg "$lgtm_log" deploy/otel-lgtm :3200 :9090 :3100
    lgtm_pf=$!
    tempo_p="" prom_p="" loki_p=""
    for i in $(seq 1 30); do
      tempo_p="$(sed -n -E 's#.*127\.0\.0\.1:([0-9]+) -> 3200.*#\1#p' "$lgtm_log" | head -1)"
      prom_p="$(sed -n -E 's#.*127\.0\.0\.1:([0-9]+) -> 9090.*#\1#p' "$lgtm_log" | head -1)"
      loki_p="$(sed -n -E 's#.*127\.0\.0\.1:([0-9]+) -> 3100.*#\1#p' "$lgtm_log" | head -1)"
      [ -n "$tempo_p" ] && [ -n "$prom_p" ] && [ -n "$loki_p" ] && break
      sleep 0.5
    done
    local trace_ok=0 metric_ok=0 log_ok=0
    if [ -n "$tempo_p" ] && [ -n "$prom_p" ] && [ -n "$loki_p" ]; then
      for i in $(seq 1 20); do
        if [ "$trace_ok" = 0 ]; then
          local tr; tr="$(curl -fsS "http://127.0.0.1:$tempo_p/api/traces/$tid" 2>/dev/null || true)"
          if printf '%s' "$tr" | grep -q 'palantarr-server' && printf '%s' "$tr" | grep -q 'demo-books'; then
            trace_ok=1
          fi
        fi
        if [ "$metric_ok" = 0 ] && curl -fsS "http://127.0.0.1:$prom_p/api/v1/query?query=palantarr_http_requests_total" 2>/dev/null | grep -q 'palantarr_http_requests_total'; then
          metric_ok=1
        fi
        if [ "$log_ok" = 0 ] && curl -fsSG --data-urlencode 'query={service_name="palantarr-server"}' "http://127.0.0.1:$loki_p/loki/api/v1/query_range" 2>/dev/null | grep -q 'palantarr-server'; then
          log_ok=1
        fi
        [ "$trace_ok" = 1 ] && [ "$metric_ok" = 1 ] && [ "$log_ok" = 1 ] && break
        sleep 2
      done
    fi
    kill "$lgtm_pf" 2>/dev/null || true
    rm -f "$lgtm_log"
    if [ "$trace_ok" = 1 ] && [ "$metric_ok" = 1 ] && [ "$log_ok" = 1 ]; then
      info "  observability: trace in Tempo (server + plugin), metrics in Prometheus/Mimir, logs in Loki"
    else
      warn "  observability: incomplete (trace=$trace_ok metric=$metric_ok log=$log_ok)"; rc=1
    fi
  fi
  server_forward_stop
  if [ "$persist" = persist ]; then
    # A setting written and backed up, changed, the backup restored, the
    # pod replaced: the backed-up setting read back.
    local backup
    backup="$(mktemp)"
    server_forward_start
    as_user -X PUT -H 'Content-Type: application/json' -d '{"start_page":"doctor"}' \
      "$SERVER/api/v1/settings" >/dev/null || rc=1
    k exec deploy/palantarr-server -- palantarr-server backup - >"$backup" 2>/dev/null || rc=1
    as_user -X PUT -H 'Content-Type: application/json' -d '{"start_page":"calendar"}' \
      "$SERVER/api/v1/settings" >/dev/null || rc=1
    server_forward_stop
    k exec -i deploy/palantarr-server -- palantarr-server restore - <"$backup" >/dev/null 2>&1 \
      || { warn "  restore: failed in the server's pod"; rc=1; }
    rm -f "$backup"
    k rollout restart deploy/palantarr-server >/dev/null
    k rollout status deploy/palantarr-server --timeout=120s >/dev/null
    server_forward_start
    if as_user "$SERVER/api/v1/settings" | grep -q '"start_page":"doctor"'; then
      info "  a backup restored, and settings survive the server's pod being replaced"
    else
      warn "  the backup wasn't restored, or settings were lost when the server's pod was replaced"; rc=1
    fi
    # The registry is in memory: the new server asks each plugin it knew
    # to register, so each is back within about 10 s of it answering, and
    # nothing's missing from the calendar.
    if plugins_registered "$SERVER" 10; then
      info "  every plugin registered again with the new server within 10 s"
    else
      warn "  not every plugin came back within 10 s of the server restarting"; rc=1
    fi
    cal="$(as_user "$SERVER/api/v1/calendar")"
    failing="$(calendar_failing "$cal" "$(as_user "$SERVER/api/v1/doctor")")"
    if [ -z "$failing" ]; then
      info "  calendar after the restart: no plugin failures"
    else
      warn "  calendar after the restart reports failures: $cal"; rc=1
    fi
    server_forward_stop
  fi
  return "$rc"
}

# Forwards the ingress controller to 127.0.0.1:$HTTP_PORT and leaves it running
# (`down` stops it), so http://palantarr.localhost works with no tunnel, admin
# rights or hosts-file edits.
forward_start() {
  if curl -fs -o /dev/null --max-time 2 -H "Host: $HOST" "http://127.0.0.1:$HTTP_PORT/healthz" 2>/dev/null; then return 0; fi
  if [ -f "$FORWARD_PIDFILE" ] && kill -0 "$(cat "$FORWARD_PIDFILE")" 2>/dev/null; then return 0; fi
  nohup kubectl --context "$PROFILE" -n "$INGRESS_NS" port-forward "svc/$INGRESS_SVC" \
    "$HTTP_PORT:80" --address 127.0.0.1 >"$FORWARD_LOG" 2>&1 &
  echo $! >"$FORWARD_PIDFILE"
  disown 2>/dev/null || true
  local i
  for i in $(seq 1 20); do
    curl -fs -o /dev/null --max-time 2 -H "Host: $HOST" "http://127.0.0.1:$HTTP_PORT/healthz" && return 0
    sleep 0.5
  done
  return 1
}

forward_stop() {
  [ -f "$FORWARD_PIDFILE" ] || return 0
  kill "$(cat "$FORWARD_PIDFILE")" 2>/dev/null || true
  rm -f "$FORWARD_PIDFILE"
}

url() { [ "$HTTP_PORT" = 80 ] && echo "http://$HOST" || echo "http://$HOST:$HTTP_PORT"; }

# The local stack's login (deploy/helm/palantarr/ci/minikube-values.yaml).
LOGIN_EMAIL=admin@example.com
LOGIN_PASSWORD=password

# The browser specs (tests/e2e: the stack's and each plugin's), signed in
# through the ingress as its users; a failure's trace is in tests/e2e/results.
assert_browser() {
  if "$HERE/tests/e2e/run.sh" "$(url)"; then info "  the browser specs pass"; return 0; fi
  warn "  browser specs failed: tests/e2e/results/report"
  if grep -qv "^Forwarding\|^Handling" "$FORWARD_LOG" 2>/dev/null; then
    warn "  the port-forward said: $(grep -v "^Forwarding\|^Handling" "$FORWARD_LOG" | tail -n 5)"
  fi
  return 1
}

# Logs in the way a browser does, through the ingress: an anonymous request
# is sent to log in, the Dex form takes the password, and the API then knows
# the user.
assert_login() {
  local base jar code form rc=0
  base="$(url)"
  jar="$(mktemp)"
  code="$(curl -s -o /dev/null -w '%{http_code}' "$base/api/v1/me")"
  if [ "$code" = 302 ]; then info "  anonymous requests are sent to log in"; else warn "  anonymous /api/v1/me: HTTP $code, expected 302"; rc=1; fi
  # Follow the redirects to Dex's login form, then post the form there.
  form="$(curl -s -L -c "$jar" -b "$jar" -o /dev/null -w '%{url_effective}' "$base/")"
  curl -s -L -c "$jar" -b "$jar" -o /dev/null \
    --data-urlencode "login=$LOGIN_EMAIL" --data-urlencode "password=$LOGIN_PASSWORD" "$form"
  if curl -s -b "$jar" "$base/api/v1/me" | grep -q "\"id\":\"$LOGIN_EMAIL\""; then
    info "  logged in through Dex: the API knows $LOGIN_EMAIL"
  else
    warn "  login through Dex failed (form: $form)"; rc=1
  fi
  # The user's headers a client sends never reach the server: signed in,
  # another's email and a picture of its own are replaced or removed; signed
  # out, they don't get past the login.
  local me forged=(-H 'X-Auth-Request-Email: verify@example.com' -H 'X-Auth-Request-Picture: https://forged.example/me.png')
  me="$(curl -s -b "$jar" "${forged[@]}" "$base/api/v1/me")"
  code="$(curl -s -o /dev/null -w '%{http_code}' "${forged[@]}" "$base/api/v1/me")"
  if [[ "$me" == *"\"id\":\"$LOGIN_EMAIL\""* && "$me" != *forged.example* ]] && [ "$code" = 302 ]; then
    info "  a user's headers sent by a client don't reach the server"
  else
    warn "  a user's headers sent by a client got through (signed in: ${me:0:200}; signed out: HTTP $code)"; rc=1
  fi
  # What's open goes past the login to the server: a grant URL, which the
  # server refuses itself when it doesn't know the grant.
  if curl -s -w ' %{http_code}' "$base/api/v1/asset-grants/unknown" | grep -q 'unknown or expired asset grant.* 404$' \
    && curl -s -w ' %{http_code}' "$base/api/v1/session-grants/unknown" | grep -q 'unknown or ended session.* 404$'; then
    info "  grant URLs reach the server without the login"
  else
    warn "  a grant URL didn't reach the server: $(curl -s -w ' HTTP %{http_code}' "$base/api/v1/asset-grants/unknown" | head -c 200)"; rc=1
  fi
  if curl -s -b "$jar" "$base/api/v1/settings" | grep -q '"start_page":"calendar"'; then
    info "  signed in, $LOGIN_EMAIL has their seeded settings"
  else
    warn "  signed in, $LOGIN_EMAIL's seeded settings are missing"; rc=1
  fi
  if [ "$WITH_DEMOS" = 0 ]; then
    :
  elif curl -s -b "$jar" "$base/api/v1/calendar" | grep -q '"plugin":"demo-books"'; then
    info "  the signed-in calendar carries the demo plugins"
  else
    warn "  the signed-in calendar is missing the demo plugins"; rc=1
  fi
  # The CLI's own login (auth.bearerTokens): a device code from Dex, approved through
  # Dex's pages as a browser would, then its ID token taken as a bearer.
  local dev dcode ucode tok id_token djar
  djar="$(mktemp)"
  dev="$(curl -s -d client_id=palantarr-cli --data-urlencode 'scope=openid email profile offline_access' "$base/dex/device/code")"
  # (Dex answers in indented JSON: a space after each colon.)
  dcode="$(sed -n 's/.*"device_code": *"\([^"]*\)".*/\1/p' <<<"$dev")"
  ucode="$(sed -n 's/.*"user_code": *"\([^"]*\)".*/\1/p' <<<"$dev")"
  form="$(curl -s -L -c "$djar" -b "$djar" -o /dev/null -w '%{url_effective}' \
    --data-urlencode "user_code=$ucode" "$base/dex/device/auth/verify_code")"
  curl -s -L -c "$djar" -b "$djar" -o /dev/null \
    --data-urlencode "login=$LOGIN_EMAIL" --data-urlencode "password=$LOGIN_PASSWORD" "$form"
  tok="$(curl -s -d grant_type=urn:ietf:params:oauth:grant-type:device_code -d "device_code=$dcode" \
    -d client_id=palantarr-cli "$base/dex/token")"
  id_token="$(sed -n 's/.*"id_token": *"\([^"]*\)".*/\1/p' <<<"$tok")"
  if [ -n "$id_token" ] && curl -s -H "Authorization: Bearer $id_token" "$base/api/v1/me" | grep -q "\"id\":\"$LOGIN_EMAIL\""; then
    info "  the CLI's login: a device code approved in Dex, its ID token taken as a bearer"
  else
    warn "  the CLI's login failed (device: ${dev:0:160}; form: $form; token: ${tok:0:160})"; rc=1
  fi
  rm -f "$djar"
  # An e-reader's sign-in (auth.basicAuth; none behind a Gateway):
  # challenged for a password, let in with one, and a browser's session
  # still lets in there too. (The demo book has no downloads, so a user
  # gets 501; the server refuses one without a user with 401.)
  local reader="$base/api/v1/downloads/demo-books/book/b1/assets"
  if [ "$WITH_DEMOS" = 0 ] || [ "$GATEWAY" = 1 ]; then
    :
  elif curl -s -o /dev/null -D - "$reader" | tr -d '\r' | grep -qi '^www-authenticate: basic' \
    && [ "$(curl -s -o /dev/null -w '%{http_code}' -u "$LOGIN_EMAIL:wrong" "$reader")" = 401 ] \
    && [ "$(curl -s -o /dev/null -w '%{http_code}' -u "$LOGIN_EMAIL:$LOGIN_PASSWORD" "$reader")" = 501 ] \
    && [ "$(curl -s -b "$jar" -o /dev/null -w '%{http_code}' "$reader")" = 501 ]; then
    info "  e-readers sign in with a password; browsers with their session"
  else
    warn "  the e-reader sign-in failed at $reader"; rc=1
  fi
  # The web app: the app page at /, its version stamp, the bundled docs
  # (a subfolder page proves it wasn't a flat copy), and a plugin-contributed doc.
  local missing=() doc code
  curl -s -b "$jar" "$base/" | grep -q 'src="app.js"' || missing+=("the app page")
  curl -s -b "$jar" "$base/env.js" | grep -q "$BUILD_STAMP" || missing+=("its stamp $BUILD_STAMP")
  curl -s -b "$jar" -H 'Accept-Encoding: gzip' -o /dev/null -D - "$base/app.js" | grep -qi '^content-encoding: gzip' ||
    missing+=("app.js compressed")
  # The files served are this checkout's, whatever the stamp says.
  local file
  for file in app.js linear.css lib/api.js lib/docs.js; do
    cmp -s <(curl -s -b "$jar" "$base/$file" | tr -d '\r') <(tr -d '\r' <"$HERE/web/$file") || missing+=("this build's $file")
  done
  for doc in assets/docs/administering/plugins.md "api/v1/plugins/${RELEASED[0]}/docs/README.md"; do
    code="$(curl -s -b "$jar" -o /dev/null -w '%{http_code}' "$base/$doc")"
    [ "$code" = 200 ] || missing+=("/$doc ($code)")
  done
  if [ ${#missing[@]} = 0 ]; then
    info "  the web app is served, compressed, stamped $BUILD_STAMP, with its docs"
  else
    warn "  the web app is missing: ${missing[*]}"; rc=1
  fi
  rm -f "$jar"
  return "$rc"
}

# The dev stack's real media (MEDIA_SEED), through the server as its
# admin: every running plugin's grants approved (no screen waits on an
# admin), the loop's settings stored where they're lacking, and each title
# requested (one needing a plugin that isn't running or has no settings
# given is skipped, and says so). `up` then says what's held yet
# and goes on (fetching takes its time); with `wait` (verify), each title
# must be in its plugin's library, available, within the seed's bound. The
# media volume is kept, so what's held already is there at once.
assert_media() {
  local rc=0 how="${1:-look}" media=(node "$HERE/.github/scripts/lib/media.mjs") began=$SECONDS
  read_login_secret
  server_forward_start
  info "  media: requesting the dev stack's real media"
  # A title refused is said, and the rest still looked for.
  LOGIN_SECRET="$LOGIN_SECRET" "${media[@]}" seed "$SERVER" "$LOGIN_EMAIL" "$MEDIA_SEED" || rc=1
  if LOGIN_SECRET="$LOGIN_SECRET" "${media[@]}" "$how" "$SERVER" "$LOGIN_EMAIL" "$MEDIA_SEED" && [ "$rc" = 0 ]; then
    info "  media: every title requested is in its plugin's library, available ($((SECONDS - began)) s)"
  elif [ "$how" = look ]; then
    info "  media: the rest are on their way (above)"
  else
    warn "  media: not every title requested is held (above, $((SECONDS - began)) s)"; rc=1
  fi
  server_forward_stop
  return "$rc"
}

up() {
  EVERY_PLUGIN=1
  media_plugins
  deploy
  info "checking the stack"
  local ok=1
  read_login_secret
  server_forward_start
  assert_core || ok=0
  server_forward_stop
  assert_media || ok=0
  if forward_start; then
    assert_login || ok=0
    info "up: $(url)  (log in as $LOGIN_EMAIL / $LOGIN_PASSWORD)"
    if [ "$OBSERVABILITY" = "true" ]; then
      info "grafana: http://grafana.$HOST  (admin / admin)"
    fi
    [ -n "${PALANTARR_NO_OPEN:-}" ] || open_url "$(url)"
  else
    warn "couldn't forward the ingress to 127.0.0.1:$HTTP_PORT (in use?); set PALANTARR_HTTP_PORT and re-run"
  fi
  [ "$ok" = 1 ] || warn "the stack is up but not all checks passed (above)"
}

# What a pod with `labels` (or none) gets from `url` inside the namespace:
# an HTTP status, "blocked" when the connection doesn't get through (curl
# reports 000 for a timeout), or "unread" when the pod never said, which is
# neither. Read from its log once it's done: attached to, a pod this short
# is often gone before a word of it is read.
probe() { # labels, url, namespace (this one's by default)
  local labels="$1" url="$2" ns="${3:-$NS}" name="np-probe-$RANDOM$RANDOM" code="" i
  k -n "$ns" run "$name" --image=curlimages/curl:8.11.1@sha256:c1fe1679c34d9784c1b0d1e5f62ac0a79fca01fb6377cdd33e90473c6f9f9a69 --restart=Never --quiet \
    ${labels:+--labels="$labels"} --command -- curl -sk -o /dev/null -w 'code=%{http_code}' -m 5 "$url" >/dev/null 2>&1 || true
  for ((i = 0; i < 180; i++)); do
    case "$(k -n "$ns" get pod "$name" -o jsonpath='{.status.phase}' 2>/dev/null || true)" in Succeeded|Failed) break ;; esac
    sleep 1
  done
  code="$(k -n "$ns" logs "$name" 2>/dev/null | grep -oE 'code=[0-9]{3}' | head -n 1 | cut -d= -f2 || true)"
  k -n "$ns" delete pod "$name" --wait=false >/dev/null 2>&1 || true
  case "$code" in '') echo unread ;; 000) echo blocked ;; *) echo "$code" ;; esac
}

# The NetworkPolicies, from inside the cluster, where they're enforced: what
# an unlabelled pod can't reach, what the release's own pods may, and what
# each component may.
assert_network() {
  if ! kubectl --context "$PROFILE" -n kube-system get pods -o name 2>/dev/null | grep -Eq 'calico-node|cilium'; then
    info "  NetworkPolicy: not enforced on this cluster's network plugin, so not checked (see the top of this script)"
    return 0
  fi
  local rc=0 got server="http://palantarr-server" plugin="http://palantarr-plugin-demo-books:8080/v1/manifest"
  # Each as a component its policy selects (a release: the plugin chart's demo-books).
  local as_plugin="app.kubernetes.io/part-of=palantarr,app.kubernetes.io/component=plugin,app.kubernetes.io/instance=palantarr-plugin-demo-books"
  local as_web="app.kubernetes.io/instance=palantarr,app.kubernetes.io/component=web"
  local as_server="app.kubernetes.io/part-of=palantarr,app.kubernetes.io/instance=palantarr,app.kubernetes.io/component=server"
  local elsewhere="http://ingress-nginx-controller.ingress-nginx.svc/" ingress_ns=ingress-nginx
  [ "$INGRESS" = traefik ] && elsewhere="http://traefik.traefik.svc/" ingress_ns=traefik
  [ "$GATEWAY" = 1 ] && elsewhere="http://public.gateway-system.svc/" ingress_ns=gateway-system
  expect() {
    local what="$1" want="$2" labels="$3" url="$4"
    got="$(probe "$labels" "$url" "${5:-}")"
    # What should get through is tried twice: the outside world drops a
    # connection now and then. What should be blocked is only asked again
    # when its pod said nothing.
    if [ "$got" = unread ] || { [ "$want" = open ] && [ "$got" = blocked ]; }; then got="$(probe "$labels" "$url" "${5:-}")"; fi
    case "$want:$got" in
      blocked:blocked) info "  NetworkPolicy: $what: blocked" ;;
      open:2??) info "  NetworkPolicy: $what: let through" ;;
      *) warn "  NetworkPolicy: $what: got '$got', wanted $want"; rc=1 ;;
    esac
  }
  expect "an unlabelled pod to the server's app port" blocked "" "$server:8080/api/v1/health"
  expect "an unlabelled pod to the server's plugin port" blocked "" "$server:8081/api/v1/health"
  expect "an unlabelled pod to a plugin" blocked "" "$plugin"
  expect "an unlabelled pod to the web app" blocked "" "http://palantarr-web:8080/"
  expect "another pod in the ingress controller's namespace to the web app" blocked "" \
    "http://palantarr-web.$NS.svc:8080/" "$ingress_ns"
  expect "a plugin to the server's app port" blocked "$as_plugin" "$server:8080/api/v1/health"
  expect "a plugin to the server's plugin port" open "$as_plugin" "$server:8081/api/v1/health"
  expect "the web app to the server's app port" open "$as_web" "$server:8080/api/v1/health"
  expect "the server to a plugin" open "$as_server" "$plugin"
  expect "a plugin to the public internet, by name through the cluster's DNS" open "$as_plugin" "http://example.com/"
  expect "a plugin to another namespace" blocked "$as_plugin" "$elsewhere"
  expect "a plugin to the Kubernetes API" blocked "$as_plugin" "https://kubernetes.default.svc/version"
  expect "a plugin to the web app" blocked "$as_plugin" "http://palantarr-web:8080/"
  # The release's own pods are refused what no policy allows; another app's,
  # sharing the namespace, keep to their own policies.
  local as_release="app.kubernetes.io/instance=palantarr"
  expect "a pod of the release no policy allows to the public internet" blocked "$as_release" "http://example.com/"
  expect "a pod of the release no policy allows to another namespace" blocked "$as_release" "$elsewhere"
  expect "another app's pod in the namespace to the public internet" open "" "http://example.com/"
  return "$rc"
}

# The pods of the plugins that need more, each only its own, for
# assert_installer (whose expect, sent, pods and rc these are).
installer_needs() {
  local id known roomy
  known="$(node -e 'console.log(Object.keys(JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")).by_id).join(" "))' "$pods")"
  for id in $known; do
    expect "$id's pod, with what the chart gives it" allowed "$(sent "$id")"
    expect "another plugin's pod with what $id is given" refused "$(sent check "" "$id")"
    expect "$id's pod, plain" allowed "$(sent "$id" "" check)"
  done
  # One given folders and shared memory, whichever it is.
  roomy="$(node -e 'console.log(Object.entries(JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")).by_id).find(([, objects]) =>
    objects.some((o) => o.spec?.template?.spec.volumes?.filter((v) => v.emptyDir).length > 1))?.[0] ?? "")' "$pods")"
  [ -n "$roomy" ] || { warn "  installer: no plugin is given folders and shared memory to try"; rc=1; }
  expect "a plugin's pod with another claim as its media" refused "$(sent shelf 'pod.volumes.find((v) => v.persistentVolumeClaim).persistentVolumeClaim.claimName = "palantarr-server-data"')"
  expect "a plugin's pod with its media as another user" refused "$(sent shelf 'pod.securityContext.runAsUser = 1001')"
  expect "a pod labelled as $roomy, named otherwise" refused "$(sent "$roomy" '
    d.metadata.name = "palantarr-plugin-check";
    c.env.filter((e) => e.valueFrom).forEach((e) => (e.valueFrom.secretKeyRef.name = d.metadata.name))')"
  expect "a pod named like $roomy, labelled otherwise" refused "$(sent "$roomy-2" "" "$roomy")"
  expect "$roomy's pod with a smaller limit" allowed "$(sent "$roomy" 'c.resources.limits.memory = "100Mi"; c.resources.requests.memory = "1Mi"')"
  expect "$roomy's pod with a size written otherwise" allowed "$(sent "$roomy" 'pod.volumes.forEach((v) => (v.emptyDir.sizeLimit = v.emptyDir.sizeLimit.replace(/^(\d+)Gi$/, (_, n) => `${n * 1024}Mi`)))')"
  expect "$roomy's pod with more memory" refused "$(sent "$roomy" 'c.resources.limits.memory = "64Gi"')"
  expect "$roomy's pod with no limit" refused "$(sent "$roomy" 'delete c.resources.limits')"
  expect "$roomy's pod with a device" refused "$(sent "$roomy" 'c.resources.limits["example.com/gpu"] = "1"')"
  expect "$roomy's pod with a bigger folder" refused "$(sent "$roomy" 'pod.volumes[0].emptyDir.sizeLimit = "64Gi"')"
  expect "$roomy's pod with a folder of no size" refused "$(sent "$roomy" 'delete pod.volumes[0].emptyDir.sizeLimit')"
  expect "$roomy's pod with the host as its folder" refused "$(sent "$roomy" 'pod.volumes[0] = { name: pod.volumes[0].name, hostPath: { path: "/" } }')"
  expect "$roomy's pod with a claim as its folder" refused "$(sent "$roomy" 'pod.volumes[0] = { name: pod.volumes[0].name, persistentVolumeClaim: { claimName: "palantarr-server-data" } }')"
  expect "$roomy's pod with one more folder" refused "$(sent "$roomy" 'pod.volumes.push({ name: "more", emptyDir: { sizeLimit: "1Mi" } })')"
  expect "$roomy's pod with a folder elsewhere" refused "$(sent "$roomy" 'c.volumeMounts[0].mountPath = "/etc"')"
  expect "$roomy's pod with a second container" refused "$(sent "$roomy" 'pod.containers.push({ ...c, name: "more" })')"
  expect "$roomy's pod in another group" refused "$(sent "$roomy" 'pod.securityContext.supplementalGroups = [44]')"
  expect "$roomy's pod by another runtime" refused "$(sent "$roomy" 'pod.runtimeClassName = "other"')"
  expect "a pod with more memory than any other plugin's" refused "$(sent check 'c.resources.limits.memory = "1Gi"')"
}

# The plugin installer's admission policy, live: its rules rendered into the
# namespace for a release named `installer`, and what it would send tried as
# its account (a server-side dry run, so nothing starts).
assert_installer() {
  local rc=0 sa="installer-palantarr-server" digest="@sha256:$(printf '0%.0s' {1..64})"
  local own='"app.kubernetes.io/instance":"installer","app.kubernetes.io/component":"plugin","palantarr.io/plugin":"check"'
  local managed='"labels":{"palantarr.dev/managed-by":"kubernetes-installer",'"$own"'}'
  local image="ghcr.io/palantarr/images/palantarr-plugin-check$digest"
  # One given the media volume, with whose files' owner it runs as.
  local given=(--set server.kubernetesInstaller.enabled=true --set 'plugins.media.plugins={shelf}' --set plugins.media.existingClaim=media
    --set plugins.media.runAsUser=1000 --set plugins.media.runAsGroup=1000)
  helm template installer "$HERE/deploy/helm/palantarr" -n "$NS" "${given[@]}" \
    --show-only templates/rbac.yaml | k apply -f - >/dev/null || { warn "  installer: its policy didn't apply"; return 1; }
  pod() { # extra pod-spec fields, extra container fields
    printf '{"apiVersion":"apps/v1","kind":"Deployment","metadata":{"name":"palantarr-plugin-check",%s},"spec":{"selector":{"matchLabels":{%s}},"template":{"metadata":{"labels":{%s}},"spec":{"automountServiceAccountToken":false,"securityContext":{"runAsNonRoot":true,"seccompProfile":{"type":"RuntimeDefault"}},%s"containers":[{"name":"plugin","image":"%s",%s"resources":{"limits":{"memory":"64Mi"}},"securityContext":{"allowPrivilegeEscalation":false}}]}}}}' "$managed" "$own" "$own" "${1:-}" "$image" "${2:-}"
  }
  svc() { # extra service-spec fields
    printf '{"apiVersion":"v1","kind":"Service","metadata":{"name":"check",%s},"spec":{%s"selector":{%s},"ports":[{"port":80}]}}' "$managed" "${1:-}" "$own"
  }
  secret() { # a container's env reading a Secret's key
    printf '"env":[{"name":"T","valueFrom":{"secretKeyRef":{"name":"%s","key":"%s"}}}],' "$1" "$2"
  }
  expect() { # what, allowed|refused, manifest
    local got=allowed why wrong
    [ -n "$3" ] || { warn "  installer: $1: no manifest to try"; rc=1; return; }
    why="$(k --as="system:serviceaccount:$NS:$sa" create --dry-run=server -f - <<<"$3" 2>&1)" || {
      # One the release already has was let through; any other failure than a
      # refusal says nothing of the policy.
      wrong="$(grep -v -e ' created (server dry run)$' -e '(AlreadyExists)' <<<"$why" || true)"
      [ -z "$wrong" ] || { grep -qiE 'denied request|forbidden' <<<"$wrong" && got=refused || got="neither, it failed"; }
    }
    [ "$got" = "$2" ] && info "  installer: $1: $got" || { warn "  installer: $1: $got, wanted $2 ($why)"; rc=1; }
  }
  # A new policy, and the account's role, take a moment to be enforced:
  # until a plugin pod gets through and one on the host's network doesn't.
  local tries=0
  as_installer() { k --as="system:serviceaccount:$NS:$sa" create --dry-run=server -f - <<<"$1" >/dev/null 2>&1; }
  until as_installer "$(pod "")" && ! as_installer "$(pod '"hostNetwork":true,')"; do
    tries=$((tries + 1)); [ "$tries" -lt 60 ] || break; sleep 2
  done
  expect "a plugin pod" allowed "$(pod "")"
  # What the installer really sends: the chart's plugin pods, filled in.
  # In a file: too long to be an argument on Windows.
  local pods
  pods="$(mktemp)"
  helm template installer "$HERE/deploy/helm/palantarr" -n "$NS" "${given[@]}" \
    --show-only templates/plugins.yaml | k create --dry-run=client -f - -o jsonpath='{.data.pod\.json}' >"$pods"
  sent() { # a plugin's id, JavaScript changing d (its Deployment), whose pod it's sent (its own): every object
    node -e '
      const [pods, id, of, image] = process.argv.slice(1);
      const { any, by_id } = JSON.parse(require("fs").readFileSync(pods, "utf8"));
      const values = { __ID__: id, __NAME__: `palantarr-plugin-${id}`, __IMAGE__: image, __VERSION__: "1", __TOKEN__: `${id}.x` };
      const items = JSON.parse(JSON.stringify(by_id[of] ?? any).replace(/__[A-Z]+__/g, (p) => values[p]));
      const d = items.find((o) => o.kind === "Deployment"), pod = d.spec.template.spec, [c] = pod.containers;
      '"${2:-}"';
      console.log(JSON.stringify({ apiVersion: "v1", kind: "List", items }));
    ' "$pods" "$1" "${3:-$1}" "$image"
  }
  expect "the chart's plugin pod, every object of it" allowed "$(sent check)"
  installer_needs
  expect "a pod it doesn't manage" refused "$(pod "" | sed "s|$managed|\"labels\":{}|")"
  expect "a pod with an API token" refused "$(pod "" | sed 's/"automountServiceAccountToken":false,//')"
  expect "a pod as another service account" refused "$(pod '"serviceAccountName":"'"$sa"'",')"
  expect "a pod on the host's network" refused "$(pod '"hostNetwork":true,')"
  expect "a pod mounting the host" refused "$(pod '"volumes":[{"name":"h","hostPath":{"path":"/"}}],')"
  expect "a pod reading its own token" allowed "$(pod "" "$(secret palantarr-plugin-check plugin-token)")"
  expect "a pod reading another plugin's token" refused "$(pod "" "$(secret palantarr-plugin-other plugin-token)")"
  expect "a pod reading the token key" refused "$(pod "" "$(secret installer-palantarr-plugin-token-key plugin-token-key)")"
  expect "a pod reading another Secret" refused "$(pod "" "$(secret installer-palantarr-oauth2-proxy cookie-secret)")"
  expect "a pod reading a whole Secret" refused "$(pod "" '"envFrom":[{"secretRef":{"name":"anything"}}],')"
  expect "a pod adding a capability" refused "$(pod "" | sed 's/"allowPrivilegeEscalation":false/&,"capabilities":{"add":["NET_RAW"]}/')"
  expect "a pod as root" refused "$(pod "" | sed 's/"runAsNonRoot":true/"runAsNonRoot":false/')"
  expect "a container as root" refused "$(pod "" | sed 's/"allowPrivilegeEscalation":false/&,"runAsUser":0/')"
  expect "a pod on a host port" refused "$(pod "" '"ports":[{"containerPort":8080,"hostPort":8080}],')"
  expect "a pod without seccomp" refused "$(pod "" | sed 's/"RuntimeDefault"/"Unconfined"/')"
  expect "a container without seccomp" refused "$(pod "" | sed 's/"allowPrivilegeEscalation":false/&,"seccompProfile":{"type":"Unconfined"}/')"
  expect "a plugin's token Secret" allowed '{"apiVersion":"v1","kind":"Secret","metadata":{"name":"check",'"$managed"'},"stringData":{"plugin-token":"check.x"}}'
  expect "a Secret it doesn't manage" refused '{"apiVersion":"v1","kind":"Secret","metadata":{"name":"check"},"stringData":{"k":"v"}}'
  expect "a pod by tag, not digest" refused "$(pod "" | sed "s|$digest|:1|")"
  expect "a pod from another registry" refused "$(pod "" | sed 's|ghcr.io/palantarr/|registry.example/|')"
  expect "a pod from a registry named like palantarr's" refused "$(pod "" | sed 's|ghcr.io/palantarr/|ghcr.io/palantarr-other/|')"
  expect "a pod labelled as the server" refused "$(pod "" | sed 's|"app.kubernetes.io/component":"plugin"|"app.kubernetes.io/component":"server"|2; s|"app.kubernetes.io/component":"plugin"|"app.kubernetes.io/component":"server"|2')"
  expect "a plugin service" allowed "$(svc)"
  expect "a service on every node" refused "$(svc '"type":"NodePort",')"
  expect "a service on a load balancer" refused "$(svc '"type":"LoadBalancer",')"
  expect "a service on external IPs" refused "$(svc '"externalIPs":["203.0.113.1"],')"
  expect "a service over the server's pods" refused "$(svc | sed 's|"app.kubernetes.io/component":"plugin"|"app.kubernetes.io/component":"server"|2')"
  netpol() { # JavaScript changing p, the chart's NetworkPolicy
    node -e 'const p = JSON.parse(process.argv[1]).items.find((o) => o.kind === "NetworkPolicy"); '"${1:-}"'; console.log(JSON.stringify(p))' "$(sent check)"
  }
  expect "the chart's network policy" allowed "$(netpol)"
  expect "a network policy over the server's pods" refused "$(netpol 'p.spec.podSelector.matchLabels["app.kubernetes.io/component"] = "server"')"
  expect "a network policy over every pod" refused "$(netpol 'p.spec.podSelector = {}')"
  expect "a network policy open to every pod" refused "$(netpol 'p.spec.ingress[0].from = [{ podSelector: {} }]')"
  expect "a network policy open to an address block" refused "$(netpol 'p.spec.ingress[0].from.push({ ipBlock: { cidr: "10.0.0.0/8" } })')"
  expect "a network policy reaching the cluster" refused "$(netpol 'p.spec.egress.push({ to: [{ ipBlock: { cidr: "10.0.0.0/8" } }] })')"
  expect "a network policy leaving egress open" refused "$(netpol 'p.spec.policyTypes = ["Ingress"]; delete p.spec.egress')"
  expect "a network policy letting DNS out to anywhere" refused "$(netpol 'delete p.spec.egress.find((r) => (r.ports || []).some((x) => x.port === 53)).to')"
  rm -f "$pods"
  return "$rc"
}

# A backup restored onto a new install, in kubernetes.md's order: a setting
# and a plugin secret stored, backed up, and the sealing key saved from its
# Secret; the namespace removed with its volume, then made again, the key's
# Secret first and named (existingSecret), the chart installed, the backup
# restored and the server restarted. The setting is back, `check` opens the
# data and its secrets, and every plugin the chart runs registers. Last: it
# leaves the core chart only.
assert_restore() {
  local rc=0 dir secrets
  dir="$(mktemp -d)"
  server_forward_start
  secrets="$SERVER/api/v1/plugins/demo-books/settings"
  as_user -X PUT -H 'Content-Type: application/json' -d '{"start_page":"search"}' \
    "$SERVER/api/v1/settings" >/dev/null || rc=1
  as_admin -X PUT -H 'Content-Type: application/json' -d '{"values":{"catalogueKey":"verify-restored"}}' \
    "$secrets" >/dev/null || rc=1
  server_forward_stop
  k exec deploy/palantarr-server -- palantarr-server backup - >"$dir/palantarr.db" 2>/dev/null || rc=1
  k get secret palantarr-server -o jsonpath='{.data.secret-key}' | base64 -d >"$dir/secret-key" || rc=1
  [ "$rc" = 0 ] || { warn "  restore onto a new install: no backup or key to restore"; rm -rf "$dir"; return 1; }
  info "  restore onto a new install: namespace $NS removed and made again"
  # In a subshell: the chart's plugins only.
  (
    STACK_PLUGINS=("${BASE[@]}")
    failed() { warn "  restore onto a new install: $1"; exit 1; }
    local pv
    pv="$(k get pvc palantarr-server-data -o jsonpath='{.spec.volumeName}')" || failed "no data volume"
    kubectl --context "$PROFILE" delete namespace "$NS" --wait --timeout=300s >/dev/null || failed "the namespace stayed"
    # Its volume too: a claim of the same name made before it's gone is
    # given the same folder (see reset_if_schema_changed).
    kubectl --context "$PROFILE" wait --for=delete "pv/$pv" --timeout=120s >/dev/null 2>&1 || true
    kubectl --context "$PROFILE" create namespace "$NS" >/dev/null || failed "no namespace"
    k create secret generic palantarr-secret-key --from-file=secret-key="$dir/secret-key" >/dev/null \
      || failed "no Secret of the saved key"
    h upgrade --install palantarr "$CORE_CHART" -f "$VALUES" --set "ingress.host=$HOST" "${STAMP_ARGS[@]}" \
      --set server.secretKey.existingSecret=palantarr-secret-key >/dev/null || failed "the chart didn't install"
    k rollout status deploy/palantarr-server --timeout=180s >/dev/null || failed "the server didn't start"
    k exec -i deploy/palantarr-server -- palantarr-server restore - <"$dir/palantarr.db" >/dev/null 2>&1 \
      || failed "restore failed in the server's pod"
    k rollout restart deploy/palantarr-server >/dev/null
    k rollout status deploy/palantarr-server --timeout=180s >/dev/null || failed "the server didn't restart"
    read_login_secret
    local ok=0 settings
    server_forward_start
    settings="$(as_user "$SERVER/api/v1/settings" || true)"
    [[ "$settings" == *'"start_page":"search"'* ]] || { warn "  restore onto a new install: the setting isn't back"; ok=1; }
    plugins_registered "$SERVER" || { warn "  restore onto a new install: not every plugin registered"; ok=1; }
    server_forward_stop
    k exec deploy/palantarr-server -- palantarr-server check >/dev/null 2>&1 \
      || { warn "  restore onto a new install: check doesn't open the data and its secrets"; ok=1; }
    exit "$ok"
  ) && info "  restore onto a new install: the setting back, check opens its secrets, every plugin registered" || rc=1
  rm -rf "$dir"
  return "$rc"
}

verify_cleanup() {
  info "verify: removing namespace palantarr-verify"
  kubectl --context "$PROFILE" delete namespace palantarr-verify --wait=false >/dev/null 2>&1 || true
  kubectl --context "$PROFILE" delete validatingadmissionpolicy,validatingadmissionpolicybinding \
    palantarr-verify-installer-palantarr-server-plugin-installer >/dev/null 2>&1 || true
  [ "$GATEWAY" = 0 ] || gateway_remove
}

# Envoy Gateway removed after verify --gateway (its pods' memory is the
# node's, beside two stacks): the Gateway first, while its controller is
# there to let its class go; the CRDs stay.
gateway_remove() {
  info "verify: removing Envoy Gateway"
  local kc=(kubectl --context "$PROFILE")
  "${kc[@]}" delete namespace gateway-system --timeout=120s >/dev/null 2>&1 || true
  "${kc[@]}" delete gatewayclass envoy-gateway --timeout=60s >/dev/null 2>&1 || true
  helm --kube-context "$PROFILE" uninstall envoy-gateway -n envoy-gateway-system >/dev/null 2>&1 || true
  "${kc[@]}" delete namespace envoy-gateway-system --wait=false >/dev/null 2>&1 || true
}

verify() {
  local arg fresh=0
  for arg in "$@"; do
    case "$arg" in
      --media) fresh=1 ;;
      --gateway) GATEWAY=1 ;;
      *) die "verify: '$arg'? (--media, --gateway)" ;;
    esac
  done
  # Its media kept on the node between runs, unless asked to start from none.
  [ "$fresh" = 1 ] || MEDIA_CACHE=/data/palantarr-verify-media
  # Through the Gateway, forwarded to a port of its own.
  if [ "$GATEWAY" = 1 ]; then
    INGRESS_NS=gateway-system INGRESS_SVC=public HTTP_PORT="${PALANTARR_HTTP_PORT:-8090}"
    FORWARD_PIDFILE="${TMPDIR:-/tmp}/palantarr-gateway-forward-$PROFILE-$HTTP_PORT.pid"
  fi
  NS="palantarr-verify"
  HOST="palantarr-verify.localhost"   # its own host, beside a running `up`
  # The last run's namespace is removed without waiting: let it finish going.
  kubectl --context "$PROFILE" wait --for=delete "namespace/$NS" --timeout=180s >/dev/null 2>&1 || true
  # Removed however this ends: a failed deploy mustn't leave a second stack
  # running beside the dev one.
  # (Before whatever the lock already does on exit.)
  local prior q="'"
  prior="$(trap -p EXIT)"; prior="${prior#"trap -- $q"}"; prior="${prior%"$q EXIT"}"
  trap "verify_cleanup; $prior" EXIT
  WITH_DEMOS=1
  RELEASED+=("${DEMOS[@]}")
  STACK_PLUGINS+=("${DEMOS[@]}")
  IMAGES+=($(plugin_images "${DEMOS[@]}"))
  media_plugins
  deploy
  info "verify: asserting the stack"
  local rc=0 forwarded=0
  [ -f "$FORWARD_PIDFILE" ] && kill -0 "$(cat "$FORWARD_PIDFILE")" 2>/dev/null && forwarded=1
  assert_stack persist || rc=1
  assert_media wait || rc=1
  assert_network || rc=1
  assert_installer || rc=1
  if forward_start; then
    assert_login || rc=1
    assert_apps || rc=1
    assert_browser || rc=1
  else
    warn "couldn't forward the ingress to 127.0.0.1:$HTTP_PORT: login not checked"; rc=1
  fi
  [ "$forwarded" = 1 ] || forward_stop
  assert_restore || rc=1
  [ "$rc" -eq 0 ] && info "VERIFY PASSED" || die "VERIFY FAILED"
}

down() {
  forward_stop
  if kubectl --context "$PROFILE" get namespace "$NS" >/dev/null 2>&1; then
    info "removing namespace $NS"
    kubectl --context "$PROFILE" delete namespace "$NS" >/dev/null
  fi
  if [ "${1:-}" = "--clean" ]; then
    info "stopping minikube profile '$PROFILE'"
    minikube -p "$PROFILE" stop || true
  fi
}

# Resumes an existing minikube profile (without rebuilding images or touching
# data) and reopens the ingress port-forward.
start_stack() {
  require docker minikube kubectl
  if ! cluster_running; then
    info "starting minikube profile '$PROFILE'"
    minikube start -p "$PROFILE"
  fi
  if forward_start; then
    info "up: $(url)  (log in as $LOGIN_EMAIL / $LOGIN_PASSWORD)"
    if [ "$OBSERVABILITY" = "true" ]; then
      info "grafana: http://grafana.$HOST  (admin / admin)"
    fi
  else
    die "couldn't forward the ingress to 127.0.0.1:$HTTP_PORT"
  fi
}

# Rebuilds one or more local images (server, web, or a plugin name with or
# without the `plugin-` prefix), loads them into minikube, restarts their
# deployments and ensures the ingress port-forward is up.
reload() {
  [ $# -gt 0 ] || die "usage: ./palantarr.sh reload <server|web|plugin>..."
  require docker minikube kubectl
  cluster_running || die "minikube profile '$PROFILE' isn't running (run ./palantarr.sh start or up)"
  local -a targets=()
  local arg
  for arg in "$@"; do
    case "$arg" in
      server|web|plugin-*) targets+=("$arg") ;;
      *)
        if [ -f "$HERE/plugins/$arg/Dockerfile" ]; then
          targets+=("plugin-$arg")
        else
          die "unknown reload target '$arg' (use server, web, or a plugin folder name)"
        fi
        ;;
    esac
  done
  BAKE_STAMP=local bake "" "$TAG" "${targets[@]}"
  local t
  for t in "${targets[@]}"; do load_image "$t"; done
  # Restamped through the chart, the server and web app roll by their
  # changed environment, and the release keeps owning it (a later `up`).
  if [[ " ${targets[*]} " == *" server "* || " ${targets[*]} " == *" web "* ]]; then
    info "restamping the server and web app"
    h upgrade palantarr "$CORE_CHART" --reuse-values --force-conflicts \
      --set "image.version=$BUILD_STAMP" --set "image.commit=$BUILD_COMMIT" >/dev/null
  fi
  for t in "${targets[@]}"; do
    case "$t" in
      server|web) ;;
      *) info "restarting deploy/palantarr-$t"; k rollout restart "deploy/palantarr-$t" >/dev/null ;;
    esac
    k rollout status "deploy/palantarr-$t" --timeout=120s
    note_rolled "palantarr-$t" "$(image_id "palantarr-$t:$TAG")"
  done
  forward_start || warn "couldn't forward the ingress to 127.0.0.1:$HTTP_PORT"
  info "reloaded ${targets[*]} -> $(url)"
}

status() {
  k get deploy,pods,svc,ingress -l app.kubernetes.io/part-of=palantarr 2>/dev/null || warn "nothing running in $NS"
  if curl -fs -o /dev/null --max-time 2 -H "Host: $HOST" "http://127.0.0.1:$HTTP_PORT/healthz" 2>/dev/null; then
    info "ingress reachable: $(url)"
  else
    warn "ingress not reachable at $(url) (run ./palantarr.sh start)"
  fi
  return 0
}

# Redeploys the `up` stack from a commit (HEAD unless named), built from a
# clean export of it rather than the working tree, so it never ships another
# session's half-finished edits. .githooks/post-commit runs it in the
# background after each commit to main. Commits that land together collapse:
# one deployer waits its turn behind any running up or verify, then deploys
# the newest pending commit. With the minikube profile stopped, it does
# nothing: it never starts a cluster.
PENDING="${TMPDIR:-/tmp}/palantarr-$PROFILE.pending"
DEPLOYER="${TMPDIR:-/tmp}/palantarr-$PROFILE.deployer"
# Runs a commit's own palantarr.sh, from a copy: bash reads a script as it
# goes, so a run of the working tree's would trip over any edit made to it
# meanwhile (a background deploy outlives the commit that started it).
run_committed() {
  local sha="$1" script; shift
  script="$(mktemp)"
  git -C "$HERE" show "$sha:palantarr.sh" > "$script" || { rm -f "$script"; return 1; }
  PALANTARR_HOME="$HERE" bash "$script" "$@"
  local rc=$?
  rm -f "$script"
  return "$rc"
}

deploy_commit() {
  local sha dir holder failed=0
  sha="$(git -C "$HERE" rev-parse --verify "${1:-HEAD}^{commit}")" || die "no commit ${1:-HEAD}"
  echo "$sha" > "$PENDING"
  if ! mkdir "$DEPLOYER" 2>/dev/null; then
    holder="$(cat "$DEPLOYER/pid" 2>/dev/null || true)"
    if [ -n "$holder" ] && kill -0 "$holder" 2>/dev/null; then
      info "a deploy (pid $holder) is under way: it takes ${sha:0:7} next"
      return 0
    fi
    rm -rf "$DEPLOYER"
    mkdir "$DEPLOYER" 2>/dev/null || return 0
  fi
  echo "$$" > "$DEPLOYER/pid"
  trap 'forwards_stop; rm -rf "$DEPLOYER"' EXIT
  if ! cluster_running; then
    info "minikube profile '$PROFILE' isn't running: nothing deployed"
    rm -f "$PENDING"
    return 0
  fi
  until try_lock; do sleep 10; done
  trap 'forwards_stop; rm -rf "$LOCKDIR" "$DEPLOYER"' EXIT
  while [ -f "$PENDING" ]; do
    sha="$(cat "$PENDING")"
    rm -f "$PENDING"
    dir="$(mktemp -d)"
    # The repository's own bytes, as CI builds them: without these, Git on
    # Windows exports text files with CRLF endings, and a migration whose
    # bytes change no longer matches the checksum its database recorded.
    git -c core.autocrlf=false -c core.eol=lf -C "$HERE" archive "$sha" | tar -x -C "$dir"
    info "deploying ${sha:0:7}, from the commit"
    PALANTARR_LOCKED="$LOCKDIR" PALANTARR_DEPLOY_COMMIT="${sha:0:7}" \
      PALANTARR_ENV_FILE="$ENV_FILE" bash "$dir/palantarr.sh" up || { warn "the deploy of ${sha:0:7} failed"; failed=1; }
    rm -rf "$dir"
  done
  rm -rf "$LOCKDIR" "$DEPLOYER"
  trap forwards_stop EXIT
  # A commit that landed as this one finished: deploy it too, with its script.
  if [ -f "$PENDING" ]; then sha="$(cat "$PENDING")"; run_committed "$sha" deploy "$sha"; return; fi
  return "$failed"
}

# Builds the Android app in containers (desktop/android.Dockerfile): the
# project in desktop/gen/android is made once, then an APK for phones (arm64)
# and the emulator (x86_64), signed for debugging. The Android SDK installs
# only with its license accepted: ANDROID_ACCEPT_LICENSES=yes, by whoever has
# read it. Cargo's and Gradle's downloads and builds sit in volumes, apart
# from the host's, and so does the debug signing key: each build signed by
# the last one's, so an install replaces the app and keeps its data.
# --release: the app as shipped, for a phone (arm64) alone, signed with that
# same key, so it replaces a debug one.
# PALANTARR_ANDROID_IMAGE names a build image already made from that
# Dockerfile (CI builds it with its cache), used as it is.
android() {
  require docker
  local release="" apks=desktop/gen/android/app/build/outputs/apk
  case "${1:-}" in
    "") ;;
    --release) release=1 ;;
    *) die "android: no $1 (--release, or nothing)" ;;
  esac
  [ "${ANDROID_ACCEPT_LICENSES:-}" = yes ] \
    || die "the Android SDK's license must be accepted: read it, then run with ANDROID_ACCEPT_LICENSES=yes"
  local rust src version config image="${PALANTARR_ANDROID_IMAGE:-}"
  if [ -z "$image" ]; then
    image=palantarr-android-build
    rust="$(sed -n 's/^# image = //p' "$HERE/rust-toolchain.toml")"
    [ -n "$rust" ] || die "no image in rust-toolchain.toml"
    info "building the Android build image (${rust%@*})"
    docker build -q -f "$HERE/desktop/android.Dockerfile" -t "$image" \
      --build-arg RUST_IMAGE="$rust" --build-arg ANDROID_ACCEPT_LICENSES=yes "$HERE/desktop" >/dev/null
  fi
  # Docker on Windows wants a Windows path for the mount.
  src="$HERE"; command -v cygpath >/dev/null && src="$(cygpath -w "$HERE")"
  run() {
    MSYS_NO_PATHCONV=1 docker run --rm -v "$src:/w" \
      -v palantarr-android-cargo:/usr/local/cargo/registry -v palantarr-android-target:/target \
      -v palantarr-android-gradle:/root/.gradle -v palantarr-android-key:/root/.android \
      -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS -e PALANTARR_VERSION -e PALANTARR_COMMIT -w /w/desktop "$image" "$@"
  }
  [ -d "$HERE/desktop/gen/android" ] || { info "making the Android project"; run cargo tauri android init --ci; }
  # The crate's version (tauri.conf.json has none): the APK's version code is
  # made from what Tauri's CLI is told, and it reads only its own config.
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$HERE/Cargo.toml" | head -1)"
  config="{\"version\":\"$version\"}"
  if [ -z "$release" ]; then
    info "building the APK"
    run cargo tauri android build --ci --config "$config" --debug --apk --target aarch64 --target x86_64
    android_versioned "$version"
    info "APKs: $apks/"
    return
  fi
  info "building the release APK"
  run cargo tauri android build --ci --config "$config" --apk --split-per-abi --target aarch64
  android_versioned "$version"
  info "signing it with the debug key"
  # Gradle makes the key with its first debug build: the same one here if
  # there's been none. Gradle has aligned the APK, and signing keeps that.
  run bash -euc 'key=/root/.android/debug.keystore tools="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"
    [ -f "$key" ] || keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey \
      -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10950
    "$tools/apksigner" sign --ks "$key" \
      --ks-pass pass:android --v4-signing-enabled false \
      --out "$1/app-arm64-release.apk" "$1/app-arm64-release-unsigned.apk"' sign "/w/$apks/arm64/release"
  info "APK: $apks/arm64/release/app-arm64-release.apk"
}

# Whether the APK just built has the version code of `$1`, the app's version:
# without one from Tauri, Gradle falls back to 1, and Android won't install
# that over an earlier build.
android_versioned() {
  local file="${PALANTARR_ANDROID_PROJECT:-$HERE/desktop/gen/android}/app/tauri.properties" code=""
  [[ "$1" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+) ]] || die "no version in Cargo.toml"
  local want=$((BASH_REMATCH[1] * 1000000 + BASH_REMATCH[2] * 1000 + BASH_REMATCH[3]))
  [ ! -f "$file" ] || code="$(sed -n 's/^tauri\.android\.versionCode=\([0-9]*\).*/\1/p' "$file")"
  [ "${code:-0}" -ge "$want" ] \
    || die "the APK's version code is ${code:-missing}, not $want for $1: Android won't install it over an earlier one ($file)"
}

# Installs the APK `android` built on the device adb has, or an emulator
# booted here: headless, shut down at the end. The SDK is ANDROID_HOME's (its
# emulator, platform-tools and an AVD: PALANTARR_AVD, or `palantarr`). Sets
# the caller's `adb`.
android_install() {
  local sdk="${ANDROID_HOME:-}" pkg=io.github.palantarr.desktop
  [ -n "$sdk" ] || die "set ANDROID_HOME to an Android SDK with the emulator and platform-tools"
  local emulator="$sdk/emulator/emulator" avd="${PALANTARR_AVD:-palantarr}" i
  local apk="$HERE/desktop/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk"
  adb="$sdk/platform-tools/adb"
  [ -f "$apk" ] || die "no APK: run ./palantarr.sh android first"
  # adb takes the device's paths as they are: Git Bash mustn't rewrite
  # /data/..., so the APK's is given as Windows' own there.
  export MSYS_NO_PATHCONV=1
  command -v cygpath >/dev/null && apk="$(cygpath -w "$apk")"
  if [ "$("$adb" get-state 2>/dev/null)" != device ]; then
    grep -qx "$avd" <<<"$("$emulator" -list-avds | tr -d '\r')" \
      || die "no AVD $avd: make one with avdmanager (an x86_64 google_apis image), or set PALANTARR_AVD"
    info "booting $avd, headless"
    # The host's GPU: with the software renderers the emulator crashed once
    # the WebView drew. PALANTARR_EMULATOR_GPU is for a machine without one.
    "$emulator" -avd "$avd" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics \
      -gpu "${PALANTARR_EMULATOR_GPU:-host}" >/dev/null 2>&1 &
    # shellcheck disable=SC2064 # adb's path now: the local is gone at exit.
    trap "'$adb' emu kill >/dev/null 2>&1 || true" EXIT
    "$adb" wait-for-device
    for i in $(seq 150); do
      [ "$("$adb" shell getprop sys.boot_completed | tr -d '\r')" = 1 ] && break
      [ "$i" -lt 150 ] || die "the emulator didn't finish booting"
      sleep 2
    done
  fi
  info "installing the APK"
  # One signed with another debug key is installed afresh, its data gone.
  "$adb" install -r "$apk" >/dev/null 2>&1 || { "$adb" uninstall "$pkg" >/dev/null 2>&1 || true; "$adb" install "$apk" >/dev/null; }
}

# The installed app's journeys (tests/e2e/app), on an emulator only: each
# starts by clearing the app's data, which a phone's owner would miss.
android_e2e() {
  local adb
  require docker
  adb="${ANDROID_HOME:-}/platform-tools/adb"
  case "$("$adb" get-serialno 2>/dev/null)" in
    emulator-*|unknown|"") ;;
    *) die "adb has a phone, whose app's data the journeys would clear: unplug it" ;;
  esac
  android_install
  ADB="$adb" "$HERE/tests/e2e/app/run.sh" "$@"
}

# The same in the app's own window, on Windows: built here as it ships, run
# on data of its own, never those of one installed.
windows_e2e() {
  require docker node cargo
  case "$(uname -s)" in MINGW* | MSYS*) ;; *) die "windows-e2e runs on Windows" ;; esac
  info "building the app"
  (cd "$HERE" && cargo build --locked --target-dir target -p palantarr-desktop --features tauri/custom-protocol)
  E2E_DEVICE=windows E2E_APP="$HERE/target/debug/palantarr-desktop.exe" "$HERE/tests/e2e/app/run.sh" "$@"
}

# A scenario of tests/e2e, by its folder's name: its run.sh, on this
# checkout's images (those its `images` lists), or on those at PALANTARR_TAG.
# The images it built go when it ends, but with --keep: Docker's limit on its
# build cache counts none that an image shares, so they'd fill the disk.
scenario() {
  local of="$HERE/tests/e2e/$1" tag="$1"; shift
  require docker
  if [ -z "${PALANTARR_TAG:-}" ]; then
    export PALANTARR_TAG="$tag"
    local images made
    read -ra images <"$of/images"
    made="$(printf ' ghcr.io/palantarr/images/palantarr-%s' "${images[@]/%/:$tag}")"
    case " $* " in
      *" --keep "*) trap "info 'its images are kept: docker rmi$made'; forwards_stop" EXIT ;;
      *) trap "docker rmi$made >/dev/null 2>&1 || true; forwards_stop" EXIT ;;
    esac
    bake ghcr.io/palantarr/images/ "$PALANTARR_TAG" "${images[@]}"
  fi
  bash "$of/run.sh" "$@"
}

# Runs the app (`android_install`) as this device's server, and checks its
# embedded server answers /healthz and its foreground service runs. The
# choice is written before the launch (`run-as`, debug builds only), so the
# app starts as the server, and notifications granted, so nothing waits on a
# prompt.
android_run() {
  local adb pkg=io.github.palantarr.desktop ui="" port pid i said
  android_install
  "$adb" shell am force-stop "$pkg"
  "$adb" shell "run-as $pkg sh -c 'mkdir -p palantarr && echo {\\\"mode\\\":\\\"server\\\"} > palantarr/device.json'"
  # Android 13 and later ask first; before it there's nothing to grant.
  "$adb" shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS >/dev/null 2>&1 || true
  "$adb" logcat -c
  "$adb" shell am start -W -n "$pkg/.MainActivity" >/dev/null
  for i in $(seq 60); do
    ui="$("$adb" logcat -d -s RustStdoutStderr:I | grep 'embedded palantarr-server ready' | grep -o 'http://127\.0\.0\.1:[0-9]*' | head -1 || true)"
    [ -n "$ui" ] && break
    # Why, when it says so (a store from before a schema edit: clear the app's data).
    said="$("$adb" logcat -d -s RustStdoutStderr:I | grep 'embedded server error=' | sed 's/.*error=//' | tail -1 || true)"
    [ -z "$said" ] || die "the embedded server stopped: $said"
    [ "$i" -lt 60 ] || die "the embedded server didn't say it's ready: adb logcat -s RustStdoutStderr"
    sleep 1
  done
  port="$("$adb" forward tcp:0 "tcp:${ui##*:}" | tr -d '\r')"
  curl -fsS "http://127.0.0.1:$port/healthz" >/dev/null || die "/healthz didn't answer at $ui on the device"
  "$adb" forward --remove "tcp:$port"
  for i in $(seq 20); do
    "$adb" shell dumpsys activity services "$pkg/io.github.palantarr.android.ServingService" | grep -q 'isForeground=true' && break
    [ "$i" -lt 20 ] || die "the serving foreground service didn't start: adb shell dumpsys activity services $pkg"
    sleep 1
  done
  pid="$("$adb" shell pidof "$pkg" | tr -d '\r')"
  info "the embedded server answers /healthz at $ui on the device, its foreground service running; the app's process:"
  "$adb" shell grep -E "'^(VmPeak|VmSize|VmRSS|Threads):'" "/proc/$pid/status"
}

# Builds the Linux app in a container (desktop/linux.Dockerfile): an AppImage
# for x86_64, a Steam Deck's too. Cargo's downloads and its target/ sit in
# volumes, apart from the host's. Then checks it holds what it must
# (desktop/linux/holds.sh) and starts elsewhere (desktop/linux/starts.sh).
# CARGO_BUILD_JOBS keeps it to so many processors.
linux() {
  require docker
  local out=desktop/gen/linux
  mkdir -p "$HERE/$out"
  info "building the AppImage"
  # The one name whatever the version: replaced, a launcher's entry (Steam's) still finds it.
  bash "$HERE/desktop/linux/in-image.sh" 'rm -rf /target/release/bundle/appimage
      cargo tauri build --ci --bundles appimage -- --locked
      bash linux/notices.sh /target/release/bundle/appimage/*.AppDir
      bash linux/packs.sh /target/release/bundle/appimage
      bash linux/holds.sh /target/release/bundle/appimage/*.AppImage
      install -m 755 /target/release/bundle/appimage/*.AppImage gen/linux/palantarr-x86_64.AppImage'
  bash "$HERE/desktop/linux/starts.sh" "$HERE/$out/palantarr-x86_64.AppImage"
  info "AppImage: $out/palantarr-x86_64.AppImage"
}

# --- The app files offered at /get/ (web/get/) ---

# The folder of them: PALANTARR_APPS, which Compose mounts, or apps/ here.
apps_folder() {
  local to
  to="${PALANTARR_APPS:-$(setting PALANTARR_APPS 2>/dev/null || true)}"
  case "${to:-apps}" in
    /* | ?:*) printf '%s' "$to" ;;
    *) printf '%s' "$HERE/${to:-apps}" ;;
  esac
}

# Gathers the app files built here into it, and any given (Windows' or a
# Mac's, built there), each in place of the last of its kind. A web app
# that's running lists them once it's started again; `up` does that itself.
apps() {
  local to version file found=0
  to="$(apps_folder)"
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$HERE/Cargo.toml" | head -1)"
  mkdir -p "$to"
  # $1, as its name there, over what matches the rest.
  offer() {
    local from="$1" as="$2"; shift 2
    [ ! "$from" -ef "$to/$as" ] || { found=1; return; }
    cp -p "$from" "$to/$as.new"
    rm -f "$@"
    mv "$to/$as.new" "$to/$as"
    info "$as"
    found=1
  }
  # The one built here ($2), unless the one offered is newer. $1 is whose it
  # is, $3 how it's built, $4 the end of its name.
  built() {
    local as="palantarr_${version}_$4"
    if [ ! -f "$2" ]; then warn "no $1 app: ./palantarr.sh $3 builds it"
    elif [ "$to/$as" -nt "$2" ]; then found=1; cmp -s "$2" "$to/$as" || warn "kept $as: the one built here is older (./palantarr.sh $3 builds a new one)"
    else offer "$2" "$as" "$to"/palantarr_*_"$4"; fi
  }
  built Android "$HERE/desktop/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk" "android --release" arm64.apk
  built Linux "$HERE/desktop/gen/linux/palantarr-x86_64.AppImage" linux x86_64.AppImage
  for file in "$@"; do
    case "$file" in
      *.apk | *.AppImage | *.exe | *.msi | *.dmg) ;;
      *) die "apps: $file isn't an app file (.apk, .AppImage, .exe, .msi, .dmg)" ;;
    esac
    [ -f "$file" ] || die "apps: no file $file"
    offer "$file" "$(basename "$file" | tr -c 'A-Za-z0-9._\n-' _)"
  done
  [ "$found" = 1 ] || die "no app files to offer"
  info "offered at /get/ from $to"
}

# The app files on the cluster, in APPS_ARGS for the chart: a folder of the
# node's, holding them and nothing else, by a claim of this namespace's. They
# go there as files, so no image or Secret holds hundreds of megabytes. The
# web app is started again when they changed. verify's are stand-ins.
APPS_ARGS=()
apps_claim() {
  local from file held node="/data/$NS-apps" changed=0 files=()
  if [ "$WITH_DEMOS" = 1 ]; then
    from="$(mktemp -d)"
    for file in palantarr_0.0.1_arm64.apk palantarr_0.0.1_x86_64.AppImage; do head -c 65536 /dev/urandom >"$from/$file"; done
  else
    from="$(apps_folder)"
  fi
  mapfile -t files < <(cd "$from" 2>/dev/null && find . -maxdepth 1 -type f \( -name '*.apk' -o -name '*.AppImage' -o -name '*.exe' -o -name '*.msi' -o -name '*.dmg' \) -printf '%f\n' | sort)
  [ "${#files[@]}" -gt 0 ] || return 0
  info "the app files offered at /get/: ${files[*]}"
  held="$(minikube -p "$PROFILE" ssh -- "sudo mkdir -p $node && cd $node && sudo sha256sum * 2>/dev/null" | tr -d '\r' || true)"
  # What's there and isn't offered now goes; what's new or changed is copied.
  while read -r _ file; do
    file="${file#\*}"
    [ -z "$file" ] || [[ " ${files[*]} " == *" $file "* ]] || { minikube -p "$PROFILE" ssh -- "sudo rm -f $node/$file" </dev/null; changed=1; }
  done <<<"$held"
  for file in "${files[@]}"; do
    ! grep -q "^$(sha256sum <"$from/$file" | cut -d' ' -f1) .*${file//./\\.}\$" <<<"$held" || continue
    # (From its folder, by its name: a Windows path's drive reads as a node's name.)
    (cd "$from" && MSYS_NO_PATHCONV=1 minikube -p "$PROFILE" cp "$file" "$node/$file")
    changed=1
  done
  minikube -p "$PROFILE" ssh -- "sudo chmod -R a+rX $node"
  [ "$changed" = 0 ] || CHANGED+=(web)
  # A volume whose claim is gone takes no other: made again.
  k get pvc palantarr-apps >/dev/null 2>&1 || kubectl --context "$PROFILE" delete pv "$NS-apps" --wait=true >/dev/null 2>&1 || true
  kubectl --context "$PROFILE" apply -f - >/dev/null <<YAML
apiVersion: v1
kind: PersistentVolume
metadata: { name: $NS-apps }
spec:
  capacity: { storage: 2Gi }
  accessModes: [ReadOnlyMany]
  persistentVolumeReclaimPolicy: Retain
  storageClassName: ""
  hostPath: { path: $node, type: DirectoryOrCreate }
  claimRef: { namespace: $NS, name: palantarr-apps }
YAML
  k apply -f - >/dev/null <<YAML
apiVersion: v1
kind: PersistentVolumeClaim
metadata: { name: palantarr-apps }
spec: { accessModes: [ReadOnlyMany], storageClassName: "", volumeName: $NS-apps, resources: { requests: { storage: 2Gi } } }
YAML
  APPS_ARGS=(--set web.apps.existingClaim=palantarr-apps)
}

# Where people get the app, as someone not signed in: its page, and a file
# that's the one listed.
assert_apps() {
  local listed file sum
  for _ in $(seq 1 30); do
    listed="$(curl -fsS "$(url)/get/files.json")" || { warn "  /get/files.json isn't open"; return 1; }
    [[ "$listed" == *'"checking"'* ]] || break
    sleep 2
  done
  file="$(printf '%s' "$listed" | sed -n 's/.*"file":"\([^"]*\.AppImage\)".*/\1/p')"
  sum="$(printf '%s' "$listed" | sed -n 's/.*"sha256":"\([0-9a-f]*\)".*/\1/p')"
  [ -n "$file" ] || { warn "  no app file is listed: $listed"; return 1; }
  [ "$(curl -fsS "$(url)/get/files/$file" | sha256sum | cut -d' ' -f1)" = "$sum" ] || { warn "  $file isn't the one listed"; return 1; }
  info "  the app is offered with no login, and its file matches its checksum"
}

# Cargo never deletes from target/: every build with other features, other
# packages or a changed Cargo.lock leaves its copy of each crate beside the
# last, for good, and which copies a build still needs isn't knowable from
# outside (build scripts and proc macros keep a copy of their own). So past
# PALANTARR_TARGET_MAX_GB (about two full builds), target/ is cleared
# and the next build starts afresh. Never under a build, and one at a time:
# a lock hours old is one's that was cut short.
building() { pgrep -x cargo >/dev/null 2>&1 || ps -W 2>/dev/null | grep -qi 'cargo\.exe'; }

sweep() {
  local t="$HERE/target" lock max gb
  [ -d "$t" ] || { info "no target/ to sweep"; return 0; }
  max="${PALANTARR_TARGET_MAX_GB:-150}"
  lock="$HERE/.sweeping"
  [ -z "$(find "$lock" -maxdepth 0 -mmin +360 2>/dev/null)" ] || rmdir "$lock" 2>/dev/null || true
  mkdir "$lock" 2>/dev/null || { info "a sweep is already running"; return 0; }
  trap 'rmdir "$lock" 2>/dev/null' RETURN
  gb="$(du -sk "$t" 2>/dev/null | awk '{ printf "%d", $1 / 1048576 }')"
  if [ "${gb:-0}" -le "$max" ]; then info "target/: ${gb} GB (clears past ${max})"; return 0; fi
  if building; then info "target/: ${gb} GB, but cargo is running: not now"; return 0; fi
  info "target/: ${gb} GB, past ${max}: clearing it"
  (cd "$HERE" && cargo clean)
}

case "${1:-}" in
  build)  require docker; shift; bake "${PALANTARR_REGISTRY-ghcr.io/palantarr/images/}" "${PALANTARR_TAG:-main}" "$@" ;;
  deploy) shift; deploy_commit "${1:-}" ;;
  up)     lock; up ;;
  start)  start_stack ;;
  reload) shift; lock; reload "$@" ;;
  verify) shift; lock; verify "$@" ;;
  down)   lock; shift; down "${1:-}" ;;
  status) status ;;
  android) shift; android "$@" ;;
  android-run) android_run ;;
  android-e2e) shift; android_e2e "$@" ;;
  windows-e2e) shift; windows_e2e "$@" ;;
  second-device|films-and-tv|own-managers|family-reading|media-address|listings) scenario "$@" ;;
  linux)  linux ;;
  apps)   shift; apps "$@" ;;
  sweep)  sweep ;;
  e2e)    shift; require docker; forward_start || die "couldn't forward the ingress to 127.0.0.1:$HTTP_PORT"; "$HERE/tests/e2e/run.sh" "$(url)" "$@" ;;
  screenshots|demo) require docker; require node; node "$HERE/.github/scripts/demo-media.mjs"; "$HERE/tests/e2e/static.sh" "$@" ;;
  check)  shift; [ $# -gt 0 ] || set -- web charts supply-chain desktop rust; bash "$HERE/.github/scripts/ci.sh" "$@" ;;
  *)      awk 'NR > 4 && /^#$/ { exit } NR > 1' "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
exit
}
