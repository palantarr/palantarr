//! Dashboard tiles: the cluster's annotated ingresses, each with its pods'
//! state.

use palantarr_sdk::{DashboardTile, DashboardTiles, TileStat, runtime::PluginError};
use serde_json::{Value, json};

use crate::{
    Kubernetes,
    upstream::{K8sIngress, K8sList, K8sPod, k8s_get},
};

impl Kubernetes {
    pub(crate) async fn dashboard_tiles(&self) -> Result<Value, PluginError> {
        let cfg = self.resolve_config()?;
        let mut tiles = Vec::new();
        let mut last_err = None;
        let mut any_ok = false;

        for target in &cfg.targets {
            let ingresses: K8sList<K8sIngress> = match k8s_get(target, "/apis/networking.k8s.io/v1/ingresses").await {
                Ok(list) => {
                    any_ok = true;
                    list
                }
                Err(e) => {
                    last_err = Some(format!("{}: {e}", target.name));
                    continue;
                }
            };
            let pods = k8s_get::<K8sList<K8sPod>>(target, "/api/v1/pods")
                .await
                .inspect_err(|e| tracing::warn!(cluster = %target.name, error = %e, "the pods can't be read: tiles without their state"))
                .map(|l| l.items)
                .unwrap_or_default();

            for ing in &ingresses.items {
                if let Some(tile) = ingress_to_dashboard_tile(&target.name, ing, &pods) {
                    tiles.push(tile);
                }
            }
        }

        if !any_ok
            && !cfg.targets.is_empty()
            && let Some(err) = last_err
        {
            return Err(PluginError::Upstream(err));
        }

        Ok(json!(DashboardTiles { tiles }))
    }
}

fn ingress_to_dashboard_tile(cluster: &str, ing: &K8sIngress, pods: &[K8sPod]) -> Option<DashboardTile> {
    let ann = &ing.metadata.annotations;
    let get = |k: &str| ann.get(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());

    if get("palantarr.io/dashboard-enable").is_some_and(|v| v.eq_ignore_ascii_case("false")) {
        return None;
    }

    let palantarr_enabled = get("palantarr.io/dashboard-enable").is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || get("palantarr.io/dashboard-name").is_some()
        || get("palantarr.io/dashboard-group").is_some()
        || get("palantarr.io/dashboard-href").is_some();

    let homepage_enabled = get("gethomepage.dev/enabled").is_some_and(|v| v.eq_ignore_ascii_case("true"));

    if !palantarr_enabled && !homepage_enabled {
        return None;
    }

    let ns = ing.metadata.namespace.as_deref().unwrap_or("default");
    let name = get("palantarr.io/dashboard-name")
        .or_else(|| get("gethomepage.dev/name"))
        .unwrap_or_else(|| ing.metadata.name.clone());
    let group =
        get("palantarr.io/dashboard-group").or_else(|| get("gethomepage.dev/group")).unwrap_or_else(|| ns.to_owned());
    let description = get("palantarr.io/dashboard-description").or_else(|| get("gethomepage.dev/description"));
    let icon = get("palantarr.io/dashboard-icon").or_else(|| get("gethomepage.dev/icon"));
    let order = get("palantarr.io/dashboard-order")
        .or_else(|| get("gethomepage.dev/weight"))
        .and_then(|v| v.parse::<i32>().ok());
    let allowed_groups: Vec<String> = get("palantarr.io/dashboard-groups")
        .or_else(|| get("gethomepage.dev/groups"))
        .or_else(|| get("gethomepage.dev/allowed-groups"))
        .map(|raw| raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();

    let first_rule = ing.spec.rules.first();
    let first_path = first_rule.and_then(|r| r.http.as_ref()).and_then(|h| h.paths.first());
    let backend_svc =
        first_path.and_then(|p| p.backend.as_ref()).and_then(|b| b.service.as_ref()).and_then(|s| s.name.as_deref());

    let inferred_url = first_rule.and_then(|r| r.host.as_deref()).filter(|h| !h.is_empty()).map(|host| {
        let scheme = if !ing.spec.tls.is_empty() { "https" } else { "http" };
        let path = first_path.and_then(|p| p.path.as_deref()).filter(|p| !p.is_empty() && *p != "/").unwrap_or("");
        format!("{scheme}://{host}{path}")
    });
    let url = get("palantarr.io/dashboard-href").or_else(|| get("gethomepage.dev/href")).or(inferred_url);

    // Match pods in the same namespace by app label or name prefix for live status enrichment.
    let match_key = backend_svc.unwrap_or(&ing.metadata.name);
    let matched_pods: Vec<&K8sPod> = pods
        .iter()
        .filter(|p| p.metadata.namespace.as_deref().unwrap_or("default") == ns)
        .filter(|p| {
            p.metadata.labels.get("app.kubernetes.io/name").map(String::as_str) == Some(match_key)
                || p.metadata.labels.get("app").map(String::as_str) == Some(match_key)
                || p.metadata.name == match_key
                || p.metadata.name.starts_with(&format!("{match_key}-"))
        })
        .collect();

    let mut stats = vec![TileStat::new("Cluster", cluster)];
    let (status, status_text) = if matched_pods.is_empty() {
        ("unknown", Some(format!("{ns} ingress")))
    } else {
        let total = matched_pods.len();
        let ready = matched_pods
            .iter()
            .filter(|p| !p.status.container_statuses.is_empty() && p.status.container_statuses.iter().all(|c| c.ready))
            .count();
        let restarts: u64 =
            matched_pods.iter().flat_map(|p| p.status.container_statuses.iter()).map(|c| c.restart_count).sum();
        stats.push(TileStat::new("Pods", format!("{ready}/{total}")));
        if restarts > 0 {
            stats.push(TileStat::new("Restarts", restarts.to_string()));
        }
        let st = if ready == 0 {
            "down"
        } else if ready < total || restarts > 0 {
            "degraded"
        } else {
            "up"
        };
        (st, Some(format!("{ready}/{total} pods ready")))
    };

    let id = format!(
        "k8s-{}-{}-{}",
        cluster.to_ascii_lowercase(),
        ns.to_ascii_lowercase(),
        ing.metadata.name.to_ascii_lowercase()
    );

    Some(DashboardTile {
        id,
        group,
        name,
        url,
        description,
        icon,
        status: Some(status.into()),
        status_text,
        stats,
        allowed_groups,
        source: "kubernetes".into(),
        order,
    })
}

// ── Unit & mocked-HTTP tests ────────────────────────────────────────────────

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::runtime::Plugin;

    use super::*;
    use crate::{ClusterTarget, tests::start_mock};

    /// A palantarr-annotated ingress, a homepage-annotated one, and one with neither.
    fn annotated_ingresses() -> Value {
        json!({
            "items": [
                {
                    "metadata": {
                        "name": "grafana",
                        "namespace": "monitoring",
                        "annotations": {
                            "palantarr.io/dashboard-enable": "true",
                            "palantarr.io/dashboard-group": "Observability",
                            "palantarr.io/dashboard-name": "Grafana",
                            "palantarr.io/dashboard-description": "Cluster dashboards",
                            "palantarr.io/dashboard-groups": "admins, ops"
                        }
                    },
                    "spec": {
                        "tls": [{ "hosts": ["grafana.example"] }],
                        "rules": [{
                            "host": "grafana.example",
                            "http": {
                                "paths": [{
                                    "path": "/",
                                    "backend": { "service": { "name": "grafana" } }
                                }]
                            }
                        }]
                    }
                },
                {
                    "metadata": {
                        "name": "jellyfin",
                        "namespace": "media",
                        "annotations": {
                            "gethomepage.dev/enabled": "true",
                            "gethomepage.dev/group": "Media",
                            "gethomepage.dev/name": "Jellyfin",
                            "gethomepage.dev/href": "https://watch.example"
                        }
                    },
                    "spec": { "rules": [] }
                },
                {
                    "metadata": {
                        "name": "internal-only",
                        "namespace": "default",
                        "annotations": {}
                    },
                    "spec": { "rules": [] }
                }
            ]
        })
    }

    /// The two annotated ingresses' pods: one healthy, one restarted three times.
    fn ingress_pods() -> Value {
        json!({
            "items": [
                {
                    "metadata": {
                        "name": "grafana-7b9d4",
                        "namespace": "monitoring",
                        "labels": { "app.kubernetes.io/name": "grafana" }
                    },
                    "status": {
                        "phase": "Running",
                        "containerStatuses": [{ "ready": true, "restartCount": 0 }]
                    }
                },
                {
                    "metadata": {
                        "name": "jellyfin-0",
                        "namespace": "media",
                        "labels": { "app": "jellyfin" }
                    },
                    "status": {
                        "phase": "Running",
                        "containerStatuses": [{ "ready": true, "restartCount": 3 }]
                    }
                }
            ]
        })
    }

    #[tokio::test]
    async fn discovers_dashboard_tiles_from_annotated_ingresses_with_pod_status() {
        let k8s_url = start_mock(vec![
            ("/apis/networking.k8s.io/v1/ingresses".into(), 200, annotated_ingresses().to_string()),
            ("/api/v1/pods".into(), 200, ingress_pods().to_string()),
        ])
        .await;

        let plugin = Kubernetes::with_targets(
            vec![ClusterTarget {
                name: "LAB".into(),
                api_url: k8s_url,
                bearer_token: None,
                ca_pem: None,
                client_identity_pem: None,
                skip_tls_verify: false,
            }],
            None,
        );

        let res = plugin.handle_capability("dashboard.tiles", json!({})).await.unwrap();
        let tiles = res["tiles"].as_array().unwrap();
        assert_eq!(tiles.len(), 2);

        assert_eq!(tiles[0]["name"], "Grafana");
        assert_eq!(tiles[0]["group"], "Observability");
        assert_eq!(tiles[0]["url"], "https://grafana.example");
        assert_eq!(tiles[0]["status"], "up");
        assert_eq!(tiles[0]["allowed_groups"], json!(["admins", "ops"]));
        assert_eq!(tiles[0]["source"], "kubernetes");

        assert_eq!(tiles[1]["name"], "Jellyfin");
        assert_eq!(tiles[1]["group"], "Media");
        assert_eq!(tiles[1]["url"], "https://watch.example");
        assert_eq!(tiles[1]["status"], "degraded"); // 3 restarts
    }

    #[tokio::test]
    async fn dashboard_tiles_handles_partial_cluster_failure_down_pods_opt_out_and_http_url() {
        let healthy_cluster_url = start_mock(vec![
            (
                "/apis/networking.k8s.io/v1/ingresses".into(),
                200,
                json!({
                    "items": [
                        {
                            "metadata": {
                                "name": "broken-app",
                                "namespace": "apps",
                                "annotations": {
                                    "palantarr.io/dashboard-enable": "true",
                                    "palantarr.io/dashboard-group": "Apps"
                                }
                            },
                            "spec": {
                                "rules": [{
                                    "host": "broken.local",
                                    "http": {
                                        "paths": [{
                                            "path": "/ui",
                                            "backend": { "service": { "name": "broken-app" } }
                                        }]
                                    }
                                }]
                            }
                        },
                        {
                            "metadata": {
                                "name": "opted-out",
                                "namespace": "apps",
                                "annotations": {
                                    "palantarr.io/dashboard-enable": "false",
                                    "gethomepage.dev/enabled": "true",
                                    "gethomepage.dev/name": "Hidden"
                                }
                            },
                            "spec": { "rules": [] }
                        }
                    ]
                })
                .to_string(),
            ),
            (
                "/api/v1/pods".into(),
                200,
                json!({
                    "items": [{
                        "metadata": {
                            "name": "broken-app-0",
                            "namespace": "apps",
                            "labels": { "app": "broken-app" }
                        },
                        "status": {
                            "phase": "CrashLoopBackOff",
                            "containerStatuses": [{ "ready": false, "restartCount": 5 }]
                        }
                    }]
                })
                .to_string(),
            ),
        ])
        .await;

        let plugin = Kubernetes::with_targets(
            vec![
                ClusterTarget {
                    name: "DOWN-CLUSTER".into(),
                    api_url: "http://127.0.0.1:1".into(),
                    bearer_token: None,
                    ca_pem: None,
                    client_identity_pem: None,
                    skip_tls_verify: false,
                },
                ClusterTarget {
                    name: "UP-CLUSTER".into(),
                    api_url: healthy_cluster_url,
                    bearer_token: None,
                    ca_pem: None,
                    client_identity_pem: None,
                    skip_tls_verify: false,
                },
            ],
            None,
        );

        let res = plugin.handle_capability("dashboard.tiles", json!({})).await.unwrap();
        let tiles = res["tiles"].as_array().unwrap();
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0]["name"], "broken-app");
        assert_eq!(tiles[0]["url"], "http://broken.local/ui");
        assert_eq!(tiles[0]["status"], "down");
        assert_eq!(tiles[0]["status_text"], "0/1 pods ready");
    }
}
