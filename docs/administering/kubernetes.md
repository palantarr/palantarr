# Deploying on Kubernetes

Part of the [documentation](../README.md).

For one machine, start with [Docker Compose](docker.md). Plugins run in pods
of their own by default (**distributed**), or **in-process** with
`global.pluginMode: in-process`: [Deployment modes](deployment-modes.md)
compares them.

## Install palantarr

Every release publishes two charts to `oci://ghcr.io/palantarr/charts/`
(source in `deploy/helm/`):

- **`palantarr`**: the server, web app, Ingress, NetworkPolicies, and
  optionally login (oauth2-proxy and a bundled Dex).
- **`palantarr-plugin`**: deploys any standalone plugin using its values file
  (`plugins/<name>/values.yaml`).

<!-- tabs -->

### Latest release

Install the `palantarr` chart from GHCR with Ingress and OIDC login. Its
bootstrap Job (a pre-install and pre-upgrade hook) makes the plugin token key
once (Secret `palantarr-plugin-token-key`) and derives the token of each
plugin the release deploys into `palantarr-plugin-tokens`, under its id:

```sh
helm install palantarr oci://ghcr.io/palantarr/charts/palantarr \
  -n palantarr --create-namespace \
  --set ingress.enabled=true --set ingress.className=nginx --set ingress.host=palantarr.example \
  --set auth.enabled=true --set auth.oidc.issuerUrl=https://idp.example \
  --set auth.oidc.clientId=palantarr --set auth.oidc.clientSecret=... \
  --set 'auth.oauth2Proxy.trustedProxies={10.244.0.0/16}' \
  --set 'server.admins={you@example.com}'
```

`trustedProxies` is the ingress controller's pods' range (`kubectl get pods
-n ingress-nginx -o wide`): the login takes `X-Forwarded-*` from nowhere else.
It also needs HTTPS: set [`ingress.tls`](#tls) unless something in front ends it.

### Argo CD

Argo CD renders Helm charts with `helm template`, where Helm's `lookup`
function cannot read existing cluster Secrets, so the chart doesn't make the
sealing key there: enable `secretBootstrap` (the hook Job makes it once too)
or set `server.secretKey.existingSecret`. Without either, the server waits
for its Secret and doesn't start. The hook Job runs as a PreSync hook, so
the plugin token key and tokens are made as above (or name your own key
with `pluginTokenKey.existingSecret`).
Provide pre-created Secrets (via External Secrets, Sealed Secrets, SOPS, or
`kubectl`) for, when login is enabled, `auth.existingSecret` +
`auth.oidc.existingSecret`:

```sh
kubectl create namespace palantarr
kubectl -n palantarr create secret generic palantarr-auth \
  --from-literal=cookie-secret="$(openssl rand -base64 32 | tr -- '+/' '-_')"
kubectl -n palantarr create secret generic palantarr-oidc \
  --from-literal=client-id="palantarr" \
  --from-literal=client-secret="..."
```

Then deploy the OCI chart with an Argo CD `Application`:

```yaml
apiVersion: argoproj.io/v1alpha1
kind: Application
metadata:
  name: palantarr
  namespace: argocd
spec:
  project: default
  source:
    repoURL: ghcr.io/palantarr/charts
    chart: palantarr
    targetRevision: 0.1.2 # pin to the release version you want
    helm:
      releaseName: palantarr
      valuesObject:
        secretBootstrap:
          enabled: true
        # Plugins with releases of their own: their tokens, and they start on.
        plugins:
          external: [reports]
        server:
          admins: [you@example.com]
        ingress:
          enabled: true
          className: nginx
          host: palantarr.example
        auth:
          enabled: true
          existingSecret: palantarr-auth
          oidc:
            issuerUrl: https://idp.example
            existingSecret: palantarr-oidc
          oauth2Proxy:
            trustedProxies: [10.244.0.0/16]
  destination:
    server: https://kubernetes.default.svc
    namespace: palantarr
  syncPolicy:
    automated:
      prune: true
      selfHeal: true
    syncOptions:
      - CreateNamespace=true
```

### Git

```sh
git clone https://github.com/palantarr/palantarr.git
cd palantarr

helm install palantarr deploy/helm/palantarr \
  -n palantarr --create-namespace \
  --set ingress.enabled=true --set ingress.className=nginx --set ingress.host=palantarr.example \
  --set auth.enabled=true --set auth.oidc.issuerUrl=https://idp.example \
  --set auth.oidc.clientId=palantarr --set auth.oidc.clientSecret=... \
  --set 'auth.oauth2Proxy.trustedProxies={10.244.0.0/16}' \
  --set 'server.admins={you@example.com}'
```

*(For a local minikube dev cluster with bundled Dex and locally built images,
see [The dev loop](../developing/palantarr/dev-loop.md).)*

<!-- /tabs -->

The login is wired for nginx by default. Behind Traefik (k3s's default), set
`ingress.controller=traefik` and `ingress.className=traefik`: the chart
adds Traefik Middlewares that clear any user headers a browser sent, then ask
the login. Point `networkPolicy.ingressNamespaceSelector` at Traefik's
namespace and `networkPolicy.ingressPodSelector` at its pods.

Behind a Gateway API implementation, set `ingress.controller=gateway` and
`ingress.gateway.parentRefs` to the Gateway the routes attach to
(`deploy/helm/palantarr/ci/gateway-values.yaml` is an example). The chart
renders one HTTPRoute in place of the Ingresses, its rules removing any
user headers a browser sent. The login is the HTTPRoute `ExternalAuth`
filter, asking oauth2-proxy's root. That filter is experimental, so the
cluster needs the experimental channel's CRDs and an implementation that
supports it. Where it isn't supported, name the implementation's own login
filter in `auth.external.gatewayFilters`. Point the `networkPolicy` selectors
at the Gateway's proxy pods.

Where the implementation's login is a policy rather than a filter, set
`ingress.gateway.loginPolicy=true` and attach the policy to the HTTPRoute's
rule named `app` (each rule is named, for a policy's `sectionName`). That
rule then has no login filter and removes no headers: a route filter runs
after such a policy, and would remove the login's user. The Gateway must
remove the user's headers (`X-Auth-Request-*`) before its policy asks.

- Signed-out browsers are sent to sign in only where the implementation
  passes the login's redirect on. Elsewhere they get the refusal.
- Filters run in their listed order where the implementation allows. If it
  removes the headers after the login instead, no user arrives and the
  server refuses every request (Envoy Gateway does, its login a policy:
  below).
- `ingress.className` and `ingress.tls` aren't used: TLS is on the Gateway's
  listeners. Body-size limits are the implementation's own policy.
  `ingress.gateway.timeouts` is each rule's `timeouts`.
- `auth.basicAuth.paths` won't render: Gateway API can't clear the password
  after the check.

Proven against Envoy Gateway 1.10.1 (Gateway API 1.6.1, experimental
channel) by `./palantarr.sh verify --gateway`. It doesn't implement the
`ExternalAuth` filter, and its route filters run after its policies, so
the login is a `SecurityPolicy` with `extAuth` (`loginPolicy`), and the
Gateway removes the headers first with a `ClientTrafficPolicy`
(`headers.earlyRequestHeaders.remove`). Its 302 to sign in reaches the
browser.

### TLS

`ingress.tls` is the Ingresses' `tls` list as Kubernetes takes it (hosts and
the Secret holding their certificate, made by hand or by cert-manager through
`ingress.annotations`):

```yaml
ingress:
  tls:
    - hosts: [palantarr.example]
      secretName: palantarr-tls
```

`auth.cookieSecure` (default `true`) sends the session cookie over HTTPS only
and makes the login's redirects `https://` (unless `ingress.publicUrl` is
set). Set it `false` only for a stack reached over plain HTTP.

### Large media by an address of its own

A tunnel or proxy in front of `ingress.host` may not carry video, or not much
of it. Films, downloads and streams can come by a name that points straight
at the cluster, the rest by `ingress.host` as before:

```yaml
ingress:
  media:
    host: media.example.com
    port: 443                       # as people reach it
    tls:
      - hosts: [media.example.com]
        secretName: media-tls
    certificates: ["AB:CD:…"]       # its SHA-256, for the apps
    fromMb: 0                       # every file; 200: those of 200 MB and up
    types: { book: app }            # a media type's own: size, app or media
    outOfReach: say                 # or app: use ingress.host there
```

- It's a route of its own (an Ingress, or an HTTPRoute on
  `gateway.parentRefs`) for the paths of short-lived grants, with no login;
  any other path there is refused. `controller`, `className` and `annotations`
  are its own too; it works with `ingress.enabled: false`.
- `certificates`, `fromMb`, `types` and `outOfReach` left out are an admin's
  to set, in Settings, **Media address**, where **Try it from here** says
  whether a device gets to it.
- Open the port to the internet, or to your network alone. 443 is the
  safest: some networks let out nothing else.
- Whoever can resolve the name sees your home's address
  ([Security](security.md#plugins)).

**Its certificate** may be a public authority's, your own authority's, or
signed by nobody:

```sh
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
  -days 825 -subj "/CN=media.example.com" \
  -addext "subjectAltName=DNS:media.example.com" -keyout media.key -out media.crt
kubectl create secret tls media-tls --cert=media.crt --key=media.key
openssl x509 -in media.crt -noout -fingerprint -sha256
```

- **The apps** keeping a copy of your server trust exactly the certificates
  `certificates` names there, and nothing else. They hear of them from the
  server. With none named, they go by what the device trusts, and what
  [each app was told](desktop.md#a-server-with-its-own-certificate).
- **A browser** uses the address only if its device trusts the certificate:
  install your authority's on it. Otherwise `outOfReach` decides.
- **To change it**, name the old and the new, then change the Secret, then
  drop the old.

### Beside other apps

A cluster that already runs its own login, media volume and registry, and
syncs from Git (Argo CD): `deploy/helm/palantarr/ci/shared-cluster-values.yaml`
is a worked example.

- `auth.external`: the cluster's login, after the chart's header clearing.
- `plugins.media`: the media volume, in the plugins that work on files
  there, as the user and group the other apps write as. A claim is
  namespaced, so palantarr goes in the media apps' namespace (its policies
  select only its own pods), or those plugins do, with the plugin chart's
  `mediaStorage` and `networkPolicy.pluginNamespaceSelector`.
- `image.pullSecrets`: a private registry, on every pod.
- `secretBootstrap.enabled` and `server.persistence.annotations`: secrets
  made once rather than on every sync, and the database's claim kept.

Reached on another port, or under a path, set `ingress.publicUrl` (e.g.
`https://media.example:8443`): the login's redirects are built from it
rather than from `ingress.host`.

For login, users, admins and secrets, see
[Users and login](users-and-login.md) and
[Managing plugins](plugins.md).

## Plugin configuration

Every release runs the plugins in `plugins.run` as pods of their own (the
plugin store, `registry`), and starts with the
[default plugins](plugins.md#default-plugins) in `server.defaultPlugins`:

```yaml
server:
  defaultPlugins: [calendar, library, search]   # "<id>" or "<id>@<version>"
```

- **In-process**, or **distributed with the Kubernetes installer**: the
  server installs them from the store on first start
  (`PALANTARR_DEFAULT_PLUGINS`), and they're updated and uninstalled from
  **Plugins**.
- **Distributed without the installer**: the chart runs each as a pod of its
  own, at the chart's version.

`plugins.resources` sets the resources of the plugins' pods, and
`plugins.env` their environment by id (a setting, say): a value, or
`valueFrom` a Secret of the namespace, as Kubernetes takes it. A plugin that runs
programs, or needs more memory than most, has what its own values file asks
for; `plugins.pods` gives it, by id, to a plugin of your own, or changes it:

```yaml
plugins:
  pods:
    my-plugin:
      runs:
        writable:
          - { path: /tmp, sizeLimit: 1Gi }
        sharedMemory: 256Mi
      resources:
        limits: { memory: 1Gi }
```

`runs` and `resources` are as the `palantarr-plugin` chart takes them.
`server.pluginIndexes` names the registries the defaults are found in (`PALANTARR_PLUGIN_INDEXES`);
the store lists its own:

```yaml
plugins:
  env:
    registry: { PALANTARR_REGISTRY_INDEXES: "https://plugins.example/index.yaml" }
```

<!-- tabs -->

### Distributed

Runs the lean `palantarr-server` image and deploys each standalone plugin as
its own release of the `palantarr-plugin` chart (the default):

```yaml
global:
  pluginMode: distributed
```

Install a standalone plugin beside `palantarr` with Helm, `reports` here, any
other the same way by its id. Each registers
with its own token, derived for its id. List the id in the `palantarr`
release's `plugins.external` and its token is in `palantarr-plugin-tokens`
under the id, and it starts on:

```sh
helm upgrade palantarr oci://ghcr.io/palantarr/charts/palantarr -n palantarr --reuse-values \
  --set 'plugins.external={reports}'
helm install palantarr-plugin-reports oci://ghcr.io/palantarr/charts/palantarr-plugin -n palantarr \
  -f https://raw.githubusercontent.com/palantarr/palantarr/main/plugins/reports/values.yaml \
  --set serverUrl=http://palantarr-server:8081 \
  --set pluginToken.existingSecret=palantarr-plugin-tokens --set pluginToken.key=reports
```

A plugin not listed there gets its token from the server, and starts off
until an admin [turns it on](plugins.md#plugin-token):

```sh
kubectl -n palantarr create secret generic reports-token --from-literal=plugin-token="$(
  kubectl -n palantarr exec deploy/palantarr-server -- palantarr-server plugin-token reports)"
```

with `--set pluginToken.existingSecret=reports-token` (or the token itself as
`pluginToken.value`).

*(From a git checkout, use `deploy/helm/palantarr-plugin` and
`-f plugins/reports/values.yaml`.)*

Or declare the plugin as an Argo CD `Application` pointing at the same
namespace, reading its token from `palantarr-plugin-tokens`:

```yaml
apiVersion: argoproj.io/v1alpha1
kind: Application
metadata:
  name: palantarr-plugin-reports
  namespace: argocd
spec:
  project: default
  source:
    repoURL: ghcr.io/palantarr/charts
    chart: palantarr-plugin
    targetRevision: 0.1.2
    helm:
      releaseName: palantarr-plugin-reports
      valuesObject:
        image:
          repository: ghcr.io/palantarr/images/palantarr-plugin-reports
        serverUrl: http://palantarr-server:8081
        pluginToken:
          existingSecret: palantarr-plugin-tokens
          key: reports
  destination:
    server: https://kubernetes.default.svc
    namespace: palantarr
  syncPolicy:
    automated:
      prune: true
      selfHeal: true
```

Enter each plugin's settings under **Plugins → Settings**, where secrets are
sealed, or pass them as `env` entries in its values, which locks them in the
app.

#### Opt-in one-click Kubernetes pod installer

By default, the server pod receives no Kubernetes RBAC permissions so GitOps
clusters (Argo CD / Flux) stay declarative. If you want one-click **Install**,
**Update**, and **Uninstall** of standalone plugin pods from the **Plugins**
page in distributed mode, opt in explicitly:

```yaml
server:
  kubernetesInstaller:
    enabled: true
```

This creates a namespace-scoped `ServiceAccount`, `Role`, and `RoleBinding`
allowing the server to create, update, and delete `Deployment`, `Service`
and `NetworkPolicy` objects in the release's namespace (the chart's own
plugin pod, the same as the pods it runs itself, handed to the server as
`<release>-plugin-pod`), and a `ValidatingAdmissionPolicy`
(Kubernetes 1.30+) holding that account to plugin pods: only objects
labelled `palantarr.dev/managed-by: kubernetes-installer` (never a Helm or
GitOps release), pods without a service-account token, host access,
privilege escalation, added capabilities or host ports, running as non-root
under seccomp and reading no Secret but their own token's (one beside each
pod, holding the token derived for its id), images from
`server.kubernetesInstaller.trustedRegistries` (default: `image.registry`)
by digest, a Deployment and `ClusterIP` Service (no external IPs) over the
plugin's own pods, and the chart's NetworkPolicy for them, unchanged. A
signed install is pinned to its verified digest; an unsigned one names its
image by digest. `./palantarr.sh verify` checks the policy live.

Each pod the installer makes is the plain one, or, for palantarr's own
plugins that need more and those in `plugins.pods` (above), has the writable
folders, shared memory and limits the chart gives that id. One named in
`plugins.media` has the media volume too, and one in `plugins.env` its
environment, as in the pods the chart runs. The policy admits
no other volume, no higher limit and no second container, whatever a plugin
or its registry entry asks for. The store refuses to install a plugin whose
values file asks for `runs` or `resources` the chart doesn't give it, and
names the `plugins.pods` entry to add. A pod already there keeps what it was
made with until its plugin is updated or installed again.

### In-process

Switches the server to `palantarr-server-wasm` with the WebAssembly plugin host
enabled (`PALANTARR_PLUGIN_HOST=true`) so plugins run inside the server pod
instead of separate `palantarr-plugin` releases.

Set `global.pluginMode: in-process` in your `values.yaml` (or Argo CD
`valuesObject`), then install plugins from **Plugins** in the UI or declare
them in `server.plugins` (recommended for GitOps so Argo CD keeps plugins
reconciled and locked against UI drift):

```yaml
global:
  pluginMode: in-process

server:
  # Optional: declare plugins to load on startup (`<id>`, `<id>@<version>`, or `<id>=<ref>`)
  plugins:
    - reports
    - palantarr-requests
  # Optional: read-only directory of pre-mounted .wasm plugins (PALANTARR_PLUGINS_DIR)
  # pluginsDir: /plugins
```

Apply with Helm (or commit to your Argo CD `Application`):

```sh
helm upgrade --install palantarr oci://ghcr.io/palantarr/charts/palantarr \
  -n palantarr --create-namespace -f values.yaml
```

Enter each plugin's settings under **Plugins → Settings**.

<!-- /tabs -->

## Images

Published under `ghcr.io/palantarr/images/`:

- `palantarr-server`: the lean core API, plugin registry and storage (no Wasm runtime).
- `palantarr-server-wasm`: `palantarr-server` with the in-process WebAssembly plugin host compiled in (used when `global.pluginMode: in-process`).
- `palantarr-web`: the web app behind nginx, proxying `/api` to the server.
- `palantarr-plugin-<id>`: each standalone plugin. The
  [Plugin store](../../plugins/registry/docs/README.md) lists each plugin's image.

Each is signed (cosign, keyless) and carries an SBOM and build provenance;
base images are pinned by digest and bumped by Dependabot. A released chart
names its images by the digests they had at release (`image.digests`), so it
runs exactly what was released; setting `image.tag` names them by tag instead. To refuse
unsigned ones, see [Security](security.md).

How images are built is in
[Architecture](../developing/palantarr/architecture.md#images).

## Storage and upgrades

The server stores users, settings, plugin settings, requests and plugin data in one SQLite database at `/data/palantarr.db`.

- The chart provisions a `1Gi` PersistentVolumeClaim (`server.persistence`).
  Set `storageClass` or bring an existing PVC via `existingClaim`.
- The PVC carries `helm.sh/resource-policy: keep`, so uninstalling the chart
  does not delete your data; delete the PVC manually to wipe it.
- With `server.persistence.enabled=false`, data uses an `emptyDir` and is lost
  when the pod restarts (flagged by the Doctor).
- **Single replica, deliberately:** the database is SQLite and the plugin
  registry, grants and live events are in memory, so the server runs one
  replica, replaced with `Recreate` (the old pod is gone before the new one
  opens the database).
- **Sealing key:** in its own Secret (`<release>-server`, or
  `server.secretKey.existingSecret`), not on the volume, so a backup of the
  data doesn't carry its key. The server doesn't start without it.
- **Backups:** the server's `backup` command takes a consistent copy while it
  runs (copying `/data` doesn't: the database is mid-write). Keep the sealing
  key's Secret too, apart: stored plugin secrets need both. With your
  release's name and namespace:

  ```sh
  release=palantarr ns=palantarr
  server="$(kubectl -n "$ns" get deploy -l app.kubernetes.io/instance=$release,app.kubernetes.io/component=server -o name)"
  kubectl -n "$ns" exec "$server" -- palantarr-server backup - > palantarr.db
  kubectl -n "$ns" get secret "${server#deployment.apps/}" -o jsonpath='{.data.secret-key}' | base64 -d > secret-key
  ```

  (The Secret is `server.secretKey.existingSecret` instead, if you set it,
  and its key `server.secretKey.key`.)

  Plugins installed in-process are in the backup by their source and hash:
  restored, each module the volume doesn't hold (missing, or another
  release's) is fetched again from its source and checked. Plugins the
  Kubernetes installer deployed are in it by their image: restored beside
  a cluster without their pods, each is deployed again, with the signature
  verified when it was installed.

- **Restore:** stage a backup, then restart; the server swaps it in before it
  opens the database.

  ```sh
  kubectl -n "$ns" exec -i "$server" -- palantarr-server restore - < palantarr.db
  kubectl -n "$ns" rollout restart "$server"
  ```

  Onto a new install, the sealing key goes first: make its Secret from the
  saved value before installing, and name it.

  ```sh
  kubectl create namespace "$ns"
  kubectl -n "$ns" create secret generic palantarr-secret-key --from-file=secret-key=./secret-key
  helm upgrade --install "$release" oci://ghcr.io/palantarr/charts/palantarr -n "$ns" -f values.yaml \
    --set server.secretKey.existingSecret=palantarr-secret-key
  ```

- **Upgrade:** back up (above), check the backup with the new version
  (below), then `helm upgrade` to it.
- **Roll back:** `helm rollback` (or an upgrade to the previous version),
  then restore the backup taken before the upgrade. The old version on the
  upgraded data isn't a rollback: at best it refuses to start.
- **Checking the data:** `palantarr-server check` says whether a build opens
  the data, and its stored secrets, with the key the server uses
  (`PALANTARR_SECRET_KEY`, else its key file). Before an upgrade, run the
  new version's image on a backup (`palantarr.db` in the current directory):

  ```sh
  docker run --rm --user "$(id -u)" -v "$PWD:/data" \
    -e PALANTARR_SECRET_KEY="$(kubectl -n "$ns" get secret "${server#deployment.apps/}" -o jsonpath='{.data.secret-key}' | base64 -d)" \
    ghcr.io/palantarr/images/palantarr-server:<new version> check
  ```

- **Space:** `backup -` and `check` copy the database inside `/data` first,
  and a staged restore waits there until the restart: each needs the
  database's size free on the volume, and for a backup or a restore the
  size of the users' own files too (`/data/files`), which are in it.

## Health

Every pod has startup, readiness and liveness probes on `/healthz`. The
server's checks its database answers, so a wedged store takes it out of
rotation and then restarts it; a plugin's and the web pod's say the process
answers.

Stopping, the server ends browsers' live-update streams at once (they
reconnect to the new pod), starts no scheduled job, and gives requests in
flight and running jobs a grace period; a plugin does the same for its own
([the contract](../developing/plugins/contract.md)).

The web pod is stateless: `web.replicas` above 1 adds a PodDisruptionBudget
that keeps one serving through a drain.

## Network policies

Enabled by default (`networkPolicy.enabled: true`). Everything in the
release's namespace is refused both ways unless one of these allows it:

- Server port `8080` (app API): reachable only from `palantarr-web`.
- Server port `8081` (plugin API): reachable only from pods labelled as
  palantarr plugins. Point every plugin at `http://<release>-server:8081`.
- Web app and login pods: reachable only from the ingress controller.
- Each plugin pod: reachable only from `palantarr-server`.
- Out of a plugin: the server's `8081` (other plugins only through it),
  DNS, and the public internet: not the cluster, the LAN or a cloud's
  metadata address. Out of the server: plugins, DNS, the public internet
  (plugin indexes) and, with the installer, the Kubernetes API. The web
  app reaches only the server; the login, its provider.
- `networkPolicy.upstreams`: NetworkPolicy peers the server and plugins
  may reach besides, for an upstream on the LAN or in the cluster, or the
  telemetry collector (the plugin chart has its own). A policy can't name
  hosts, so give an address or a selector:

  ```yaml
  networkPolicy:
    upstreams:
      - ipBlock: { cidr: 192.168.1.20/32 }
      - namespaceSelector: { matchLabels: { kubernetes.io/metadata.name: media } }
  ```

  A plugin whose tool usually runs on your network (its manifest's
  `upstream: local`) needs one: the store's Helm instructions name a
  private range to replace with its address, and the store says so for a
  plugin the installer deploys (it takes this chart's `upstreams`).

- DNS goes only to `networkPolicy.dns` (both charts): kube-dns's pods in
  `kube-system` by default. A node-local cache is an address, e.g.
  `- ipBlock: { cidr: 169.254.20.10/32 }`; `[]` lets port 53 out anywhere.
- The Kubernetes API's addresses are looked up at install;
  `networkPolicy.kubernetesApi` gives them where that can't (`helm template`).

Set `networkPolicy.ingressNamespaceSelector` to your ingress controller's
namespace (`ingress-nginx` by default; `kube-system` for Traefik on k3s; a
Gateway's proxies' namespace), and `networkPolicy.ingressPodSelector` to its
pods (ingress-nginx's controller by default), so nothing else in that
namespace reaches the web app or the login. Pages that hang once signed in
are these naming no pod of the controller's. If
plugins run in other namespaces, set `networkPolicy.pluginNamespaceSelector` on
the server chart and `networkPolicy.serverNamespaceSelector` on each plugin.

NetworkPolicies only take effect when your cluster's CNI enforces them; if it
does not, keep the server Service unexposed.

## Versions and updates

Each image carries its version (`PALANTARR_VERSION`) and commit. The sidebar
shows the version, and open browser tabs display a reload banner whenever the
server they talk to is redeployed with a newer build.

Back up before every upgrade, Argo CD's syncs included: the old version on
upgraded data isn't a rollback ([Storage and upgrades](#storage-and-upgrades)).
