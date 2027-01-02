{{- define "palantarr.fullname" -}}
{{- if contains .Chart.Name .Release.Name -}}
{{- .Release.Name | trunc 50 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name .Chart.Name | trunc 50 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{- /* What routes to the release, and the login is wired for: nginx or
       traefik (Ingresses), or gateway (Gateway API HTTPRoutes). */ -}}
{{- define "palantarr.ingressController" -}}
{{- $given := .Values.ingress.controller | default (include "palantarr.classController" .Values.ingress.className) -}}
{{- include "palantarr.controller" (list "ingress.controller" ($given | default "nginx")) -}}
{{- end -}}

{{- /* The media address's: its own, or the app's. */ -}}
{{- define "palantarr.mediaController" -}}
{{- $media := .Values.ingress.media -}}
{{- $given := $media.controller | default (include "palantarr.classController" $media.className) -}}
{{- include "palantarr.controller" (list "ingress.media.controller" ($given | default (include "palantarr.ingressController" .))) -}}
{{- end -}}

{{- /* The controller an ingress class is named after, if the chart knows it. */ -}}
{{- define "palantarr.classController" -}}
{{- if has . (list "nginx" "traefik") }}{{ . }}{{ end -}}
{{- end -}}

{{- /* (dict "root" $ "controller" <one> "parents" <a Gateway's parentRefs>):
       the pods a controller's requests come from, as a NetworkPolicy peer:
       networkPolicy's selectors, each where it's given, or where the
       controller runs as it's usually installed (Traefik on k3s: kube-system;
       a Gateway's proxies: the label Gateway API has them carry). */ -}}
{{- define "palantarr.fromController" -}}
{{- $in := dict "matchLabels" (dict "kubernetes.io/metadata.name" "ingress-nginx") -}}
{{- $pods := dict "matchLabels" (dict "app.kubernetes.io/name" "ingress-nginx" "app.kubernetes.io/component" "controller") -}}
{{- if eq .controller "traefik" -}}
{{- $in = dict "matchExpressions" (list (dict "key" "kubernetes.io/metadata.name" "operator" "In" "values" (list "kube-system" "traefik"))) -}}
{{- $pods = dict "matchLabels" (dict "app.kubernetes.io/name" "traefik") -}}
{{- else if and (eq .controller "gateway") .parents -}}
{{- $gateway := first .parents -}}
{{- $in = dict "matchLabels" (dict "kubernetes.io/metadata.name" ($gateway.namespace | default .root.Release.Namespace)) -}}
{{- $pods = dict "matchLabels" (dict "gateway.networking.k8s.io/gateway-name" $gateway.name) -}}
{{- end -}}
{{- $policy := .root.Values.networkPolicy -}}
{{- dict "namespaceSelector" ($policy.ingressNamespaceSelector | default $in) "podSelector" ($policy.ingressPodSelector | default $pods) | toJson -}}
{{- end -}}

{{- /* Every private address, as CIDRs: what a cluster's pods and its API have. */ -}}
{{- define "palantarr.privateAddresses" -}}
{{- list "10.0.0.0/8" "172.16.0.0/12" "192.168.0.0/16" "100.64.0.0/10" "fc00::/7" | toJson -}}
{{- end -}}

{{- /* (list <the value's name> <what it says>), if it's one the chart knows. */ -}}
{{- define "palantarr.controller" -}}
{{- $c := last . -}}
{{- if not (has $c (list "nginx" "traefik" "gateway")) -}}
{{- fail (printf "%s is %q: nginx, traefik or gateway" (first .) $c) -}}
{{- end -}}
{{- $c -}}
{{- end -}}

{{- /* The address large media comes by (ingress.media), if it has one. */ -}}
{{- define "palantarr.mediaAddress" -}}
{{- with .Values.ingress.media -}}
{{- if .host -}}
{{- $port := int (.port | default 443) -}}
https://{{ .host }}{{ if ne $port 443 }}:{{ $port }}{{ end }}
{{- end -}}
{{- end -}}
{{- end -}}

{{- /* The Secret holding the media address's certificate, where the apps are
       told its fingerprint from it: none where the values give the
       fingerprints, or name no Secret. */ -}}
{{- define "palantarr.mediaCertificate" -}}
{{- $media := .Values.ingress.media -}}
{{- if and $media.host (not $media.certificates) -}}
{{- $found := "" -}}
{{- range $media.tls -}}
{{- if and (not $found) (or (not .hosts) (has $media.host .hosts)) }}{{ $found = .secretName }}{{ end -}}
{{- end -}}
{{- $found -}}
{{- end -}}
{{- end -}}

{{- /* The user's headers, as a Traefik Middleware removes them. */ -}}
{{- define "palantarr.traefikStrip" -}}
customRequestHeaders:
  # An empty value removes the header.
  X-Auth-Request-Email: ""
  X-Auth-Request-Preferred-Username: ""
  X-Auth-Request-Picture: ""
  X-Auth-Request-User: ""
  X-Auth-Request-Groups: ""
  X-Auth-Request-Access-Token: ""
{{- end -}}

{{- define "palantarr.labels" -}}
app.kubernetes.io/part-of: palantarr
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version }}
{{- end -}}

{{- /* Server image name: lean by default (distributed), or wasm when in-process. */ -}}
{{- define "palantarr.serverImageName" -}}
{{- if eq ((.Values.global).pluginMode | default "distributed") "in-process" -}}
palantarr-server-wasm
{{- else -}}
palantarr-server
{{- end -}}
{{- end -}}

{{- /* (dict "root" $ "name" "palantarr-server") */ -}}
{{- define "palantarr.image" -}}
{{- $repo := .name -}}
{{- with .root.Values.image.registry }}{{ $repo = printf "%s/%s" . $repo }}{{ end -}}
{{ include "palantarr.imageRef" (dict "repo" $repo "image" .root.Values.image "appVersion" .root.Chart.AppVersion) }}
{{- end -}}

{{- /* Where browsers reach the release: the login redirects need it. */ -}}
{{- define "palantarr.baseUrl" -}}
{{- with .Values.ingress.publicUrl -}}
{{ trimSuffix "/" . }}
{{- else -}}
{{ ternary "https" "http" .Values.auth.cookieSecure }}://{{ .Values.ingress.host }}
{{- end -}}
{{- end -}}

{{- /* The issuer oauth2-proxy trusts: the bundled Dex, or the configured one. */ -}}
{{- define "palantarr.issuerUrl" -}}
{{- if .Values.auth.dex.enabled -}}
{{ include "palantarr.baseUrl" . }}/dex
{{- else -}}
{{ required "auth.oidc.issuerUrl is required (or auth.dex.enabled)" .Values.auth.oidc.issuerUrl }}
{{- end -}}
{{- end -}}

{{- /* The Secret with the cookie secret (and the bundled Dex's client). */ -}}
{{- define "palantarr.authCoreSecret" -}}
{{- .Values.auth.existingSecret | default (printf "%s-auth" (include "palantarr.fullname" .)) -}}
{{- end -}}

{{- /* The Secret with client-id and client-secret for oauth2-proxy (and Dex). */ -}}
{{- define "palantarr.authSecret" -}}
{{- if and .Values.auth.oidc.existingSecret (not .Values.auth.dex.enabled) -}}
{{ .Values.auth.oidc.existingSecret }}
{{- else -}}
{{ include "palantarr.authCoreSecret" . }}
{{- end -}}
{{- end -}}

{{- /* The Secret with the key plugins' tokens are derived from. */ -}}
{{- define "palantarr.tokenKeySecret" -}}
{{- .Values.pluginTokenKey.existingSecret | default (printf "%s-plugin-token-key" (include "palantarr.fullname" .)) -}}
{{- end -}}

{{- /* The Secret with each plugin's own token, under its id. */ -}}
{{- define "palantarr.tokensSecret" -}}
{{- printf "%s-plugin-tokens" (include "palantarr.fullname" .) -}}
{{- end -}}

{{- /* The Secret with the login secret, under login-secret (bootstrap Job). */ -}}
{{- define "palantarr.loginSecret" -}}
{{- printf "%s-login" (include "palantarr.fullname" .) -}}
{{- end -}}

{{- /* Behind a login, the login secret as an env entry, for the server and
       the web pod: the web pod sends it beside the login's user headers, and
       the server takes them only with it. */ -}}
{{- define "palantarr.loginSecretEnv" -}}
{{- if include "palantarr.requireAuth" . -}}
- name: PALANTARR_LOGIN_SECRET
  valueFrom: { secretKeyRef: { name: {{ include "palantarr.loginSecret" . }}, key: login-secret } }
{{- end }}
{{- end -}}

{{- /* Whether the app is told where to sign in: "true" or "". The chart's login
       takes its tokens, or the cluster's own does, as its admin says. */ -}}
{{- define "palantarr.appLogin" -}}
{{- if include "palantarr.externalAppLogin" . -}}true{{- else -}}
{{- $bearer := .Values.auth.bearerTokens -}}
{{- $provider := (.Values.auth.oauth2Proxy.provider | default dict).provider | default "oidc" -}}
{{- if and .Values.auth.enabled $bearer.enabled (has $bearer.appClientId $bearer.audiences) (eq $provider "oidc") -}}true{{- end -}}
{{- end -}}
{{- end -}}

{{- /* The cluster's own login takes the app's tokens (auth.external.appLogin):
       "true" or "". Refused where no such login is in front. */ -}}
{{- define "palantarr.externalAppLogin" -}}
{{- with .Values.auth.external.appLogin.issuerUrl -}}
{{- if or $.Values.auth.enabled (not (include "palantarr.login" $)) -}}
{{- fail "auth.external.appLogin is for a login of the cluster's own: name that in auth.external, with auth.enabled off (the chart's own login has auth.bearerTokens)" -}}
{{- end -}}
{{- if not (has (int $.Values.auth.external.appLogin.perDevice) (list 0 1 2 3)) -}}
{{- fail "auth.external.appLogin.perDevice is how many hex digits follow the client's ID: 0 to 3" -}}
{{- end -}}
true
{{- end -}}
{{- end -}}

{{- /* The ids of the plugin pods this release runs, comma-separated:
       plugins.run always, and the default plugins when nothing in the
       release can install them (distributed, without the Kubernetes
       installer). Otherwise the server installs the defaults. */ -}}
{{- define "palantarr.pluginPods" -}}
{{- $ids := .Values.plugins.run | default list -}}
{{- if and (eq ((.Values.global).pluginMode | default "distributed") "distributed") (not .Values.server.kubernetesInstaller.enabled) -}}
{{- range .Values.server.defaultPlugins }}{{ $ids = append $ids (splitList "@" . | first) }}{{ end -}}
{{- end -}}
{{- $ids | uniq | join "," -}}
{{- end -}}

{{- /* The plugins the deployment runs, comma-separated: its pods and
       plugins.external. Each gets its token derived, and starts on. */ -}}
{{- define "palantarr.deployedPlugins" -}}
{{- concat (splitList "," (include "palantarr.pluginPods" .) | compact) (.Values.plugins.external | default list) | uniq | join "," -}}
{{- end -}}

{{- /* Whether the web pod checks passwords for auth.basicAuth.paths: "true" or "". */ -}}
{{- define "palantarr.basicAuth" -}}
{{- if and .Values.ingress.enabled .Values.auth.enabled .Values.auth.basicAuth.paths -}}true{{- end -}}
{{- end -}}

{{- /* The Secret with the htpasswd list, under the key htpasswd. */ -}}
{{- define "palantarr.basicAuthSecret" -}}
{{- .Values.auth.basicAuth.existingSecret | default (printf "%s-basic-auth" (include "palantarr.fullname" .)) -}}
{{- end -}}

{{- /* What plugins' pods need besides the others', by id, as YAML: what
       plugins.pods gives, over what their own values files ask for. */ -}}
{{- define "palantarr.pluginNeeds" -}}
{{- $own := deepCopy (.Values.plugins.pods | default dict) -}}
{{- range $id, $needs := $own -}}
{{- range $k, $_ := $needs -}}
{{- if not (has $k (list "runs" "resources")) -}}
{{- fail (printf "plugins.pods.%s.%s: a plugin's pod is given runs and resources" $id $k) -}}
{{- end -}}
{{- end -}}
{{- end -}}
{{- toYaml (merge $own (.Files.Get "files/plugin-pods.yaml" | fromYaml)) -}}
{{- end -}}

{{- /* The shared plugin pod's arguments (_plugin-pod.tpl) for plugin `id`
       in this release, as YAML: (dict "root" $ "id" "" "installSource" ""),
       and "as", the plugin it's given all plugins.* has for where that isn't
       `id`: its needs, media and environment. */ -}}
{{- define "palantarr.pluginPodArgs" -}}
{{- $root := .root -}}
{{- $as := .as | default .id -}}
{{- $fullname := include "palantarr.fullname" $root -}}
{{- $name := printf "%s-plugin-%s" $fullname .id | trunc 63 | trimSuffix "-" -}}
{{- $selector := dict "app.kubernetes.io/instance" $root.Release.Name "app.kubernetes.io/component" "plugin" "palantarr.io/plugin" .id -}}
name: {{ $name }}
namespace: {{ $root.Release.Namespace }}
labels:
  {{- include "palantarr.labels" $root | nindent 2 }}
  {{- toYaml $selector | nindent 2 }}
selector:
  {{- toYaml $selector | nindent 2 }}
image: {{ include "palantarr.image" (dict "root" $root "name" (printf "palantarr-plugin-%s" .id)) }}
pullPolicy: {{ $root.Values.image.pullPolicy }}
pullSecrets:
  {{- toYaml $root.Values.image.pullSecrets | nindent 2 }}
{{- with $root.Values.plugins.media }}
{{- if has $as .plugins }}
media:
  {{- toYaml (merge (dict "enabled" true) (omit . "plugins")) | nindent 2 }}
{{- end }}
{{- end }}
serverUrl: {{ printf "http://%s-server:8081" $fullname }}
installSource: {{ .installSource }}
installName: {{ $root.Release.Name }}
tokenSecret: {{ include "palantarr.tokensSecret" $root }}
tokenKey: {{ .id }}
otlpEndpoint: {{ $root.Values.observability.otlpEndpoint | quote }}
logFormat: {{ $root.Values.observability.logFormat | quote }}
logLevel: {{ $root.Values.plugins.logLevel | quote }}
env:
  {{- range $k, $v := index ($root.Values.plugins.env | default dict) $as | default dict }}
  {{- if kindIs "map" $v }}
  - {{ merge (dict "name" $k) $v | toJson }}
  {{- else }}
  - { name: {{ $k }}, value: {{ $v | quote }} }
  {{- end }}
  {{- end }}
{{- $needs := index (include "palantarr.pluginNeeds" $root | fromYaml) $as | default dict }}
resources:
  {{- toYaml (merge (deepCopy ($needs.resources | default dict)) $root.Values.plugins.resources) | nindent 2 }}
runs:
  {{- toYaml ($needs.runs | default dict) | nindent 2 }}
networkPolicy: {{ $root.Values.networkPolicy.enabled }}
upstreams:
  {{- toYaml $root.Values.networkPolicy.upstreams | nindent 2 }}
dns:
  {{- toYaml $root.Values.networkPolicy.dns | nindent 2 }}
serverSelector:
  app.kubernetes.io/instance: {{ $root.Release.Name }}
  app.kubernetes.io/component: server
{{- end -}}

{{- /* The objects of the plugin pod the server's Kubernetes installer makes,
       as a JSON list with the placeholders it fills in (__ID__, __NAME__,
       __IMAGE__, __VERSION__, __TOKEN__), with what plugin `as` is given, if
       one's named: (dict "root" $ "as" "") */ -}}
{{- define "palantarr.installerPod" -}}
{{- $args := include "palantarr.pluginPodArgs" (dict "root" .root "id" "__ID__" "as" .as "installSource" "kubernetes") | fromYaml -}}
{{- $_ := set $args "name" "__NAME__" -}}
{{- $_ := set $args "installName" "__NAME__" -}}
{{- $_ := set $args "image" "__IMAGE__" -}}
{{- $_ := set $args "labels" (merge (dict "palantarr.dev/managed-by" "kubernetes-installer") $args.labels) -}}
{{- $_ := set $args "annotations" (dict "palantarr.dev/plugin-version" "__VERSION__") -}}
{{- $_ := set $args "tokenSecret" "__NAME__" -}}
{{- $_ := set $args "tokenKey" "plugin-token" -}}
{{- $objects := list (dict "apiVersion" "v1" "kind" "Secret" "type" "Opaque"
      "metadata" (dict "name" "__NAME__" "labels" $args.labels)
      "stringData" (dict "plugin-token" "__TOKEN__")) -}}
{{- range splitList "\n---\n" (include "palantarr.pluginPod" $args) -}}
{{- $objects = append $objects (fromYaml .) -}}
{{- end -}}
{{- toJson $objects -}}
{{- end -}}

{{- /* Every pod the installer may make, as JSON: `any` plugin's, and
       `by_id` those of the plugins given more: what they need (`needs`, whose
       that is met), media or an environment. Its ConfigMap's, and what its
       admission policy holds it to. */ -}}
{{- define "palantarr.installerPods" -}}
{{- $byId := dict -}}
{{- $needs := include "palantarr.pluginNeeds" . | fromYaml | keys | sortAlpha -}}
{{- $given := concat $needs (.Values.plugins.media.plugins | default list) (.Values.plugins.env | default dict | keys) | uniq -}}
{{- range $id := $given -}}
{{- $_ := set $byId $id (include "palantarr.installerPod" (dict "root" $ "as" $id) | fromJsonArray) -}}
{{- end -}}
{{- toJson (dict "any" (include "palantarr.installerPod" (dict "root" . "as" "") | fromJsonArray) "by_id" $byId "needs" $needs) -}}
{{- end -}}

{{- /* What the admission policy holds a plugin's pod to, from the objects
       the installer makes for it (`.`), as JSON: the parts its needs change.
       A mount that isn't readOnly doesn't say so, as the cluster keeps it. */ -}}
{{- define "palantarr.podHeldTo" -}}
{{- range . }}
{{- if eq .kind "Deployment" }}
{{- $pod := .spec.template.spec -}}
{{- $container := first $pod.containers -}}
{{- $mounts := list -}}
{{- range $container.volumeMounts }}{{ $mounts = append $mounts (ternary . (omit . "readOnly") .readOnly) }}{{ end -}}
{{- toJson (dict "volumes" ($pod.volumes | default list) "mounts" $mounts "resources" $container.resources
      "securityContext" $pod.securityContext "runtimeClassName" ($pod.runtimeClassName | default "")) -}}
{{- end }}
{{- end }}
{{- end -}}

{{- /* A value (from JSON) as a CEL literal an admission policy can compare
       an object's field to: every member dyn(), as CEL's literals are
       otherwise of one type. */ -}}
{{- define "palantarr.celLiteral" -}}
{{- if kindIs "map" . -}}
{{- $members := list -}}
{{- range $k, $v := . }}{{ $members = append $members (printf "%s: dyn(%s)" (toJson $k) (include "palantarr.celLiteral" $v)) }}{{ end -}}
{{ printf "{%s}" (join ", " $members) }}
{{- else if kindIs "slice" . -}}
{{- $members := list -}}
{{- range . }}{{ $members = append $members (printf "dyn(%s)" (include "palantarr.celLiteral" .)) }}{{ end -}}
{{ printf "[%s]" (join ", " $members) }}
{{- else if kindIs "float64" . -}}
{{ int64 . }}
{{- else -}}
{{ toJson . }}
{{- end -}}
{{- end -}}

{{- /*
An egress rule to the Kubernetes API: the addresses the cluster gives for
the `kubernetes` Service (a policy sees those, not the Service's), or
networkPolicy.kubernetesApi where given. Rendered without a cluster
(helm template), and with neither, there is none.
*/ -}}
{{- define "palantarr.kubernetesApi" -}}
{{- with .Values.networkPolicy.kubernetesApi }}
- to:
    {{- toYaml . | nindent 4 }}
{{- else }}
{{- $eps := lookup "v1" "Endpoints" "default" "kubernetes" }}
{{- range ($eps.subsets | default list) }}
- to:
    {{- range .addresses }}
    - ipBlock: { cidr: {{ .ip }}/32 }
    {{- end }}
  ports:
    {{- range .ports }}
    - { port: {{ .port }}, protocol: TCP }
    {{- end }}
{{- end }}
{{- end }}
{{- end -}}

{{- /* "true" when the server refuses requests without a user: a login is
wired, or server.requireAuth. It then needs server.admins, or the first to
sign in would be admin: the render fails without one. */ -}}
{{- define "palantarr.requireAuth" -}}
{{- if or (include "palantarr.login" .) .Values.server.requireAuth -}}
{{- if not .Values.server.admins -}}
{{- fail "server.admins: name at least one admin's email: behind a login the server won't start without one" -}}
{{- end -}}
true
{{- end -}}
{{- end -}}

{{- /* A login signs people in: the chart's, or the cluster's own. */ -}}
{{- define "palantarr.login" -}}
{{- $policy := and (eq (include "palantarr.ingressController" .) "gateway") (.Values.ingress.gateway | default dict).loginPolicy -}}
{{- with .Values.auth -}}
{{- if or .enabled .external.traefikMiddlewares .external.nginxAuthUrl .external.gatewayFilters $policy }}true{{ end -}}
{{- end -}}
{{- end -}}

{{- /* The pod's image pull Secrets (image.pullSecrets), if any. */ -}}
{{- define "palantarr.pullSecrets" -}}
{{- with .Values.image.pullSecrets }}
imagePullSecrets:
  {{- range . }}
  - name: {{ . }}
  {{- end }}
{{- end }}
{{- end -}}

{{/* The build the server and web app say they are, when given (image.version). */}}
{{- define "palantarr.buildEnv" -}}
{{- with .Values.image.version }}
- { name: PALANTARR_VERSION, value: {{ . | quote }} }
{{- end }}
{{- with .Values.image.commit }}
- { name: PALANTARR_COMMIT, value: {{ . | quote }} }
{{- end }}
{{- end -}}

{{/* The secret bootstrap's hook annotations, for its Job and what it needs
     before it runs (its account, role and network policy): before an
     install or upgrade's resources, or Argo CD's sync. */}}
{{- define "palantarr.bootstrapHook" -}}
helm.sh/hook: pre-install,pre-upgrade
helm.sh/hook-weight: "-10"
helm.sh/hook-delete-policy: before-hook-creation,hook-succeeded
argocd.argoproj.io/hook: PreSync
argocd.argoproj.io/hook-delete-policy: BeforeHookCreation,HookSucceeded
{{- end }}

{{- /* Gateway API (httproute.yaml). A rule's filter removing the user's
       headers a client could send. */ -}}
{{- define "palantarr.gatewayStrip" -}}
- type: RequestHeaderModifier
  requestHeaderModifier:
    remove: [X-Auth-Request-Email, X-Auth-Request-Preferred-Username, X-Auth-Request-Picture, X-Auth-Request-User, X-Auth-Request-Groups, X-Auth-Request-Access-Token]
{{- end -}}

{{- /* Over HTTPS, browsers told to keep to it (HSTS), as nginx and the Traefik
       Middleware do. */ -}}
{{- define "palantarr.gatewayHsts" -}}
- type: ResponseHeaderModifier
  responseHeaderModifier:
    set: [{ name: Strict-Transport-Security, value: max-age=31536000 }]
{{- end -}}

{{- /* A rule's backend and timeouts: (dict "backend" (dict "name" "" "port" 0) "timeouts" {}) */ -}}
{{- define "palantarr.gatewayBackend" -}}
backendRefs:
  - {{ toJson .backend }}
{{- with .timeouts }}
timeouts: {{ toJson . }}
{{- end }}
{{- end -}}

{{- /* A rule to the web pod without the login, its user's headers removed:
       (dict "name" string "paths" list "https" bool "backend" dict "timeouts" {}) */ -}}
{{- define "palantarr.gatewayOpenRule" -}}
- name: {{ .name }}
  matches:
    {{- range .paths }}
    - path: { type: PathPrefix, value: {{ . }} }
    {{- end }}
  filters:
    {{- include "palantarr.gatewayStrip" . | nindent 4 }}
    {{- if .https }}
    {{- include "palantarr.gatewayHsts" . | nindent 4 }}
    {{- end }}
  {{- include "palantarr.gatewayBackend" . | nindent 2 }}
{{- end -}}
