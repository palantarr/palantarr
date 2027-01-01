//! Kubernetes integration plugin: exposes a dynamic Cluster Status Home widget,
//! Doctor health checks, structured datasets (`nodes`, `pods`, `deployments`)
//! for self-service Reports, and seven canned Kubernetes reports — with no media types.

mod clusters;
mod datasets;
mod prometheus;
mod status;
mod tiles;
mod upstream;

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, CheckOutcome, DatasetRows, Doc, Fill, FillContent, Manifest, OfferedCapability, PluginCheck, Setting,
    SettingKind, Ui,
    runtime::{Plugin, PluginError, UiFile},
    service,
};
use serde_json::Value;

use crate::{
    datasets::{declared_datasets, declared_reports},
    prometheus::prom_buildinfo,
    status::{NodeHistory, node_ready},
    upstream::{K8sList, K8sNode, K8sVersion, k8s_get},
};

pub const ID: &str = "kubernetes-integration";

/// The Kubernetes integration plugin.
#[derive(Clone, Default)]
pub struct Kubernetes {
    override_config: Option<PluginConfig>,
    history: Arc<Mutex<BTreeMap<(String, String), NodeHistory>>>,
}

#[async_trait]
impl Plugin for Kubernetes {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            name: "Kubernetes".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(service::DASHBOARD_TILES)],
            settings: vec![
                Setting::new("inCluster", "Use in-cluster ServiceAccount", SettingKind::Bool)
                    .default_value(true)
                    .describe("Automatically read the mounted Kubernetes ServiceAccount when running inside a cluster."),
                Setting::new("clusterName", "Cluster badge name", SettingKind::Text)
            .example("LAB")
                    .default_value("CLUSTER")
                    .describe("Uppercase cluster label shown on node cards for in-cluster or API URL mode (e.g. LAB)."),
                Setting::new("apiUrl", "Kubernetes API URL", SettingKind::Url)
            .example("https://kubernetes.example:6443")
                    .describe("Optional external Kubernetes API server URL, e.g. https://kubernetes.example:6443."),
                Setting::new("token", "ServiceAccount bearer token", SettingKind::Secret)
                    .describe("Read-only bearer token for the external Kubernetes API URL."),
                Setting::new("caCert", "Cluster CA certificate (PEM)", SettingKind::Secret)
                    .describe("Optional PEM-encoded CA certificate for validating the Kubernetes API server."),
                Setting::new("kubeconfig", "Read-only kubeconfig (YAML)", SettingKind::Secret)
                    .describe("Optional kubeconfig YAML; supports multiple contexts to monitor several clusters at once."),
                Setting::new("prometheusUrl", "Prometheus / Thanos URL (optional)", SettingKind::Url)
            .example("http://prometheus-operated.monitoring.svc:9090")
                    .describe("Optional Prometheus-compatible endpoint for sparkline history, temperatures, GPU and mounted disk usage."),
                Setting::new("prometheusToken", "Prometheus bearer token (optional)", SettingKind::Secret)
                    .describe("Optional bearer token if Prometheus requires authentication."),
                Setting::new("skipTlsVerify", "Skip TLS certificate verification", SettingKind::Bool)
                    .default_value(false)
                    .describe("Only enable for lab clusters using self-signed certificates without a CA PEM."),
            ],
            fills: vec![Fill {
                id: "nodes".into(),
                slot: "home.widget".into(),
                label: "Cluster status".into(),
                order: 5,
                content: FillContent::Component {
                    ui: Ui { module: "nodes.js".into(), element: "palantarr-k8s-nodes".into() },
                },
                needs: Some("browse".into()),
                size: Some(palantarr_sdk::WidgetSize::new(12, 4).min(4, 3)),
                ..Default::default()
            }],
            checks: vec![
                PluginCheck { id: "clusters".into(), label: "Kubernetes API & nodes".into() },
                PluginCheck { id: "prometheus".into(), label: "Prometheus metrics".into() },
            ],
            datasets: declared_datasets(),
            reports: declared_reports(),
            docs: vec![
                Doc::operating(
                    "Cluster status",
                    "Live node status cards on Home and Kubernetes reports in Reports.",
                ),
                Doc::administering(
                    "Kubernetes",
                    "Least-privilege read-only RBAC, multi-cluster kubeconfig and Prometheus enrichment.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "clusters" => self.check_clusters().await,
            "prometheus" => self.check_prometheus().await,
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn app(&self, request: AppRequest) -> Result<Value, PluginError> {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "nodes") => self.status_payload().await,
            _ => Err(PluginError::BadRequest(format!("no {} {}", request.method, request.path))),
        }
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        match id {
            "nodes" => self.dataset_nodes().await,
            "pods" => self.dataset_pods().await,
            "deployments" => self.dataset_deployments().await,
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn handle_capability(&self, capability: &str, _payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DASHBOARD_TILES => self.dashboard_tiles().await,
            _ => Err(PluginError::Unsupported),
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "nodes.js" => Some(UiFile::module(include_str!("../ui/nodes.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

impl Kubernetes {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a plugin bound directly to explicit cluster/Prometheus targets (for tests).
    #[cfg(test)]
    fn with_targets(targets: Vec<ClusterTarget>, prometheus_url: Option<String>) -> Self {
        Self {
            override_config: Some(PluginConfig {
                targets,
                prometheus_url,
                prometheus_token: None,
                skip_tls_verify: false,
            }),
            history: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    async fn check_clusters(&self) -> Result<CheckOutcome, PluginError> {
        let cfg = match self.resolve_config() {
            Ok(c) => c,
            Err(e) => return Ok(CheckOutcome::failed(format!("configuration error: {e}"))),
        };
        if cfg.targets.is_empty() {
            return Ok(CheckOutcome::failed(
                "no cluster configured (enable in-cluster RBAC, set apiUrl + token, or provide kubeconfig)",
            ));
        }
        let mut ok_parts = Vec::new();
        let mut err_parts = Vec::new();
        for target in &cfg.targets {
            let version = k8s_get::<K8sVersion>(target, "/version").await;
            let nodes = k8s_get::<K8sList<K8sNode>>(target, "/api/v1/nodes").await;
            match (version, nodes) {
                (Ok(v), Ok(n)) => {
                    let ready = n.items.iter().filter(|x| node_ready(x)).count();
                    let ver = v.git_version.unwrap_or_else(|| "unknown".into());
                    ok_parts.push(format!("{} ({ver}, {ready}/{} nodes ready)", target.name, n.items.len()));
                }
                (Err(e), _) | (_, Err(e)) => err_parts.push(format!("{}: {e}", target.name)),
            }
        }
        if err_parts.is_empty() {
            Ok(CheckOutcome::ok(ok_parts.join("; ")))
        } else {
            let msg = if ok_parts.is_empty() {
                err_parts.join("; ")
            } else {
                format!("{} — ok: {}", err_parts.join("; "), ok_parts.join("; "))
            };
            Ok(CheckOutcome::failed(msg))
        }
    }

    async fn check_prometheus(&self) -> Result<CheckOutcome, PluginError> {
        let cfg = match self.resolve_config() {
            Ok(c) => c,
            Err(e) => return Ok(CheckOutcome::failed(format!("configuration error: {e}"))),
        };
        let Some(url) = cfg.prometheus_url else {
            return Ok(CheckOutcome::ok("not configured (using Kubernetes Metrics API)"));
        };
        match prom_buildinfo(&url, cfg.prometheus_token.as_deref(), cfg.skip_tls_verify).await {
            Ok(ver) => Ok(CheckOutcome::ok(format!("Prometheus reachable ({ver})"))),
            Err(e) => Ok(CheckOutcome::failed(format!("Prometheus unreachable: {e}"))),
        }
    }
}

/// Configuration for one Kubernetes cluster API endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterTarget {
    pub name: String,
    pub api_url: String,
    pub bearer_token: Option<String>,
    pub ca_pem: Option<Vec<u8>>,
    pub client_identity_pem: Option<Vec<u8>>,
    pub skip_tls_verify: bool,
}

#[derive(Clone, Debug, Default)]
struct PluginConfig {
    targets: Vec<ClusterTarget>,
    prometheus_url: Option<String>,
    prometheus_token: Option<String>,
    skip_tls_verify: bool,
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Kubernetes, Kubernetes::new());

// ── Unit & mocked-HTTP tests ────────────────────────────────────────────────

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::testing::{Answer, Upstream};
    use serde_json::json;

    use super::*;

    #[test]
    fn manifest_is_valid_with_no_media_types() {
        let m = Kubernetes::new().manifest();
        assert_eq!(m.problems(), Vec::<String>::new());
        assert!(m.media_types.is_empty());
        assert_eq!(m.fills.len(), 1);
        assert_eq!(m.fills[0].slot, "home.widget");
        assert_eq!(m.checks.len(), 2);
        assert_eq!(m.datasets.len(), 3);
        assert_eq!(m.reports.len(), 7);
        assert!(Kubernetes::new().ui_file("nodes.js").is_some());
        assert!(Kubernetes::new().ui_file("missing.js").is_none());
        assert!(Kubernetes::new().doc_file("operating.md").is_some());
        assert!(Kubernetes::new().doc_file("README.md").is_some());
        assert!(Kubernetes::new().doc_file("missing.md").is_none());
    }

    /// Tiny local HTTP mock server routing by path prefix for deterministic tests.
    pub(crate) async fn start_mock(routes: Vec<(String, u16, String)>) -> String {
        let up = Upstream::start(move |asked| {
            let target =
                if asked.query.is_empty() { asked.path.clone() } else { format!("{}?{}", asked.path, asked.query) };
            let (status, body) = routes
                .iter()
                .find(|(prefix, _, _)| target.starts_with(prefix))
                .map(|(_, s, b)| (*s, b.as_str()))
                .unwrap_or((404, r#"{"error":"not found"}"#));
            Answer::text("application/json", body).with_status(status)
        })
        .await;
        up.url().to_owned()
    }

    pub(crate) fn sample_k8s_routes() -> Vec<(String, u16, String)> {
        vec![
            ("/version".into(), 200, json!({"gitVersion": "v1.31.2"}).to_string()),
            (
                "/api/v1/nodes".into(),
                200,
                json!({
                    "items": [
                        {
                            "metadata": {
                                "name": "valinor-53",
                                "labels": {
                                    "node-role.kubernetes.io/control-plane": "",
                                    "palantarr.io/cpu-model": "i5-8500T",
                                    "palantarr.io/cpu-freq": "3.5 GHz",
                                    "gpu.intel.com/product": "UHD 630"
                                }
                            },
                            "status": {
                                "capacity": {"cpu": "6", "memory": "16Gi", "pods": "110", "ephemeral-storage": "126G"},
                                "allocatable": {"ephemeral-storage": "84.7G"},
                                "conditions": [{"type": "Ready", "status": "True"}],
                                "addresses": [{"type": "InternalIP", "address": "10.0.0.53"}],
                                "nodeInfo": {"architecture": "amd64", "osImage": "Talos (v1.8)", "kubeletVersion": "v1.31.2"}
                            }
                        },
                        {
                            "metadata": {"name": "valar-50", "labels": {}},
                            "status": {
                                "capacity": {"cpu": "4", "memory": "16Gi", "pods": "110"},
                                "conditions": [{"type": "Ready", "status": "False"}],
                                "addresses": [{"type": "InternalIP", "address": "10.0.0.50"}],
                                "nodeInfo": {"architecture": "arm64", "osImage": "Debian", "kubeletVersion": "v1.31.2"}
                            }
                        }
                    ]
                })
                .to_string(),
            ),
            (
                "/apis/metrics.k8s.io/v1beta1/nodes".into(),
                200,
                json!({
                    "items": [
                        {"metadata": {"name": "valinor-53"}, "usage": {"cpu": "1200m", "memory": "8Gi"}},
                        {"metadata": {"name": "valar-50"}, "usage": {"cpu": "1000m", "memory": "4Gi"}}
                    ]
                })
                .to_string(),
            ),
            (
                "/api/v1/pods".into(),
                200,
                json!({
                    "items": [
                        {
                            "metadata": {"name": "palantarr-0", "namespace": "media"},
                            "spec": {"nodeName": "valinor-53", "containers": [{}]},
                            "status": {"phase": "Running", "containerStatuses": [{"ready": true, "restartCount": 2}]}
                        },
                        {
                            "metadata": {"name": "coredns-1", "namespace": "kube-system"},
                            "spec": {"nodeName": "valar-50", "containers": [{}]},
                            "status": {"phase": "Pending", "containerStatuses": [{"ready": false, "restartCount": 0}]}
                        }
                    ]
                })
                .to_string(),
            ),
            (
                "/apis/apps/v1/deployments".into(),
                200,
                json!({
                    "items": [
                        {
                            "metadata": {"name": "palantarr", "namespace": "media"},
                            "spec": {"replicas": 2},
                            "status": {"readyReplicas": 2, "availableReplicas": 2, "unavailableReplicas": 0}
                        },
                        {
                            "metadata": {"name": "broken", "namespace": "media"},
                            "spec": {"replicas": 2},
                            "status": {"readyReplicas": 1, "availableReplicas": 1, "unavailableReplicas": 1}
                        }
                    ]
                })
                .to_string(),
            ),
        ]
    }

    pub(crate) fn sample_prom_routes() -> Vec<(String, u16, String)> {
        vec![
            ("/api/v1/status/buildinfo".into(), 200, json!({"status": "success", "data": {"version": "2.55.0"}}).to_string()),
            (
                "/api/v1/query_range".into(),
                200,
                json!({
                    "status": "success",
                    "data": {
                        "result": [
                            {"metric": {"node": "valinor-53"}, "values": [[1000, "18.5"], [1060, "24.2"]]}
                        ]
                    }
                })
                .to_string(),
            ),
            (
                "/api/v1/query?query=node_filesystem_size_bytes".into(),
                200,
                json!({
                    "status": "success",
                    "data": {
                        "result": [
                            {"metric": {"instance": "valinor-53:9100", "device": "/dev/nvme0n1p4", "mountpoint": "/var"}, "value": [1000, "126000000000"]}
                        ]
                    }
                })
                .to_string(),
            ),
            (
                "/api/v1/query?query=node_filesystem_avail_bytes".into(),
                200,
                json!({
                    "status": "success",
                    "data": {
                        "result": [
                            {"metric": {"instance": "valinor-53:9100", "device": "/dev/nvme0n1p4", "mountpoint": "/var"}, "value": [1000, "84700000000"]}
                        ]
                    }
                })
                .to_string(),
            ),
        ]
    }

    #[tokio::test]
    async fn unconfigured_plugin_reports_failed_cluster_check_and_ok_optional_prometheus() {
        let plugin = Kubernetes::with_targets(vec![], None);
        let c1 = plugin.check("clusters").await.unwrap();
        assert!(!c1.ok);
        let c2 = plugin.check("prometheus").await.unwrap();
        assert!(c2.ok);
        let payload = plugin
            .app(AppRequest { method: "GET".into(), path: "nodes".into(), query: BTreeMap::new(), body: None })
            .await
            .unwrap();
        assert_eq!(payload["nodes"], json!([]));
        assert!(!payload["warnings"].as_array().unwrap().is_empty());
    }
}

#[cfg(test)]
mod upstream_corpus {
    use palantarr_corpus::{self as corpus, Case, Upstream, outcome};
    use serde_json::json;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    async fn call(k: &Kubernetes, case: &Case) -> Value {
        match case.call.as_str() {
            "check.clusters" => json!(k.check("clusters").await.unwrap()),
            "dashboard.tiles" => outcome(k.dashboard_tiles().await),
            "dataset.pods" => outcome(k.dataset("pods").await),
            "dataset.deployments" => outcome(k.dataset("deployments").await),
            other => panic!("{}: no call {other}", case.case),
        }
    }

    #[tokio::test]
    async fn held_to_what_kubernetes_answers() {
        // What the cluster says about the machine it runs on is kept out.
        let up = Upstream::start(DIR).await.hiding(&[
            "bootID",
            "clusterIP",
            "clusterIPs",
            "hostIP",
            "hostIPs",
            "kernelVersion",
            "machineID",
            "managedFields",
            "podIP",
            "podIPs",
            "systemUUID",
        ]);
        let target = ClusterTarget {
            name: "LAB".into(),
            api_url: up.url().into(),
            bearer_token: Some(up.secret().into()),
            ca_pem: None,
            client_identity_pem: None,
            skip_tls_verify: false,
        };
        let k = Kubernetes::with_targets(vec![target], None);
        let mut results = vec![];
        for case in corpus::cases(DIR) {
            let got = call(&k, &case).await;
            results.push((case, got));
        }
        up.finish();
        corpus::check(&results);
    }
}
