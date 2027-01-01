#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::Utc;
use palantarr_plugin_yt_dlp_integration::{YtDlp, YtDlpConfig};
use palantarr_sdk::testing::{TempDir, eventually};
use palantarr_sdk::{FillData, http};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use palantarr_sdk::KEY_HEADER;

/// The key the mock server issued: shown on every call to the plugin, as
/// the server shows it.
fn the_key() -> &'static str {
    "ytdlp-key"
}

fn make_fake_yt_dlp(dir: &std::path::Path, fail_download: bool) -> PathBuf {
    #[cfg(windows)]
    {
        let name = if fail_download { "fake-yt-dlp-fail.cmd" } else { "fake-yt-dlp.cmd" };
        let script = dir.join(name);
        let body = if fail_download {
            "@echo off\r\nif \"%~1\"==\"--version\" (\r\n  echo 2026.10.01\r\n  exit /b 0\r\n)\r\necho ERROR: video unavailable 1>&2\r\nexit /b 1\r\n"
        } else {
            "@echo off\r\nif \"%~1\"==\"--version\" (\r\n  echo 2026.10.01\r\n  exit /b 0\r\n)\r\necho [download] 100%%\r\necho /downloads/Big Buck Bunny [aqz].mp4\r\nexit /b 0\r\n"
        };
        std::fs::write(&script, body).unwrap();
        script
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let name = if fail_download { "fake-yt-dlp-fail.sh" } else { "fake-yt-dlp.sh" };
        let script = dir.join(name);
        let body = if fail_download {
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 2026.10.01; exit 0; fi\necho 'ERROR: video unavailable' >&2\nexit 1\n"
        } else {
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 2026.10.01; exit 0; fi\necho '[download] 100%'\necho '/downloads/Big Buck Bunny [aqz].mp4'\nexit 0\n"
        };
        std::fs::write(&script, body).unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        script
    }
}

/// A job's queue entry once it has stopped moving: downloads run in the
/// background.
async fn settled(plugin: &YtDlp, cfg: &YtDlpConfig, id: &str) -> Value {
    let queued = || async {
        let q = palantarr_downloader::capability(plugin, cfg, "queue", json!({})).await.unwrap();
        q["items"].as_array().unwrap().iter().find(|i| i["id"] == id).cloned().expect("the job")
    };
    eventually(queued, |j| matches!(j["status"].as_str(), Some("completed" | "failed" | "paused"))).await
}

#[tokio::test]
async fn a_second_download_queues_and_says_where_each_file_went() {
    let tmp = TempDir::new("ytdlp-queue");
    let dir = tmp.path().to_owned();
    let bin = make_fake_yt_dlp(&dir, false);
    let cfg = YtDlpConfig {
        download_dir: dir.to_string_lossy().into_owned(),
        yt_dlp_bin: bin.to_string_lossy().into_owned(),
        format: "best".into(),
        max_concurrent: 1,
        allowed_hosts: vec!["youtube.com".into()],
        launched: false,
    };
    let plugin = YtDlp::default();
    let mut ids = vec![];
    for v in ["one", "two"] {
        // Over maxConcurrent it queues, rather than being refused.
        let sub = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({ "url": format!("https://www.youtube.com/watch?v={v}"),
                        "media_type": "video", "item_id": v }),
        )
        .await
        .unwrap();
        ids.push(sub["id"].as_str().unwrap().to_owned());
    }
    for id in ids {
        let done = settled(&plugin, &cfg, &id).await;
        let d: palantarr_sdk::Download = serde_json::from_value(done.clone()).unwrap();
        assert!(d.item_id.as_deref().is_some_and(|i| i == "one" || i == "two"), "what it's for: {done}");
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["path"], "/downloads/Big Buck Bunny [aqz].mp4");
    }
}

#[tokio::test]
async fn executes_fake_binary_tracks_queue_widget_dataset_and_remove() {
    let tmp = TempDir::new("ytdlp-test");
    let dir = tmp.path().to_owned();
    let bin = make_fake_yt_dlp(&dir, false);

    let cfg = YtDlpConfig {
        download_dir: dir.to_string_lossy().into_owned(),
        yt_dlp_bin: bin.to_string_lossy().into_owned(),
        format: "best".into(),
        max_concurrent: 2,
        allowed_hosts: vec!["youtube.com".into(), "youtu.be".into()],
        launched: false,
    };
    let plugin = YtDlp::default();

    // Doctor check
    let check = plugin.check_binary_with(&cfg).await;
    assert!(check.ok, "expected binary check ok, got: {}", check.message);
    assert!(check.message.contains("2026.10.01"));

    // CLI option injection & disallowed host rejected
    assert!(
        palantarr_downloader::capability(&plugin, &cfg, "download.submit", json!({ "url": "--exec=whoami" }))
            .await
            .is_err()
    );
    assert!(
        palantarr_downloader::capability(&plugin, &cfg, "download.submit", json!({ "url": "https://evil.example/v" }))
            .await
            .is_err()
    );

    // Valid submit executes fake binary -> completed
    let sub = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({
            "url": "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            "name": "Big Buck Bunny",
            "media_type": "video"
        }),
    )
    .await
    .unwrap();
    assert_eq!(sub["ok"], true);
    let job_id = sub["id"].as_str().unwrap().to_owned();
    assert_eq!(settled(&plugin, &cfg, &job_id).await["status"], "completed");

    // Paused submit stays paused
    let paused = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({
            "url": "https://youtu.be/eRsGyueVLvQ",
            "name": "Sintel",
            "media_type": "video",
            "paused": true
        }),
    )
    .await
    .unwrap();
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["status"], "paused");

    // the queue
    let dq = palantarr_downloader::capability(&plugin, &cfg, "queue", json!({})).await.unwrap();
    assert_eq!(dq["items"].as_array().unwrap().len(), 2);

    let uq = palantarr_downloader::capability(&plugin, &cfg, "queue", json!({ "media_type": "video" })).await.unwrap();
    assert_eq!(uq["items"].as_array().unwrap().len(), 2);
    assert_eq!(uq["items"][0]["client"], "yt-dlp");

    // Home stat widget & dataset
    match plugin.fill_stat_with().await {
        FillData::Stat { value, .. } => assert_eq!(value, "0"),
        other => panic!("expected Stat fill, got {other:?}"),
    }
    let ds = plugin.dataset_downloads_with().await;
    assert_eq!(ds.rows.len(), 2);

    // download.remove removes job cleanly; unknown id fails
    let rem = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.remove",
        json!({ "id": job_id, "delete_files": false }),
    )
    .await
    .unwrap();
    assert_eq!(rem["ok"], true);
    assert_eq!(plugin.dataset_downloads_with().await.rows.len(), 1);
    assert!(
        palantarr_downloader::capability(&plugin, &cfg, "download.remove", json!({ "id": "does-not-exist" }))
            .await
            .is_err()
    );
    assert!(
        palantarr_downloader::capability(&plugin, &cfg, "download.remove", json!({ "id": "does-not-exist" }))
            .await
            .is_err()
    );

    // Missing binary fails Doctor check cleanly
    let missing_cfg = YtDlpConfig { yt_dlp_bin: "definitely-not-a-real-yt-dlp-binary-xyz".into(), ..cfg };
    assert!(!plugin.check_binary_with(&missing_cfg).await.ok);
}

#[derive(Default)]
struct MockHostState {
    docs: HashMap<String, Value>,
    events: Vec<Value>,
}

/// A palantarr server for the plugin: its settings name the binary and the
/// download folder; it keeps the plugin's store and its events in `state`.
/// Returns its URL.
async fn start_mock_host(bin_val: String, dir_val: String, state: Arc<Mutex<MockHostState>>) -> String {
    let app =
        Router::new()
            .route("/api/v1/plugins", post(|| async { Json(json!({ "key": "ytdlp-key", "settings_version": 1 })) }))
            .route(
                "/api/v1/settings/plugin",
                get(move || {
                    let bin_val = bin_val.clone();
                    let dir_val = dir_val.clone();
                    async move {
                        Json(json!({
                            "version": 1,
                            "values": {
                                "ytDlpBin": bin_val,
                                "downloadDir": dir_val
                            }
                        }))
                    }
                }),
            )
            .route(
                "/api/v1/store/{scope}/{collection}",
                get(|State(st): State<Arc<Mutex<MockHostState>>>| async move {
                    let items: Vec<Value> = st
                        .lock()
                        .unwrap()
                        .docs
                        .iter()
                        .map(|(k, v)| json!({ "key": k, "value": v, "version": 1, "updated_at": Utc::now() }))
                        .collect();
                    Json(json!({ "items": items, "next": null }))
                }),
            )
            .route(
                "/api/v1/store/{scope}/{collection}/{key}",
                get(
                    |State(st): State<Arc<Mutex<MockHostState>>>,
                     Path((_s, _c, key)): Path<(String, String, String)>| async move {
                        match st.lock().unwrap().docs.get(&key) {
                            Some(v) => (
                                StatusCode::OK,
                                Json(json!({ "key": key, "value": v, "version": 1, "updated_at": Utc::now() })),
                            ),
                            None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))),
                        }
                    },
                )
                .put(
                    |State(st): State<Arc<Mutex<MockHostState>>>,
                     Path((_s, _c, key)): Path<(String, String, String)>,
                     Json(body): Json<Value>| async move {
                        let val = body.get("value").cloned().unwrap_or(body);
                        st.lock().unwrap().docs.insert(key.clone(), val.clone());
                        Json(json!({ "key": key, "value": val, "version": 1, "updated_at": Utc::now() }))
                    },
                )
                .delete(
                    |State(st): State<Arc<Mutex<MockHostState>>>,
                     Path((_s, _c, key)): Path<(String, String, String)>| async move {
                        st.lock().unwrap().docs.remove(&key);
                        StatusCode::NO_CONTENT
                    },
                ),
            )
            .route(
                "/api/v1/events",
                post(|State(st): State<Arc<Mutex<MockHostState>>>, Json(ev): Json<Value>| async move {
                    st.lock().unwrap().events.push(ev.clone());
                    Json(json!({
                        "id": 1,
                        "kind": ev["kind"],
                        "plugin": "yt-dlp-integration",
                        "at": Utc::now(),
                        "payload": ev["payload"]
                    }))
                }),
            )
            .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn full_stack_store_persistence_and_completed_failed_events() {
    let tmp = TempDir::new("ytdlp-fs");
    let dir = tmp.path().to_owned();
    let fail_bin = make_fake_yt_dlp(&dir, true);

    let state = Arc::new(Mutex::new(MockHostState::default()));
    let bin_val = fail_bin.to_string_lossy().into_owned();
    let dir_val = dir.to_string_lossy().into_owned();
    let host_url = start_mock_host(bin_val, dir_val, state.clone()).await;

    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let base = bound.url.clone();
    let served = bound.serve(YtDlp::default(), &host_url, None);
    served.host.register().await.unwrap();

    let client = http::Client::new();
    let resp = client
        .post(format!("{base}/v1/capabilities/download.submit"))
        .header(KEY_HEADER, the_key())
        .json(&json!({ "url": "https://www.youtube.com/watch?v=fail123", "name": "Unavailable" }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    // It runs in the background: its failure arrives as an event.
    eventually(|| async { state.lock().unwrap().events.len() }, |n| *n > 0).await;
    let st = state.lock().unwrap();
    assert!(
        st.events[0]["payload"]["error"].as_str().is_some_and(|e| e.contains("video unavailable")),
        "{:?}",
        st.events
    );
    assert_eq!(st.docs.len(), 1, "failed job should be persisted in store");
    assert_eq!(st.events.len(), 1, "download.failed event should be emitted");
    assert_eq!(st.events[0]["kind"], "download.failed");

    served.stop();
}
