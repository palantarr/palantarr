{{- /*
A plugin's pod, Service and NetworkPolicy: the one way every palantarr
plugin runs on Kubernetes. Copied into each chart's templates by
.github/scripts/plugin-files.mjs (edit this file, never a copy); the main
chart also hands it to the server's Kubernetes installer, with placeholders.

  include "palantarr.pluginPod" (dict
    "name" ""             the Deployment's, the Service's and the policy's
    "namespace" ""
    "labels" (dict)       on every object, and the pod
    "selector" (dict)     the pod's, a subset of labels
    "annotations" (dict)  on the Deployment (optional)
    "image" "" "pullPolicy" ""
    "pullSecrets" (list)  image pull Secrets, by name (optional)
    "serverUrl" ""        the server's plugin API
    "installSource" ""    helm | kubernetes
    "installName" ""
    "pluginId" "" "pluginName" ""   (optional)
    "tokenSecret" "" "tokenKey" ""  the Secret and key of its own token,
                          derived for its id (optional: it waits for it)
    "otlpEndpoint" "" "logFormat" "" "logLevel" "" (optional; logLevel is
                          its RUST_LOG)
    "env" (list)          more of the container's environment
    "resources" (dict)
    "media" (dict)        mediaStorage: enabled, existingClaim, mountPath, readOnly,
                          more (other claims, each with its mountPath and
                          readOnly), runAsUser, runAsGroup (the user and group its files
                          are written as: the other apps' on the volume)
    "runs" (dict)         for a plugin that runs programs of its own:
                          sharedMemory, writable, programs, saves,
                          runtimeClassName, supplementalGroups (optional)
    "networkPolicy" true  only the server may reach it, and it reaches
                          only the server, DNS, the public internet and:
    "upstreams" (list)    NetworkPolicy peers (an upstream on the LAN or in
                          the cluster, the telemetry collector)
    "dns" (list)          the cluster DNS, as NetworkPolicy peers
    "serverSelector" (dict) "serverNamespaceSelector" (dict))
*/ -}}
{{- define "palantarr.pluginPod" -}}
{{- $media := .media | default dict -}}
{{- $runs := .runs | default dict -}}
{{- $volumes := include "palantarr.pluginVolumes" (dict "media" $media "runs" $runs) | fromYamlArray -}}
{{- $written := false -}}
{{- range $volumes }}{{ if and .persistentVolumeClaim (not .readOnly) }}{{ $written = true }}{{ end }}{{ end -}}
apiVersion: apps/v1
kind: Deployment
metadata:
  name: {{ .name }}
  namespace: {{ .namespace }}
  labels:
    {{- toYaml .labels | nindent 4 }}
  {{- with .annotations }}
  annotations:
    {{- toYaml . | nindent 4 }}
  {{- end }}
spec:
  # One replica, deliberately: the server knows a plugin by its id, and a
  # second replica would register the same id with its own key, each
  # overwriting the other's. A second copy is a second release with its own
  # pluginId (see docs/administering/plugins.md, "Several of one service").
  # For the same reason the old pod goes before the new one starts: stopping,
  # it tells the server, and the new one registers at once.
  replicas: 1
  # (Recreate, in effect: a change of type isn't one server-side apply can make.)
  strategy:
    type: RollingUpdate
    rollingUpdate:
      maxSurge: 0
      maxUnavailable: 1
  selector:
    matchLabels:
      {{- toYaml .selector | nindent 6 }}
  template:
    metadata:
      labels:
        {{- toYaml .labels | nindent 8 }}
    spec:
      automountServiceAccountToken: false
      securityContext:
        runAsNonRoot: true
        seccompProfile: { type: RuntimeDefault }
        {{- if $media.enabled }}
        {{- with $media.runAsUser }}
        runAsUser: {{ . }}
        {{- end }}
        {{- with $media.runAsGroup }}
        runAsGroup: {{ . }}
        {{- end }}
        {{- end }}
        {{- if $written }}
        fsGroup: {{ and $media.enabled $media.runAsGroup | default 65532 }}
        {{- end }}
        {{- with $runs.supplementalGroups }}
        supplementalGroups: {{ toJson . }}
        {{- end }}
      {{- with $runs.runtimeClassName }}
      runtimeClassName: {{ . }}
      {{- end }}
      {{- with .pullSecrets }}
      imagePullSecrets:
        {{- range . }}
        - name: {{ . }}
        {{- end }}
      {{- end }}
      {{- if $volumes }}
      volumes:
        {{- range $volumes }}
        {{- toYaml (list (omit . "mountPath" "readOnly")) | nindent 8 }}
        {{- end }}
      {{- end }}
      containers:
        - name: plugin
          image: {{ .image }}
          imagePullPolicy: {{ .pullPolicy | default "IfNotPresent" }}
          env:
            - { name: PORT, value: "8080" }
            - name: PALANTARR_SERVER_URL
              value: {{ .serverUrl | quote }}
            # Where the server reaches this plugin: its Service.
            - name: PALANTARR_PLUGIN_URL
              value: {{ printf "http://%s.%s.svc:8080" .name .namespace | quote }}
            - name: PALANTARR_INSTALL_SOURCE
              value: {{ .installSource | quote }}
            - name: PALANTARR_INSTALL_NAME
              value: {{ .installName | quote }}
            - name: PALANTARR_INSTALL_NAMESPACE
              value: {{ .namespace | quote }}
            {{- with .pluginId }}
            - name: PALANTARR_PLUGIN_ID
              value: {{ . | quote }}
            {{- end }}
            {{- with .pluginName }}
            - name: PALANTARR_PLUGIN_NAME
              value: {{ . | quote }}
            {{- end }}
            {{- if .tokenSecret }}
            - name: PALANTARR_PLUGIN_TOKEN
              valueFrom:
                secretKeyRef:
                  name: {{ .tokenSecret }}
                  key: {{ .tokenKey }}
            {{- end }}
            {{- if .otlpEndpoint }}
            - name: OTEL_EXPORTER_OTLP_ENDPOINT
              value: {{ .otlpEndpoint | quote }}
            {{- end }}
            {{- with .logFormat }}
            - name: PALANTARR_LOG_FORMAT
              value: {{ . | quote }}
            {{- end }}
            {{- with .logLevel }}
            - name: RUST_LOG
              value: {{ . | quote }}
            {{- end }}
            {{- with .env }}
            {{- toYaml . | nindent 12 }}
            {{- end }}
          {{- if $volumes }}
          volumeMounts:
            {{- range $volumes }}
            - name: {{ .name }}
              mountPath: {{ .mountPath | quote }}
              readOnly: {{ .readOnly }}
            {{- end }}
          {{- end }}
          ports:
            - { name: http, containerPort: 8080 }
          startupProbe:
            httpGet: { path: /healthz, port: http }
            periodSeconds: 2
            failureThreshold: 60
          readinessProbe:
            httpGet: { path: /healthz, port: http }
            timeoutSeconds: 3
          livenessProbe:
            httpGet: { path: /healthz, port: http }
            # Lenient: a slow pod on a busy node is not a dead one.
            periodSeconds: 20
            timeoutSeconds: 5
            failureThreshold: 6
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities: { drop: [ALL] }
          resources:
            {{- toYaml .resources | nindent 12 }}
---
apiVersion: v1
kind: Service
metadata:
  name: {{ .name }}
  namespace: {{ .namespace }}
  labels:
    {{- toYaml .labels | nindent 4 }}
spec:
  selector:
    {{- toYaml .selector | nindent 4 }}
  ports:
    - { name: http, port: 8080, targetPort: http }
{{- if .networkPolicy }}
---
# Only the palantarr server may reach the plugin: it's the only thing that
# asks plugins anything. The plugin reaches the server's plugin API (other
# plugins only through it), DNS, the public internet and its upstreams.
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: {{ .name }}
  namespace: {{ .namespace }}
  labels:
    {{- toYaml .labels | nindent 4 }}
spec:
  podSelector:
    matchLabels:
      {{- toYaml .selector | nindent 6 }}
  policyTypes: [Ingress, Egress]
  ingress:
    - from:
        - podSelector:
            matchLabels:
              {{- toYaml .serverSelector | nindent 14 }}
          {{- with .serverNamespaceSelector }}
          namespaceSelector:
            {{- toYaml . | nindent 12 }}
          {{- end }}
      ports:
        - { port: 8080, protocol: TCP }
  egress:
    - to:
        - podSelector:
            matchLabels:
              {{- toYaml .serverSelector | nindent 14 }}
          {{- with .serverNamespaceSelector }}
          namespaceSelector:
            {{- toYaml . | nindent 12 }}
          {{- end }}
      ports:
        - { port: 8081, protocol: TCP }
    {{- include "palantarr.egressOut" (dict "dns" .dns "upstreams" .upstreams) | nindent 4 }}
{{- end }}
{{- end }}

{{- /*
(dict "media" (dict) "runs" (dict)): a plugin pod's volumes, a list, each with
its mountPath and whether it's readOnly: the shared media and the other claims
of media, the memory and
folders its programs write in (gone with the pod), and the claims its
programs and what they save are kept on.
*/ -}}
{{- define "palantarr.pluginVolumes" -}}
{{- $out := list -}}
{{- with .media }}
{{- if .enabled }}
{{- $claim := dict "claimName" (required "mediaStorage.existingClaim is required when mediaStorage.enabled is true" .existingClaim) -}}
{{- $out = append $out (dict "name" "media" "persistentVolumeClaim" $claim "mountPath" (.mountPath | default "/media") "readOnly" (.readOnly | default false)) -}}
{{- end }}
{{- range $i, $more := .more }}
{{- $claim := dict "claimName" (required "mediaStorage.more: each has an existingClaim" $more.existingClaim) -}}
{{- $path := required "mediaStorage.more: each has a mountPath" $more.mountPath -}}
{{- $out = append $out (dict "name" (printf "media-%d" $i) "persistentVolumeClaim" $claim "mountPath" $path "readOnly" ($more.readOnly | default false)) -}}
{{- end }}
{{- end }}
{{- with .runs.sharedMemory }}
{{- $out = append $out (dict "name" "shared-memory" "emptyDir" (dict "medium" "Memory" "sizeLimit" .) "mountPath" "/dev/shm" "readOnly" false) -}}
{{- end }}
{{- range $i, $folder := .runs.writable }}
{{- $size := required "runs.writable: each folder has a sizeLimit" $folder.sizeLimit -}}
{{- $out = append $out (dict "name" (printf "writable-%d" $i) "emptyDir" (dict "sizeLimit" $size) "mountPath" $folder.path "readOnly" false) -}}
{{- end }}
{{- range $name := list "programs" "saves" }}
{{- with get $.runs $name }}
{{- if .existingClaim }}
{{- $out = append $out (dict "name" $name "persistentVolumeClaim" (dict "claimName" .existingClaim) "mountPath" .mountPath "readOnly" (.readOnly | default false)) -}}
{{- end }}
{{- end }}
{{- end }}
{{- toYaml $out }}
{{- end }}

{{- /* (dict "repo" <repository> "image" .Values.image "appVersion" .Chart.AppVersion):
the image by its tag, and while no tag is set, by the digest a release's chart
holds for it in image.digests (by the repository's last part). */ -}}
{{- define "palantarr.imageRef" -}}
{{- $digest := and (not .image.tag) (get (.image.digests | default dict) (splitList "/" .repo | last)) -}}
{{ .repo }}:{{ .image.tag | default .appVersion }}{{ with $digest }}@{{ . }}{{ end }}
{{- end -}}

{{- /*
DNS, to `.`: the cluster's DNS, as NetworkPolicy peers (networkPolicy.dns).
None given, port 53 anywhere.
*/ -}}
{{- define "palantarr.dnsEgress" -}}
- ports:
    - { port: 53, protocol: UDP }
    - { port: 53, protocol: TCP }
{{- with . }}
  to:
    {{- toYaml . | nindent 4 }}
{{- end }}
{{- end }}

{{- /*
(dict "dns" (list) "upstreams" (list)): the way out every palantarr pod
that needs one shares: DNS (palantarr.dnsEgress), the public internet (not
private, shared, loopback or link-local addresses, so not the cluster, the
LAN or a cloud's metadata service), and `upstreams`, a list of
NetworkPolicy peers. NetworkPolicy can't name hosts, so that's what
reaching an upstream by name allows.
*/ -}}
{{- define "palantarr.egressOut" -}}
{{ include "palantarr.dnsEgress" .dns }}
- to:
    - ipBlock:
        cidr: 0.0.0.0/0
        except: [10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.168.0.0/16]
    - ipBlock:
        cidr: ::/0
        except: ["fc00::/7", "fe80::/10", "::1/128"]
{{- with .upstreams }}
- to:
    {{- toYaml . | nindent 4 }}
{{- end }}
{{- end }}
