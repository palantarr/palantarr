#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use palantarr_plugin_docker_integration::{Docker, DockerConfig};
use serde_json::json;
use tokio::net::TcpListener;

/// A docker socket proxy behind a bearer token, with four containers: two
/// labelled for the dashboard, one opted out, one unlabelled and stopped.
/// Returns the config that reaches it.
async fn mock_proxy() -> DockerConfig {
    let app = Router::new()
        .route(
            "/version",
            get(|headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
                if auth != Some("Bearer proxy-tok") {
                    return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" })));
                }
                (StatusCode::OK, Json(json!({ "Version": "27.3.1", "ApiVersion": "1.47" })))
            }),
        )
        .route(
            "/containers/json",
            get(|headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
                if auth != Some("Bearer proxy-tok") {
                    return (StatusCode::UNAUTHORIZED, Json(json!([])));
                }
                (
                    StatusCode::OK,
                    Json(json!([
                        {
                            "Id": "11112222333344445555",
                            "Names": ["/sonarr"],
                            "Image": "lscr.io/linuxserver/sonarr:latest",
                            "State": "running",
                            "Status": "Up 5 days (healthy)",
                            "Labels": {
                                "palantarr.dashboard.enable": "true",
                                "palantarr.dashboard.group": "Media",
                                "palantarr.dashboard.name": "Sonarr",
                                "palantarr.dashboard.href": "https://sonarr.example",
                                "palantarr.dashboard.groups": "admins"
                            }
                        },
                        {
                            "Id": "22223333444455556666",
                            "Names": ["/traefik"],
                            "Image": "traefik:v3",
                            "State": "running",
                            "Status": "Up 1 hour (unhealthy)",
                            "Labels": {
                                "homepage.group": "Ingress",
                                "homepage.name": "Traefik",
                                "homepage.href": "https://traefik.example"
                            }
                        },
                        {
                            "Id": "33334444555566667777",
                            "Names": ["/secret-db"],
                            "Image": "postgres:16",
                            "State": "running",
                            "Status": "Up 2 hours",
                            "Labels": {
                                "palantarr.dashboard.enable": "false"
                            }
                        },
                        {
                            "Id": "66667777888899990000",
                            "Names": ["/redis"],
                            "Image": "redis:7-alpine",
                            "State": "exited",
                            "Status": "Exited (0) 10 minutes ago",
                            "Labels": {}
                        }
                    ])),
                )
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    DockerConfig {
        url: format!("http://{addr}"),
        token: Some("proxy-tok".into()),
        label_prefix: "palantarr.dashboard".into(),
        include_unlabelled: false,
    }
}

#[tokio::test]
async fn the_check_reads_the_docker_version() {
    let cfg = mock_proxy().await;
    let check = Docker::default().check_upstream_with(&cfg).await;
    assert!(check.ok, "expected ok check, got: {}", check.message);
    assert!(check.message.contains("27.3.1"));
}

#[tokio::test]
async fn tiles_are_the_labelled_containers_only() {
    let cfg = mock_proxy().await;
    // Sonarr, and Traefik via homepage.* labels
    let tiles = Docker::default().tiles_with(&cfg).await.unwrap();
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].name, "Sonarr");
    assert_eq!(tiles[0].status.as_deref(), Some("up"));
    assert_eq!(tiles[0].allowed_groups, vec!["admins"]);
    assert_eq!(tiles[1].name, "Traefik");
    assert_eq!(tiles[1].group, "Ingress");
    assert_eq!(tiles[1].status.as_deref(), Some("degraded"));
}

#[tokio::test]
async fn including_unlabelled_containers_still_leaves_out_the_opted_out() {
    let cfg = DockerConfig { include_unlabelled: true, ..mock_proxy().await };
    let all_tiles = Docker::default().tiles_with(&cfg).await.unwrap();
    assert_eq!(all_tiles.len(), 3);
    assert!(all_tiles.iter().any(|t| t.name == "redis" && t.status.as_deref() == Some("down")));
    assert!(!all_tiles.iter().any(|t| t.name == "secret-db"));
}

#[tokio::test]
async fn the_dataset_has_every_container() {
    let cfg = mock_proxy().await;
    let ds = Docker::default().dataset_containers_with(&cfg).await.unwrap();
    assert_eq!(ds.rows.len(), 4);
}

#[tokio::test]
async fn a_wrong_token_fails_cleanly() {
    let cfg = DockerConfig { token: Some("wrong".into()), ..mock_proxy().await };
    let plugin = Docker::default();
    assert!(plugin.tiles_with(&cfg).await.is_err());
    assert!(!plugin.check_upstream_with(&cfg).await.ok);
}

#[tokio::test]
async fn upstream_check_falls_back_to_ping_when_version_disabled() {
    let app = Router::new()
        .route("/version", get(|| async { StatusCode::FORBIDDEN }))
        .route("/_ping", get(|| async { "OK" }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let plugin = Docker::default();
    let cfg = DockerConfig {
        url: format!("http://{addr}"),
        token: None,
        label_prefix: "palantarr.dashboard".into(),
        include_unlabelled: false,
    };
    let check = plugin.check_upstream_with(&cfg).await;
    assert!(check.ok);
    assert!(check.message.contains("ping OK"));
}
