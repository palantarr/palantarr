//! The Cluster Status Home widget: a card a node, with its sparklines and
//! disks; and reading Kubernetes' quantities.

use std::collections::{BTreeMap, VecDeque};

use palantarr_sdk::runtime::PluginError;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    ClusterTarget, Kubernetes,
    prometheus::{PromSnapshot, fetch_prometheus},
    upstream::{K8sList, K8sNode, K8sNodeMetrics, k8s_get},
};

const HISTORY_LEN: usize = 30;

/// In-memory rolling samples used for sparklines when Prometheus is not configured.
#[derive(Clone, Debug, Default)]
pub(crate) struct NodeHistory {
    cpu: VecDeque<f64>,
    mem: VecDeque<f64>,
}

impl NodeHistory {
    fn push(&mut self, cpu: Option<f64>, mem: Option<f64>) {
        if let Some(c) = cpu {
            if self.cpu.len() >= HISTORY_LEN {
                self.cpu.pop_front();
            }
            self.cpu.push_back(round1(c));
        }
        if let Some(m) = mem {
            if self.mem.len() >= HISTORY_LEN {
                self.mem.pop_front();
            }
            self.mem.push_back(round1(m));
        }
    }
}

impl Kubernetes {
    pub(crate) async fn status_payload(&self) -> Result<Value, PluginError> {
        let cfg = self.resolve_config()?;
        if cfg.targets.is_empty() {
            return Ok(json!({
                "clusters": [],
                "nodes": [],
                "warnings": ["No Kubernetes cluster configured. Enable in-cluster RBAC, set apiUrl + token, or provide a read-only kubeconfig."],
            }));
        }

        let mut warnings = Vec::new();
        let prom = match &cfg.prometheus_url {
            Some(url) => match fetch_prometheus(url, cfg.prometheus_token.as_deref(), cfg.skip_tls_verify).await {
                Ok(snap) => Some(snap),
                Err(e) => {
                    warnings.push(format!("Prometheus enrichment unavailable: {e}"));
                    None
                }
            },
            None => None,
        };

        let mut clusters = Vec::new();
        let mut nodes_out: Vec<NodeCard> = Vec::new();

        for target in &cfg.targets {
            clusters.push(target.name.clone());
            let k8s_nodes: K8sList<K8sNode> = match k8s_get(target, "/api/v1/nodes").await {
                Ok(list) => list,
                Err(e) => {
                    warnings.push(format!("{}: {e}", target.name));
                    continue;
                }
            };
            let metrics_map =
                match k8s_get::<K8sList<K8sNodeMetrics>>(target, "/apis/metrics.k8s.io/v1beta1/nodes").await {
                    Ok(list) => list
                        .items
                        .into_iter()
                        .map(|m| (m.metadata.name, m.usage))
                        .collect::<BTreeMap<String, BTreeMap<String, String>>>(),
                    Err(_) => BTreeMap::new(),
                };

            let there = |name: &String| k8s_nodes.items.iter().any(|n| n.metadata.name == *name);
            self.history.lock().expect("history mutex").retain(|(of, node), _| *of != target.name || there(node));
            for node in &k8s_nodes.items {
                nodes_out.push(self.node_card(target, node, &metrics_map, prom.as_ref()));
            }
        }

        nodes_out.sort_by(|a, b| (&a.cluster, &a.name).cmp(&(&b.cluster, &b.name)));
        Ok(json!({ "clusters": clusters, "nodes": nodes_out, "warnings": warnings }))
    }

    /// One node's card: its capacity, its usage from Prometheus or else the
    /// metrics server, and the history that feeds its sparklines.
    fn node_card(
        &self,
        target: &ClusterTarget,
        node: &K8sNode,
        metrics_map: &BTreeMap<String, BTreeMap<String, String>>,
        prom: Option<&PromSnapshot>,
    ) -> NodeCard {
        let name = node.metadata.name.clone();
        let ready = node_ready(node);
        let arch = node.status.node_info.architecture.clone();
        let cpu_cap = parse_cpu_cores(node.status.capacity.get("cpu").map(String::as_str).unwrap_or("0"));
        let mem_cap_bytes = parse_bytes(node.status.capacity.get("memory").map(String::as_str).unwrap_or("0"));
        let eph_cap_bytes =
            parse_bytes(node.status.capacity.get("ephemeral-storage").map(String::as_str).unwrap_or("0"));
        let eph_alloc_bytes =
            parse_bytes(node.status.allocatable.get("ephemeral-storage").map(String::as_str).unwrap_or("0"));

        // Metrics-server usage fallback.
        let (ms_cpu_pct, ms_mem_pct) = metrics_map.get(&name).map_or((None, None), |usage| {
            let c = usage.get("cpu").map(|v| parse_cpu_cores(v));
            let m = usage.get("memory").map(|v| parse_bytes(v));
            let cp = c.filter(|_| cpu_cap > 0.0).map(|u| (u / cpu_cap * 100.0).clamp(0.0, 100.0));
            let mp = m.filter(|_| mem_cap_bytes > 0.0).map(|u| (u / mem_cap_bytes * 100.0).clamp(0.0, 100.0));
            (cp, mp)
        });

        let internal_ip = node_internal_ip(node);
        let prom_node = prom.map(|p| p.for_node(&name, internal_ip.as_deref()));

        let cpu_pct = prom_node.as_ref().and_then(|p| p.cpu_current).or(ms_cpu_pct).map(round1);
        let mem_pct = prom_node.as_ref().and_then(|p| p.mem_current).or(ms_mem_pct).map(round1);
        let net_kbs = prom_node.as_ref().and_then(|p| p.net_current).map(round1);
        let gpu_pct = prom_node.as_ref().and_then(|p| p.gpu_current).map(round1);
        let temp_c = prom_node.as_ref().and_then(|p| p.temp_current).map(round1);

        // Update in-memory rolling history so sparklines grow even without Prometheus.
        let (buf_cpu, buf_mem) = {
            let mut guard = self.history.lock().expect("history mutex");
            let entry = guard.entry((target.name.clone(), name.clone())).or_default();
            entry.push(cpu_pct, mem_pct);
            (entry.cpu.iter().copied().collect::<Vec<_>>(), entry.mem.iter().copied().collect::<Vec<_>>())
        };

        let hist_cpu =
            prom_node.as_ref().filter(|p| !p.cpu_history.is_empty()).map(|p| p.cpu_history.clone()).unwrap_or(buf_cpu);
        let hist_mem =
            prom_node.as_ref().filter(|p| !p.mem_history.is_empty()).map(|p| p.mem_history.clone()).unwrap_or(buf_mem);
        let hist_net = prom_node.as_ref().map(|p| p.net_history.clone()).unwrap_or_default();
        let hist_gpu = prom_node.as_ref().map(|p| p.gpu_history.clone()).unwrap_or_default();
        let hist_temp = prom_node.as_ref().map(|p| p.temp_history.clone()).unwrap_or_default();

        let mut disks = prom_node.as_ref().map(|p| p.disks.clone()).unwrap_or_default();
        if disks.is_empty() && eph_cap_bytes > 0.0 {
            let used = (eph_cap_bytes - eph_alloc_bytes).max(0.0);
            let pct = (used / eph_cap_bytes * 100.0).clamp(0.0, 100.0);
            disks.push(DiskBar {
                device: "ephemeral".into(),
                mount: "/".into(),
                used_bytes: used,
                total_bytes: eph_cap_bytes,
                pct: round1(pct),
            });
        }

        NodeCard {
            cluster: target.name.clone(),
            name,
            ready,
            arch,
            spec: format_node_spec(node, cpu_cap, mem_cap_bytes),
            cpu_pct,
            mem_pct,
            net_kbs,
            gpu_pct,
            temp_c,
            history: NodeSparklines { cpu: hist_cpu, mem: hist_mem, net: hist_net, gpu: hist_gpu, temp: hist_temp },
            disks,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct NodeCard {
    cluster: String,
    name: String,
    ready: bool,
    arch: String,
    spec: String,
    cpu_pct: Option<f64>,
    mem_pct: Option<f64>,
    net_kbs: Option<f64>,
    gpu_pct: Option<f64>,
    temp_c: Option<f64>,
    history: NodeSparklines,
    disks: Vec<DiskBar>,
}

#[derive(Clone, Debug, Default, Serialize)]
struct NodeSparklines {
    cpu: Vec<f64>,
    mem: Vec<f64>,
    net: Vec<f64>,
    gpu: Vec<f64>,
    temp: Vec<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct DiskBar {
    pub(crate) device: String,
    pub(crate) mount: String,
    pub(crate) used_bytes: f64,
    pub(crate) total_bytes: f64,
    pub(crate) pct: f64,
}

pub(crate) fn node_ready(n: &K8sNode) -> bool {
    n.status.conditions.iter().any(|c| c.kind == "Ready" && c.status == "True")
}

fn node_internal_ip(n: &K8sNode) -> Option<String> {
    n.status.addresses.iter().find(|a| a.kind == "InternalIP").map(|a| a.address.clone())
}

pub(crate) fn node_role(n: &K8sNode) -> String {
    if n.metadata.labels.contains_key("node-role.kubernetes.io/control-plane")
        || n.metadata.labels.contains_key("node-role.kubernetes.io/master")
    {
        "control-plane".into()
    } else {
        "worker".into()
    }
}

/// Parses Kubernetes CPU quantities (`"4"`, `"250m"`, `"150000000n"`, `"500u"`) into cores.
pub fn parse_cpu_cores(s: &str) -> f64 {
    let s = s.trim();
    if let Some(v) = s.strip_suffix('n') {
        v.parse::<f64>().unwrap_or(0.0) / 1e9
    } else if let Some(v) = s.strip_suffix('u') {
        v.parse::<f64>().unwrap_or(0.0) / 1e6
    } else if let Some(v) = s.strip_suffix('m') {
        v.parse::<f64>().unwrap_or(0.0) / 1e3
    } else {
        s.parse::<f64>().unwrap_or(0.0)
    }
}

/// Parses Kubernetes binary/SI byte quantities (`"16Gi"`, `"16384Mi"`, `"16777216Ki"`, `"128G"`, etc.).
pub fn parse_bytes(s: &str) -> f64 {
    const SUFFIXES: &[(&str, f64)] = &[
        ("Ki", 1024.0),
        ("Mi", palantarr_sdk::MIB),
        ("Gi", palantarr_sdk::GIB),
        ("Ti", 1_099_511_627_776.0),
        ("Pi", 1_125_899_906_842_624.0),
        ("K", 1e3),
        ("k", 1e3),
        ("M", 1e6),
        ("G", 1e9),
        ("T", 1e12),
        ("P", 1e15),
    ];
    let s = s.trim();
    for &(suf, mult) in SUFFIXES {
        if let Some(num) = s.strip_suffix(suf) {
            return num.parse::<f64>().unwrap_or(0.0) * mult;
        }
    }
    s.parse::<f64>().unwrap_or(0.0)
}

fn format_node_spec(node: &K8sNode, cpu_cores: f64, mem_bytes: f64) -> String {
    let labels = &node.metadata.labels;
    let ann = &node.metadata.annotations;
    let cpu_label = ann
        .get("palantarr.io/cpu-model")
        .or_else(|| labels.get("palantarr.io/cpu-model"))
        .or_else(|| labels.get("node.kubernetes.io/instance-type"))
        .map(String::as_str)
        .filter(|v| !v.is_empty())
        .unwrap_or(match node.status.node_info.architecture.as_str() {
            "arm64" => "aarch64",
            other if !other.is_empty() => other,
            _ => "cpu",
        });

    let cores = cpu_cores.round() as u64;
    let freq = ann.get("palantarr.io/cpu-freq").or_else(|| labels.get("palantarr.io/cpu-freq"));
    let core_part = match freq {
        Some(f) if !f.is_empty() => format!("{cores} cores @ {f}"),
        _ => format!("{cores} cores"),
    };

    let mem_gb = (mem_bytes / palantarr_sdk::GIB).round() as u64;
    let mut parts = vec![cpu_label.to_owned(), core_part, format!("{mem_gb} GB")];

    if let Some(gpu) = ann
        .get("palantarr.io/gpu-model")
        .or_else(|| labels.get("palantarr.io/gpu-model"))
        .or_else(|| labels.get("gpu.intel.com/product"))
        .or_else(|| labels.get("nvidia.com/gpu.product"))
        .filter(|v| !v.is_empty())
    {
        parts.push(gpu.clone());
    }
    parts.join(" · ")
}

pub(crate) fn round1(v: f64) -> f64 {
    palantarr_sdk::rounded(v, 1)
}

pub(crate) fn round2(v: f64) -> f64 {
    palantarr_sdk::rounded(v, 2)
}

// ── Unit & mocked-HTTP tests ────────────────────────────────────────────────

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::{AppRequest, runtime::Plugin};

    use super::*;
    use crate::tests::{sample_k8s_routes, sample_prom_routes, start_mock};

    #[test]
    fn parses_kubernetes_cpu_and_byte_quantities() {
        assert!((parse_cpu_cores("4") - 4.0).abs() < 1e-6);
        assert!((parse_cpu_cores("250m") - 0.25).abs() < 1e-6);
        assert!((parse_cpu_cores("1500000000n") - 1.5).abs() < 1e-6);
        assert!((parse_cpu_cores("500000u") - 0.5).abs() < 1e-6);

        assert_eq!(parse_bytes("16Gi"), 16.0 * 1_073_741_824.0);
        assert_eq!(parse_bytes("16384Mi"), 16.0 * 1_073_741_824.0);
        assert_eq!(parse_bytes("1024Ki"), 1_048_576.0);
        assert_eq!(parse_bytes("128G"), 128e9);
        assert_eq!(parse_bytes("4096"), 4096.0);
    }

    #[test]
    fn history_ring_buffer_caps_at_limit() {
        let mut h = NodeHistory::default();
        for i in 0..45 {
            h.push(Some(i as f64), Some((i * 2) as f64));
        }
        assert_eq!(h.cpu.len(), HISTORY_LEN);
        assert_eq!(h.mem.len(), HISTORY_LEN);
        assert_eq!(h.cpu.front().copied(), Some(15.0));
        assert_eq!(h.cpu.back().copied(), Some(44.0));
    }

    #[tokio::test]
    async fn a_node_thats_gone_keeps_no_history_and_another_clusters_does() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let node = |name: &str| json!({ "metadata": { "name": name }, "status": { "nodeInfo": {} } });
        let (first, second) = (json!({ "items": [node("a"), node("b")] }), json!({ "items": [node("b")] }));
        let asked_before = std::sync::atomic::AtomicBool::new(false);
        let up = Upstream::start(move |asked| match asked.path.as_str() {
            "/api/v1/nodes" if asked_before.swap(true, std::sync::atomic::Ordering::Relaxed) => Answer::json(&second),
            "/api/v1/nodes" => Answer::json(&first),
            _ => Answer::status(404),
        })
        .await;
        let target = |name: &str, api_url: &str| ClusterTarget {
            name: name.into(),
            api_url: api_url.into(),
            bearer_token: None,
            ca_pem: None,
            client_identity_pem: None,
            skip_tls_verify: false,
        };
        let plugin = Kubernetes::with_targets(vec![target("LAB", up.url())], None);
        plugin.history.lock().unwrap().insert(("OTHER".into(), "a".into()), NodeHistory::default());
        let kept = || plugin.history.lock().unwrap().keys().cloned().collect::<Vec<_>>();
        let of = |cluster: &str, node: &str| (cluster.to_owned(), node.to_owned());
        plugin.status_payload().await.unwrap();
        assert_eq!(kept(), [of("LAB", "a"), of("LAB", "b"), of("OTHER", "a")]);
        plugin.status_payload().await.unwrap();
        assert_eq!(kept(), [of("LAB", "b"), of("OTHER", "a")]);
    }

    #[tokio::test]
    async fn checks_status_widget_and_datasets_work_against_mock_k8s_and_prometheus() {
        let k8s_url = start_mock(sample_k8s_routes()).await;
        let prom_url = start_mock(sample_prom_routes()).await;
        let plugin = Kubernetes::with_targets(
            vec![ClusterTarget {
                name: "LAB".into(),
                api_url: k8s_url,
                bearer_token: Some("test-token".into()),
                ca_pem: None,
                client_identity_pem: None,
                skip_tls_verify: false,
            }],
            Some(prom_url),
        );

        // Doctor checks
        let c1 = plugin.check("clusters").await.unwrap();
        assert!(c1.ok, "{}", c1.message);
        assert!(c1.message.contains("LAB") && c1.message.contains("v1.31.2") && c1.message.contains("1/2 nodes ready"));
        let c2 = plugin.check("prometheus").await.unwrap();
        assert!(c2.ok, "{}", c2.message);
        assert!(c2.message.contains("2.55.0"));
        assert!(matches!(plugin.check("unknown").await, Err(PluginError::Unsupported)));

        // Home widget GET /v1/app/nodes
        let payload = plugin
            .app(AppRequest { method: "GET".into(), path: "nodes".into(), query: BTreeMap::new(), body: None })
            .await
            .unwrap();
        assert_eq!(payload["clusters"], json!(["LAB"]));
        let nodes = payload["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 2);
        // Sorted by name: valar-50 then valinor-53
        assert_eq!(nodes[0]["name"], "valar-50");
        assert_eq!(nodes[0]["ready"], false);
        assert_eq!(nodes[0]["spec"], "aarch64 · 4 cores · 16 GB");
        assert_eq!(nodes[0]["cpu_pct"], 25.0);
        assert_eq!(nodes[0]["mem_pct"], 25.0);

        assert_eq!(nodes[1]["name"], "valinor-53");
        assert_eq!(nodes[1]["ready"], true);
        assert_eq!(nodes[1]["spec"], "i5-8500T · 6 cores @ 3.5 GHz · 16 GB · UHD 630");
        assert_eq!(nodes[1]["cpu_pct"], 24.2); // from Prometheus
        assert_eq!(nodes[1]["disks"][0]["device"], "/dev/nvme0n1p4");
        assert_eq!(nodes[1]["disks"][0]["mount"], "/var");
        assert_eq!(nodes[1]["disks"][0]["pct"], 32.8);

        // Datasets
        let ds_nodes = plugin.dataset("nodes").await.unwrap();
        assert_eq!(ds_nodes.rows.len(), 2);
        assert_eq!(ds_nodes.rows[0]["role"], "control-plane");
        assert_eq!(ds_nodes.rows[0]["pods"], 1);
        assert_eq!(ds_nodes.rows[0]["cpu_pct"], 20.0);
        assert_eq!(ds_nodes.rows[0]["memory_pct"], 50.0);

        let ds_pods = plugin.dataset("pods").await.unwrap();
        assert_eq!(ds_pods.rows.len(), 2);
        assert_eq!(ds_pods.rows[0]["namespace"], "media");
        assert_eq!(ds_pods.rows[0]["restarts"], 2);
        assert_eq!(ds_pods.rows[1]["ready"], "no");

        let ds_deps = plugin.dataset("deployments").await.unwrap();
        assert_eq!(ds_deps.rows.len(), 2);
        assert_eq!(ds_deps.rows[0]["status"], "healthy");
        assert_eq!(ds_deps.rows[1]["status"], "degraded");

        assert!(matches!(plugin.dataset("unknown").await, Err(PluginError::Unsupported)));
        assert!(matches!(
            plugin
                .app(AppRequest { method: "POST".into(), path: "nope".into(), query: BTreeMap::new(), body: None })
                .await,
            Err(PluginError::BadRequest(_))
        ));
    }
}
