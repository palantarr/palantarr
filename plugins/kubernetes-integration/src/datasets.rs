//! The `nodes`, `pods` and `deployments` datasets, and the reports over
//! them.

use std::collections::BTreeMap;

use palantarr_sdk::{Dataset, DatasetRows, Field, FieldKind, PluginReport, runtime::PluginError};
use serde_json::json;

use crate::{
    ID, Kubernetes,
    status::{node_ready, node_role, parse_bytes, parse_cpu_cores, round1, round2},
    upstream::{K8sDeployment, K8sList, K8sNode, K8sNodeMetrics, K8sPod, k8s_get},
};

impl Kubernetes {
    pub(crate) async fn dataset_nodes(&self) -> Result<DatasetRows, PluginError> {
        let cfg = self.resolve_config()?;
        let mut rows = Vec::new();
        for target in &cfg.targets {
            let nodes: K8sList<K8sNode> = k8s_get(target, "/api/v1/nodes").await.map_err(PluginError::Upstream)?;
            let metrics = k8s_get::<K8sList<K8sNodeMetrics>>(target, "/apis/metrics.k8s.io/v1beta1/nodes")
                .await
                .inspect_err(|e| tracing::warn!(cluster = %target.name, error = %e, "the nodes' use can't be read: shown as none"))
                .map(|l| {
                    l.items
                        .into_iter()
                        .map(|m| (m.metadata.name, m.usage))
                        .collect::<BTreeMap<String, BTreeMap<String, String>>>()
                })
                .unwrap_or_default();
            let pod_counts = k8s_get::<K8sList<K8sPod>>(target, "/api/v1/pods")
                .await
                .inspect_err(
                    |e| tracing::warn!(cluster = %target.name, error = %e, "the pods can't be read: shown as none"),
                )
                .map(|l| {
                    let mut m: BTreeMap<String, u64> = BTreeMap::new();
                    for p in l.items {
                        if let Some(n) = p.spec.node_name {
                            *m.entry(n).or_default() += 1;
                        }
                    }
                    m
                })
                .unwrap_or_default();

            for n in nodes.items {
                let name = n.metadata.name.clone();
                let cpu_cores = parse_cpu_cores(n.status.capacity.get("cpu").map(String::as_str).unwrap_or("0"));
                let mem = parse_bytes(n.status.capacity.get("memory").map(String::as_str).unwrap_or("0"));
                let pods_cap: u64 = n.status.capacity.get("pods").and_then(|v| v.parse().ok()).unwrap_or(0);
                let (cpu_used, mem_used) = metrics.get(&name).map_or((0.0, 0.0), |u| {
                    let c = u.get("cpu").map(|v| parse_cpu_cores(v)).unwrap_or(0.0);
                    let m = u.get("memory").map(|v| parse_bytes(v)).unwrap_or(0.0);
                    (c, m)
                });
                let cpu_pct =
                    if cpu_cores > 0.0 { round1((cpu_used / cpu_cores * 100.0).clamp(0.0, 100.0)) } else { 0.0 };
                let mem_pct = if mem > 0.0 { round1((mem_used / mem * 100.0).clamp(0.0, 100.0)) } else { 0.0 };
                let pods = pod_counts.get(&name).copied().unwrap_or(0);
                rows.push(BTreeMap::from([
                    ("cluster".into(), json!(target.name)),
                    ("node".into(), json!(name)),
                    ("ready".into(), json!(if node_ready(&n) { "ready" } else { "not_ready" })),
                    ("role".into(), json!(node_role(&n))),
                    ("arch".into(), json!(n.status.node_info.architecture)),
                    ("os_image".into(), json!(n.status.node_info.os_image)),
                    ("kubelet_version".into(), json!(n.status.node_info.kubelet_version)),
                    ("cpu_cores".into(), json!(round2(cpu_cores))),
                    ("cpu_used_cores".into(), json!(round2(cpu_used))),
                    ("cpu_pct".into(), json!(cpu_pct)),
                    ("memory_bytes".into(), json!(mem.round() as u64)),
                    ("memory_used_bytes".into(), json!(mem_used.round() as u64)),
                    ("memory_pct".into(), json!(mem_pct)),
                    ("pods".into(), json!(pods)),
                    ("pods_capacity".into(), json!(pods_cap)),
                ]));
            }
        }
        Ok(DatasetRows { rows })
    }

    pub(crate) async fn dataset_pods(&self) -> Result<DatasetRows, PluginError> {
        let cfg = self.resolve_config()?;
        let mut rows = Vec::new();
        for target in &cfg.targets {
            let pods: K8sList<K8sPod> = k8s_get(target, "/api/v1/pods").await.map_err(PluginError::Upstream)?;
            for p in pods.items {
                let restarts: u64 = p.status.container_statuses.iter().map(|c| c.restart_count).sum();
                let containers = p.status.container_statuses.len().max(p.spec.containers.len()) as u64;
                let ready =
                    !p.status.container_statuses.is_empty() && p.status.container_statuses.iter().all(|c| c.ready);
                rows.push(BTreeMap::from([
                    ("cluster".into(), json!(target.name)),
                    ("namespace".into(), json!(p.metadata.namespace.unwrap_or_default())),
                    ("pod".into(), json!(p.metadata.name)),
                    ("node".into(), json!(p.spec.node_name.unwrap_or_else(|| "(unscheduled)".into()))),
                    ("phase".into(), json!(p.status.phase.unwrap_or_else(|| "Unknown".into()))),
                    ("ready".into(), json!(if ready { "yes" } else { "no" })),
                    ("restarts".into(), json!(restarts)),
                    ("containers".into(), json!(containers)),
                ]));
            }
        }
        Ok(DatasetRows { rows })
    }

    pub(crate) async fn dataset_deployments(&self) -> Result<DatasetRows, PluginError> {
        let cfg = self.resolve_config()?;
        let mut rows = Vec::new();
        for target in &cfg.targets {
            let deps: K8sList<K8sDeployment> =
                k8s_get(target, "/apis/apps/v1/deployments").await.map_err(PluginError::Upstream)?;
            for d in deps.items {
                let desired = d.spec.replicas.unwrap_or(1);
                let ready = d.status.ready_replicas.unwrap_or(0);
                let available = d.status.available_replicas.unwrap_or(0);
                let unavailable = d.status.unavailable_replicas.unwrap_or(desired.saturating_sub(ready));
                let status = if desired == 0 {
                    "scaled_to_zero"
                } else if ready >= desired && unavailable == 0 {
                    "healthy"
                } else {
                    "degraded"
                };
                rows.push(BTreeMap::from([
                    ("cluster".into(), json!(target.name)),
                    ("namespace".into(), json!(d.metadata.namespace.unwrap_or_default())),
                    ("deployment".into(), json!(d.metadata.name)),
                    ("desired".into(), json!(desired)),
                    ("ready".into(), json!(ready)),
                    ("available".into(), json!(available)),
                    ("unavailable".into(), json!(unavailable)),
                    ("status".into(), json!(status)),
                ]));
            }
        }
        Ok(DatasetRows { rows })
    }
}

pub(crate) fn declared_datasets() -> Vec<Dataset> {
    vec![
        Dataset {
            id: "nodes".into(),
            label: "Kubernetes nodes".into(),
            description: Some("Cluster nodes with readiness, role, CPU/memory capacity and live utilization.".into()),
            fields: vec![
                Field::new("cluster", "Cluster", FieldKind::Enum),
                Field::new("node", "Node", FieldKind::Text),
                Field::new("ready", "Ready", FieldKind::Enum),
                Field::new("role", "Role", FieldKind::Enum),
                Field::new("arch", "Architecture", FieldKind::Enum),
                Field::new("kubelet_version", "Kubelet version", FieldKind::Enum),
                Field::new("os_image", "OS image", FieldKind::Text),
                Field::new("cpu_cores", "CPU cores", FieldKind::Number),
                Field::new("cpu_used_cores", "CPU used (cores)", FieldKind::Number),
                Field::new("cpu_pct", "CPU %", FieldKind::Number),
                Field::new("memory_bytes", "Memory", FieldKind::Bytes),
                Field::new("memory_used_bytes", "Memory used", FieldKind::Bytes),
                Field::new("memory_pct", "Memory %", FieldKind::Number),
                Field::new("pods", "Pods running", FieldKind::Number),
                Field::new("pods_capacity", "Pod capacity", FieldKind::Number),
            ],
            ..Default::default()
        },
        Dataset {
            id: "pods".into(),
            label: "Kubernetes pods".into(),
            description: Some(
                "Pods across all namespaces with phase, readiness, node placement and restart counts.".into(),
            ),
            fields: vec![
                Field::new("cluster", "Cluster", FieldKind::Enum),
                Field::new("namespace", "Namespace", FieldKind::Enum),
                Field::new("pod", "Pod", FieldKind::Text),
                Field::new("node", "Node", FieldKind::Enum),
                Field::new("phase", "Phase", FieldKind::Enum),
                Field::new("ready", "Ready", FieldKind::Enum),
                Field::new("restarts", "Restarts", FieldKind::Number),
                Field::new("containers", "Containers", FieldKind::Number),
            ],
            ..Default::default()
        },
        Dataset {
            id: "deployments".into(),
            label: "Kubernetes deployments".into(),
            description: Some(
                "Deployments across all namespaces with desired, ready, available and unavailable replicas.".into(),
            ),
            fields: vec![
                Field::new("cluster", "Cluster", FieldKind::Enum),
                Field::new("namespace", "Namespace", FieldKind::Enum),
                Field::new("deployment", "Deployment", FieldKind::Text),
                Field::new("desired", "Desired replicas", FieldKind::Number),
                Field::new("ready", "Ready replicas", FieldKind::Number),
                Field::new("available", "Available replicas", FieldKind::Number),
                Field::new("unavailable", "Unavailable replicas", FieldKind::Number),
                Field::status(),
            ],
            ..Default::default()
        },
    ]
}

pub(crate) fn declared_reports() -> Vec<PluginReport> {
    [node_reports(), pod_reports(), deployment_reports()].concat()
}

/// Usage per node.
fn node_reports() -> Vec<PluginReport> {
    let nodes_src = format!("dataset:{ID}:nodes");
    vec![
        PluginReport {
            id: "cpu-by-node".into(),
            name: "CPU usage by node (%)".into(),
            description: Some("Current CPU utilization percentage for each Kubernetes node.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "CPU %",
                    "source": nodes_src,
                    "metric": { "kind": "average", "field": "cpu_pct" },
                    "group_by": "node",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "memory-by-node".into(),
            name: "Memory usage by node (%)".into(),
            description: Some("Current memory utilization percentage for each Kubernetes node.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Memory %",
                    "source": nodes_src,
                    "metric": { "kind": "average", "field": "memory_pct" },
                    "group_by": "node",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
    ]
}

/// Where the pods run, and how they fare.
fn pod_reports() -> Vec<PluginReport> {
    let pods_src = format!("dataset:{ID}:pods");
    vec![
        PluginReport {
            id: "pods-per-node".into(),
            name: "Pods per node".into(),
            description: Some("Scheduled pod distribution across cluster nodes.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Pods",
                    "source": pods_src,
                    "metric": { "kind": "count" },
                    "group_by": "node",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "pods-by-namespace".into(),
            name: "Pods by namespace".into(),
            description: Some("Number of pods running in each Kubernetes namespace.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Pods",
                    "source": pods_src,
                    "metric": { "kind": "count" },
                    "group_by": "namespace",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "restarts-by-namespace".into(),
            name: "Pod restarts by namespace".into(),
            description: Some("Total container restart counts grouped by namespace.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Restarts",
                    "source": pods_src,
                    "metric": { "kind": "sum", "field": "restarts" },
                    "group_by": "namespace",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "pods-by-phase".into(),
            name: "Pods by phase".into(),
            description: Some("Breakdown of pods by lifecycle phase (Running, Pending, Succeeded, Failed).".into()),
            spec: json!({
                "render": "pie",
                "series": [{
                    "label": "Pods",
                    "source": pods_src,
                    "metric": { "kind": "count" },
                    "group_by": "phase",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
    ]
}

/// Whether the deployments are ready.
fn deployment_reports() -> Vec<PluginReport> {
    let deps_src = format!("dataset:{ID}:deployments");
    vec![PluginReport {
        id: "deployment-readiness".into(),
        name: "Deployment readiness by namespace".into(),
        description: Some("Ready vs desired deployment replicas per namespace.".into()),
        spec: json!({
            "render": "table",
            "series": [
                {
                    "label": "Ready",
                    "source": deps_src,
                    "metric": { "kind": "sum", "field": "ready" },
                    "group_by": "namespace",
                    "filters": []
                },
                {
                    "label": "Desired",
                    "source": deps_src,
                    "metric": { "kind": "sum", "field": "desired" },
                    "group_by": "namespace",
                    "filters": []
                }
            ]
        }),
        ..Default::default()
    }]
}
