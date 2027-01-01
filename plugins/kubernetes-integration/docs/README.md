# Kubernetes integration

Connects palantarr to one or more Kubernetes clusters (and optionally Prometheus / Thanos) to provide:

- A dynamic **Cluster status** node grid widget on Home (`home.widget`)
- Live Doctor health checks (`clusters` and `prometheus`)
- Structured datasets (`nodes`, `pods`, `deployments`) for self-service **Reports**
- Canned reports in **Reports**
- Automatic **Services** tile discovery (`dashboard.tiles` capability) from annotated cluster Ingresses (`palantarr.io/dashboard-*` and `gethomepage.dev/*`) enriched with live pod readiness and restart status

## Authentication (least privilege first)

Never give palantarr a `cluster-admin` kubeconfig. Read-only, one of:

1. **The API's URL and a token**, for one cluster, palantarr's own included:
   apply the account [below](#least-privilege-read-only-rbac), then set
   `apiUrl` (its own cluster's is `https://kubernetes.default.svc`), and
   `token` and `caCert` from the account's Secret. `clusterName` is the badge
   on its cards.
2. **A read-only `kubeconfig`** with a context for each cluster: all their
   nodes on one Home widget and in every report.
3. **A mounted ServiceAccount** (`inCluster`, used when neither is set): only
   in a pod you write yourself, as palantarr's plugin chart mounts no account
   in a plugin's pod.

`caCert`, `skipTlsVerify`, client certificates and a mounted account need the
plugin's container: in-process, it reaches only a cluster whose certificate a
public authority signed, by its token.

The charts' NetworkPolicies keep a plugin off the cluster: name the API
server's address (`kubectl get endpointslices -l
kubernetes.io/service-name=kubernetes`) in the plugin chart's
`networkPolicy.upstreams`
([Network policies](../../../docs/administering/kubernetes.md#network-policies)).

### Least-privilege read-only RBAC

```yaml unchecked: a cluster's own objects, not the charts'
apiVersion: v1
kind: ServiceAccount
metadata:
  name: palantarr-kubernetes-readonly
  namespace: palantarr
---
apiVersion: v1
kind: Secret
type: kubernetes.io/service-account-token
metadata:
  name: palantarr-kubernetes-readonly
  namespace: palantarr
  annotations:
    kubernetes.io/service-account.name: palantarr-kubernetes-readonly
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata:
  name: palantarr-kubernetes-readonly
rules:
  - apiGroups: [""]
    resources: ["nodes", "pods"]
    verbs: ["get", "list"]
  - apiGroups: ["apps"]
    resources: ["deployments"]
    verbs: ["get", "list"]
  - apiGroups: ["networking.k8s.io"]
    resources: ["ingresses"]
    verbs: ["get", "list"]
  - apiGroups: ["metrics.k8s.io"]
    resources: ["nodes"]
    verbs: ["get", "list"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata:
  name: palantarr-kubernetes-readonly
roleRef:
  apiGroup: rbac.authorization.k8s.io
  kind: ClusterRole
  name: palantarr-kubernetes-readonly
subjects:
  - kind: ServiceAccount
    name: palantarr-kubernetes-readonly
    namespace: palantarr
```

```sh
kubectl -n palantarr get secret palantarr-kubernetes-readonly -o jsonpath='{.data.token}' | base64 -d
kubectl -n palantarr get secret palantarr-kubernetes-readonly -o jsonpath='{.data.ca\.crt}' | base64 -d
```

## Optional Prometheus enrichment

Without Prometheus, the widget uses Kubernetes **Metrics Server** (`metrics.k8s.io`) for CPU & memory usage and builds sparklines from an in-memory rolling sample buffer.

Setting `prometheusUrl` (pointing at Prometheus, VictoriaMetrics, or Thanos Querier with `node_exporter` metrics) adds:

- Immediate 30-minute sparkline history for **CPU**, **MEM**, and **NET**
- **TEMP** (`node_hwmon_temp_celsius` / `node_thermal_zone_temp`) and **GPU** (`intel_gpu_engine_busy_percent` / `DCGM_FI_DEV_GPU_UTIL` / `drm_gpu_busy_percent`) sparklines when exported
- Mounted filesystem progress bars (`node_filesystem_size_bytes` and `node_filesystem_avail_bytes`)

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `inCluster` | `PALANTARR_KUBERNETES_INTEGRATION_IN_CLUSTER` | `true` | Automatically read the mounted Kubernetes ServiceAccount when running inside a cluster. |
| `clusterName` | `PALANTARR_KUBERNETES_INTEGRATION_CLUSTER_NAME` | `CLUSTER` | Uppercase cluster label shown on node cards for in-cluster or API URL mode (e.g. LAB). |
| `apiUrl` | `PALANTARR_KUBERNETES_INTEGRATION_API_URL` |  | Optional external Kubernetes API server URL, e.g. https://kubernetes.example:6443. |
| `token` | `PALANTARR_KUBERNETES_INTEGRATION_TOKEN` |  | Read-only bearer token for the external Kubernetes API URL (secret). |
| `caCert` | `PALANTARR_KUBERNETES_INTEGRATION_CA_CERT` |  | Optional PEM-encoded CA certificate for validating the Kubernetes API server (secret). |
| `kubeconfig` | `PALANTARR_KUBERNETES_INTEGRATION_KUBECONFIG` |  | Optional kubeconfig YAML; supports multiple contexts to monitor several clusters at once (secret). |
| `prometheusUrl` | `PALANTARR_KUBERNETES_INTEGRATION_PROMETHEUS_URL` |  | Optional Prometheus-compatible endpoint for sparkline history, temperatures, GPU and mounted disk usage. |
| `prometheusToken` | `PALANTARR_KUBERNETES_INTEGRATION_PROMETHEUS_TOKEN` |  | Optional bearer token if Prometheus requires authentication (secret). |
| `skipTlsVerify` | `PALANTARR_KUBERNETES_INTEGRATION_SKIP_TLS_VERIFY` | `false` | Only enable for lab clusters using self-signed certificates without a CA PEM. |
