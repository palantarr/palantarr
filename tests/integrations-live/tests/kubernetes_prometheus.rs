#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.
use std::time::Duration;

use axum::{Json, Router, routing::get};
use palantarr_e2e_integration::{ContainerSpec, DockerContainer, TestStack};
use palantarr_sdk::testing::eventually_within;
use serde_json::json;

/// Tests kubernetes-integration against a REAL Prometheus + REAL node_exporter container pair
/// (proving every PromQL query_range & filesystem query returns live sparklines and disk bars),
/// alongside a lightweight K8s API endpoint for node/pod/deployment objects.
#[tokio::test]
async fn kubernetes_with_real_prometheus_and_node_exporter() {
    let (_exporter, prom) = start_prometheus_scraping_node_exporter().await;
    wait_for_first_rates(&prom).await;
    let k8s_url = serve_kubernetes_api().await;

    let mut stack = TestStack::start().await;
    stack
        .mount(
            "kubernetes-integration",
            json!({
                "inCluster": false,
                "clusterName": "LAB",
                "apiUrl": k8s_url,
                "prometheusUrl": prom.base_url
            }),
        )
        .await;

    stack.assert_doctor_checks("kubernetes-integration", &["clusters", "prometheus"]).await;
    assert_node_is_live(&stack).await;

    let count = stack.assert_all_canned_reports_run("kubernetes-integration").await;
    assert_eq!(count, 7);
}

/// A real node_exporter, and a real Prometheus scraping it every 2 seconds
/// with label node="valinor-53".
async fn start_prometheus_scraping_node_exporter() -> (DockerContainer, DockerContainer) {
    let exporter = DockerContainer::start(ContainerSpec {
        image: palantarr_e2e_integration::images::NODE_EXPORTER,
        container_port: 9100,
        env: vec![],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    exporter.wait_http("/metrics", Duration::from_secs(30), |s| s == 200).await;
    let exporter_ip = exporter.bridge_ip();
    assert!(!exporter_ip.is_empty(), "node-exporter bridge IP missing");

    let tmp = std::env::temp_dir().join(format!("palantarr-prom-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let cfg_path = tmp.join("prometheus.yml");
    let prom_yml = format!(
        "global:\n  scrape_interval: 2s\nscrape_configs:\n  - job_name: node\n    static_configs:\n      - targets: ['{exporter_ip}:9100']\n        labels:\n          node: valinor-53\n"
    );
    std::fs::write(&cfg_path, prom_yml).unwrap();

    let prom = DockerContainer::start(ContainerSpec {
        image: palantarr_e2e_integration::images::PROMETHEUS,
        container_port: 9090,
        env: vec![],
        args: vec!["--config.file=/etc/prometheus/prometheus.yml"],
        extra_docker_args: vec!["-v".into(), format!("{}:/etc/prometheus/prometheus.yml:ro", cfg_path.display())],
        temp_dir: Some(tmp),
    });
    prom.wait_http("/-/ready", Duration::from_secs(45), |s| s == 200).await;
    (exporter, prom)
}

/// Waits until Prometheus has scraped at least 2 samples of node_cpu_seconds_total so rate() produces values.
async fn wait_for_first_rates(prom: &DockerContainer) {
    let http = reqwest::Client::new();
    let rates = || async {
        let r = http
            .get(format!("{}/api/v1/query", prom.base_url))
            .query(&[("query", r#"rate(node_cpu_seconds_total{mode="idle"}[1m])"#)])
            .send()
            .await
            .ok()?;
        let v = r.json::<serde_json::Value>().await.ok()?;
        Some(!v["data"]["result"].as_array().is_none_or(Vec::is_empty))
    };
    let some = |rated: &Option<bool>| *rated == Some(true);
    let scraped = eventually_within(Duration::from_secs(60), Duration::from_secs(1), rates, some).await;
    assert!(some(&scraped), "Prometheus never scraped node_exporter:\n{}", prom.logs());
}

/// Lightweight local Kubernetes API endpoint (returns a real-shaped node named valinor-53); its URL.
async fn serve_kubernetes_api() -> String {
    let k8s_app = Router::new()
        .route("/version", get(|| async { Json(json!({"gitVersion": "v1.31.4"})) }))
        .route(
            "/api/v1/nodes",
            get(|| async {
                Json(json!({
                    "items": [{
                        "metadata": {
                            "name": "valinor-53",
                            "labels": {
                                "node-role.kubernetes.io/control-plane": "",
                                "palantarr.io/cpu-model": "i5-8500T",
                                "palantarr.io/cpu-freq": "3.5 GHz"
                            }
                        },
                        "status": {
                            "capacity": {"cpu": "6", "memory": "16Gi", "pods": "110"},
                            "conditions": [{"type": "Ready", "status": "True"}],
                            "addresses": [{"type": "InternalIP", "address": "10.0.0.53"}],
                            "nodeInfo": {"architecture": "amd64", "osImage": "Talos", "kubeletVersion": "v1.31.4"}
                        }
                    }]
                }))
            }),
        )
        .route(
            "/apis/metrics.k8s.io/v1beta1/nodes",
            get(|| async {
                Json(
                    json!({"items": [{"metadata": {"name": "valinor-53"}, "usage": {"cpu": "500m", "memory": "4Gi"}}]}),
                )
            }),
        )
        .route(
            "/api/v1/pods",
            get(|| async {
                Json(json!({"items": [{
                    "metadata": {"name": "palantarr-0", "namespace": "media"},
                    "spec": {"nodeName": "valinor-53", "containers": [{}]},
                    "status": {"phase": "Running", "containerStatuses": [{"ready": true, "restartCount": 1}]}
                }]}))
            }),
        )
        .route(
            "/apis/apps/v1/deployments",
            get(|| async {
                Json(json!({"items": [{
                    "metadata": {"name": "palantarr", "namespace": "media"},
                    "spec": {"replicas": 1},
                    "status": {"readyReplicas": 1, "availableReplicas": 1, "unavailableReplicas": 0}
                }]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let k8s_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, k8s_app).await.unwrap() });
    k8s_url
}

/// The node answers with live figures, sparklines and disk bars from Prometheus.
async fn assert_node_is_live(stack: &TestStack) {
    // A fresh Prometheus answers the plugin's range queries a series at a
    // time as its first samples land: wait for the answer the test checks,
    // not for a stand-in query.
    let nodes = || async {
        let (st, status_json) = stack.get_json("plugins/kubernetes-integration/app/nodes").await;
        assert_eq!(st, 200, "GET app/nodes failed: {status_json}");
        status_json
    };
    let live = |s: &serde_json::Value| ["cpu_pct", "mem_pct", "net_kbs"].iter().all(|k| s["nodes"][0][*k].is_number());
    let status_json = eventually_within(Duration::from_secs(60), Duration::from_secs(1), nodes, live).await;
    assert_eq!(status_json["warnings"], json!([]), "warnings: {status_json}");
    let node = &status_json["nodes"][0];
    assert_eq!(node["name"], "valinor-53");
    assert!(node["cpu_pct"].is_number(), "expected live CPU % from Prometheus: {node}");
    assert!(node["mem_pct"].is_number(), "expected live MEM % from Prometheus: {node}");
    assert!(node["net_kbs"].is_number(), "expected live NET kB/s from Prometheus: {node}");
    assert!(!node["history"]["cpu"].as_array().unwrap().is_empty(), "expected CPU sparkline history: {node}");
    assert!(
        !node["disks"].as_array().unwrap().is_empty(),
        "expected mounted filesystem bars from real node_exporter: {node}"
    );
}
