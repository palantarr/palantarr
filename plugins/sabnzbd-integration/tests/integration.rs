#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use palantarr_plugin_sabnzbd_integration::{Config, Sabnzbd};
use palantarr_sdk::integration::{Brokered, Datasets, Integration, Views};
use palantarr_sdk::{Download, DownloadQueue, FillData, Tone};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[derive(Default)]
struct MockSabState {
    api_key: String,
    paused: bool,
    kbpersec: f64,
    queue_slots: Vec<Value>,
    history_slots: Vec<Value>,
    submitted: Vec<HashMap<String, String>>,
    deleted_queue: Vec<(String, String)>,
    deleted_history: Vec<(String, String)>,
}

async fn start_mock_sab(state: Arc<Mutex<MockSabState>>) -> String {
    let app = Router::new()
        .route(
            "/api",
            get(
                |State(st): State<Arc<Mutex<MockSabState>>>, Query(params): Query<HashMap<String, String>>| async move {
                    let mode = params.get("mode").map(String::as_str).unwrap_or("");
                    if mode == "version" {
                        return Json(json!({ "version": "4.3.2" }));
                    }
                    let mut guard = st.lock().unwrap();
                    let key = params.get("apikey").map(String::as_str).unwrap_or("");
                    if key != guard.api_key {
                        return Json(json!({ "status": false, "error": "API Key Incorrect" }));
                    }
                    match mode {
                        "queue" => {
                            if params.get("name").map(String::as_str) == Some("delete") {
                                let id = params.get("value").cloned().unwrap_or_default();
                                let del_files = params.get("del_files").cloned().unwrap_or_else(|| "0".into());
                                let before = guard.queue_slots.len();
                                guard.queue_slots.retain(|s| s["nzo_id"].as_str() != Some(id.as_str()));
                                if guard.queue_slots.len() < before {
                                    guard.deleted_queue.push((id.clone(), del_files));
                                    return Json(json!({ "status": true, "nzo_ids": [id] }));
                                }
                                return Json(json!({ "status": true, "nzo_ids": [] }));
                            }
                            Json(json!({
                                "queue": {
                                    "paused": guard.paused,
                                    "kbpersec": format!("{:.1}", guard.kbpersec),
                                    "slots": guard.queue_slots,
                                }
                            }))
                        }
                        "history" => {
                            if params.get("name").map(String::as_str) == Some("delete") {
                                let id = params.get("value").cloned().unwrap_or_default();
                                let del_files = params.get("del_files").cloned().unwrap_or_else(|| "0".into());
                                let before = guard.history_slots.len();
                                guard.history_slots.retain(|s| s["nzo_id"].as_str() != Some(id.as_str()));
                                if guard.history_slots.len() < before {
                                    guard.deleted_history.push((id.clone(), del_files));
                                    return Json(json!({ "status": true, "nzo_ids": [id] }));
                                }
                                return Json(json!({ "status": true, "nzo_ids": [] }));
                            }
                            Json(json!({
                                "history": {
                                    "slots": guard.history_slots,
                                }
                            }))
                        }
                        "addurl" => {
                            guard.submitted.push(params.clone());
                            Json(json!({
                                "status": true,
                                "nzo_ids": ["SABnzbd_nzo_new123"],
                            }))
                        }
                        _ => Json(json!({ "status": false, "error": "unknown mode" })),
                    }
                },
            ),
        )
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

fn cfg(url: &str, api_key: &str) -> Config {
    Config {
        url: url.into(),
        api_key: api_key.into(),
        public_url: Some("https://sab.example".into()),
        stalled_minutes: 1,
    }
}

#[tokio::test]
async fn manifest_is_valid() {
    let plugin = Sabnzbd::default();
    let m = plugin.manifest();
    assert_eq!(m.id, "sabnzbd-integration");
    assert_eq!(m.problems(), Vec::<String>::new());
    assert_eq!(m.offers.len(), 4);
    assert!(m.offers.iter().all(|o| o.tags.iter().any(|t| t == "nzb")));
    assert_eq!(m.jobs.len(), 1);
    assert_eq!(m.jobs[0].id, "download-health");
    assert!(plugin.doc_file("README.md").is_some());
}

#[tokio::test]
async fn upstream_check_speed_widget_and_dataset() {
    let st = Arc::new(Mutex::new(MockSabState {
        api_key: "secret-key".into(),
        paused: false,
        kbpersec: 15_360.0,
        queue_slots: vec![json!({
            "nzo_id": "SABnzbd_nzo_1",
            "filename": "Linux.ISO",
            "status": "Downloading",
            "percentage": "40",
            "mb": "1000.0",
            "mbleft": "600.0",
            "timeleft": "0:02:00",
            "cat": "linux",
        })],
        ..Default::default()
    }));
    let sab_url = start_mock_sab(st.clone()).await;
    let plugin = Sabnzbd::default();

    let ok = plugin.check_upstream(&cfg(&sab_url, "secret-key")).await;
    assert!(ok.ok);
    assert!(ok.message.contains("4.3.2"));

    let bad = plugin.check_upstream(&cfg(&sab_url, "wrong-key")).await;
    assert!(!bad.ok);
    assert!(bad.message.contains("API Key Incorrect"));

    let c = cfg(&sab_url, "secret-key");
    match plugin.fill(&c, "speed", Default::default()).await.unwrap() {
        FillData::Stat { value, caption, tone, link } => {
            assert_eq!(value, "15.0 MB/s");
            assert_eq!(caption.as_deref(), Some("1 active"));
            assert_eq!(tone, Some(Tone::Ok));
            assert_eq!(link.as_deref(), Some("https://sab.example"));
        }
        other => panic!("expected Stat fill, got {other:?}"),
    }

    st.lock().unwrap().paused = true;
    match plugin.fill(&c, "speed", Default::default()).await.unwrap() {
        FillData::Stat { value, tone, .. } => {
            assert_eq!(value, "Paused");
            assert_eq!(tone, Some(Tone::Warn));
        }
        other => panic!("expected Stat fill, got {other:?}"),
    }

    let ds = plugin.dataset(&c, "queue").await.unwrap();
    assert_eq!(ds.rows.len(), 1);
    assert_eq!(ds.rows[0]["category"], "linux");
}

/// A SABnzbd downloading one NZB, with one imported and one failed in its
/// history; its state, and the config that reaches it.
async fn busy_sab() -> (Arc<Mutex<MockSabState>>, Config) {
    let st = Arc::new(Mutex::new(MockSabState {
        api_key: "k1".into(),
        kbpersec: 2048.0,
        queue_slots: vec![json!({
            "nzo_id": "SABnzbd_nzo_q1",
            "filename": "Ubuntu.24.04",
            "status": "Downloading",
            "percentage": "50",
            "mb": "200.0",
            "mbleft": "100.0",
            "timeleft": "0:01:30",
            "cat": "os",
        })],
        history_slots: vec![
            json!({
                "nzo_id": "SABnzbd_nzo_h1",
                "name": "Debian.12",
                "status": "Completed",
                "completed": 1_700_000_000,
                "bytes": 500_000_000u64,
                "category": "os",
                "fail_message": "",
            }),
            json!({
                "nzo_id": "SABnzbd_nzo_h2",
                "name": "Broken.Release",
                "status": "Failed",
                "completed": 1_700_000_100,
                "bytes": 100_000_000u64,
                "category": "tv",
                "fail_message": "Unpacking failed, write error",
            }),
        ],
        ..Default::default()
    }));
    let sab_url = start_mock_sab(st.clone()).await;
    let c = cfg(&sab_url, "k1");
    (st, c)
}

#[tokio::test]
async fn download_submit_adds_the_url_paused_and_refuses_a_magnet() {
    let (st, c) = busy_sab().await;
    let plugin = Sabnzbd::default();
    // download.submit (valid)
    let sub = plugin
        .capability(
            &c,
            "download.submit",
            json!({
                "url": "https://indexer.example/getnzb/42.nzb",
                "category": "movies",
                "name": "My Movie",
                "paused": true,
            }),
        )
        .await
        .unwrap();
    assert_eq!(sub["ok"], true);
    assert_eq!(sub["protocol"], "nzb");
    assert_eq!(sub["id"], "SABnzbd_nzo_new123");
    assert_eq!(sub["paused"], true);
    assert_eq!(st.lock().unwrap().submitted[0].get("priority").map(String::as_str), Some("-2"));
    assert_eq!(st.lock().unwrap().submitted[0].get("nzbname").map(String::as_str), Some("My Movie"));

    // download.submit (invalid URL rejected)
    assert!(plugin.capability(&c, "download.submit", json!({ "url": "magnet:?xt=urn:btih:abc" })).await.is_err());
}

#[tokio::test]
async fn the_queue_is_sabnzbds_downloads() {
    let (_st, c) = busy_sab().await;
    let plugin = Sabnzbd::default();
    // queue
    let dq: DownloadQueue = serde_json::from_value(plugin.capability(&c, "queue", json!({})).await.unwrap()).unwrap();
    let d = &dq.items[0];
    assert_eq!((d.id.as_str(), d.protocol.as_deref(), d.eta_secs), ("SABnzbd_nzo_q1", Some("nzb"), Some(90)));

    // unified queue
    let uq = plugin.capability(&c, "queue", json!({})).await.unwrap();
    assert_eq!(uq["items"][0]["client"], "sabnzbd");
    assert_eq!(uq["items"][0]["removable"], true);
    assert_eq!(uq["items"][0]["status"], "downloading");
}

#[tokio::test]
async fn the_history_is_imports_and_failures_filtered() {
    let (_st, c) = busy_sab().await;
    let plugin = Sabnzbd::default();
    // history (all + filtered)
    let hist_all = plugin.capability(&c, "history", json!({})).await.unwrap();
    assert_eq!(hist_all["items"].as_array().unwrap().len(), 2);
    assert_eq!(hist_all["items"][0]["event_type"], "imported");
    assert_eq!(hist_all["items"][1]["event_type"], "failed");
    assert!(hist_all["items"][1]["details"].as_str().unwrap().contains("Unpacking failed"));

    let hist_failed = plugin.capability(&c, "history", json!({ "event_type": "failed", "limit": 1 })).await.unwrap();
    assert_eq!(hist_failed["items"].as_array().unwrap().len(), 1);
    assert_eq!(hist_failed["items"][0]["id"], "SABnzbd_nzo_h2");
}

#[tokio::test]
async fn the_health_job_reports_new_completions_and_stalls_once() {
    let (st, c) = busy_sab().await;
    let plugin = Sabnzbd::default();
    // download.health job: initial seed -> 0 events, then new history -> 1 event
    let (_, ev0) = plugin.run_download_health_at(&c, 1_700_001_000).await.unwrap();
    assert!(ev0.is_empty());

    st.lock().unwrap().history_slots.push(json!({
        "nzo_id": "SABnzbd_nzo_h3",
        "name": "Fresh.Movie",
        "status": "Completed",
        "completed": 1_700_001_050,
        "bytes": 2_000_000u64,
        "category": "movies",
        "storage": "/downloads/complete/Fresh.Movie",
    }));
    let (_, ev1) = plugin.run_download_health_at(&c, 1_700_001_060).await.unwrap();
    assert_eq!(ev1.len(), 2);
    assert_eq!(ev1[0].kind, "download.completed");
    let done: Download = serde_json::from_value(ev1[0].payload.clone()).unwrap();
    assert_eq!((done.id.as_str(), done.status.as_str()), ("SABnzbd_nzo_h3", "completed"));
    assert_eq!(done.path.as_deref(), Some("/downloads/complete/Fresh.Movie"), "where it landed");
    assert_eq!(ev1[1].kind, "download.stalled");
    let stalled: Download = serde_json::from_value(ev1[1].payload.clone()).unwrap();
    assert_eq!((stalled.id.as_str(), stalled.status.as_str()), ("SABnzbd_nzo_q1", "stalled"));

    // Subsequent tick with no new changes emits nothing (deduplicated).
    let (_, ev2) = plugin.run_download_health_at(&c, 1_700_001_120).await.unwrap();
    assert!(ev2.is_empty());
}

#[tokio::test]
async fn download_remove_takes_from_the_queue_or_the_history_and_refuses_all() {
    let (_st, c) = busy_sab().await;
    let plugin = Sabnzbd::default();
    // download.remove from queue
    let rem_q = plugin
        .capability(&c, "download.remove", json!({ "id": "SABnzbd_nzo_q1", "delete_files": true }))
        .await
        .unwrap();
    assert_eq!(rem_q["source"], "queue");
    assert_eq!(rem_q["delete_files"], true);

    // download.remove fallback to history
    let rem_h = plugin
        .capability(&c, "download.remove", json!({ "id": "SABnzbd_nzo_h2", "delete_files": false }))
        .await
        .unwrap();
    assert_eq!(rem_h["source"], "history");

    // download.remove rejects unsafe ids
    assert!(plugin.capability(&c, "download.remove", json!({ "id": "all", "delete_files": true })).await.is_err());
}

#[tokio::test]
async fn its_one_job_needs_sabnzbd_set_up_and_no_other_job_is_its() {
    use palantarr_sdk::{
        integration::{Integrated, Jobs},
        runtime::{Plugin, PluginError},
    };
    let unset = Integrated(Sabnzbd::default()).run_job("download-health").await;
    assert!(matches!(&unset, Err(PluginError::Upstream(m)) if m == "url isn't set"), "{unset:?}");
    let other = Sabnzbd::default().run_job(&cfg("http://127.0.0.1:9", "key"), "rss-sync").await;
    assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
}
