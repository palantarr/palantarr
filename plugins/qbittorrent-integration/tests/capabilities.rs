//! End-to-end HTTP integration tests for `palantarr-plugin-qbittorrent-integration`
//! exercising the real `palantarr_sdk::runtime::Bound::serve` plugin server,
//! registration + settings fetch, `POST /v1/capabilities/download.{submit,queue,remove}`,
//! `POST /v1/jobs/download-health`, `host.store()` persistence, and `host.emit_event()`
//! delivery + transient-failure retry behavior.

#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use palantarr_plugin_qbittorrent_integration::QBittorrent;
use palantarr_sdk::testing::{Answer, Upstream};
use palantarr_sdk::{EmitEvent, JobOutcome, Manifest, http, runtime};
use serde_json::{Value, json};

use palantarr_sdk::{GRANT_HEADER, KEY_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER};

/// The key the mock server issued: shown on every call to the plugin, as
/// the server shows it.
fn the_key() -> &'static str {
    "qbt-key"
}

#[derive(Default)]
struct MockServerState {
    stored_health: Mutex<Option<Value>>,
    emitted_events: Mutex<Vec<EmitEvent>>,
    fail_events: AtomicBool,
}

async fn start_mock_palantarr_server(qbt_url: String, state: Arc<MockServerState>) -> String {
    let up = Upstream::start(move |asked| {
        if asked.is("POST", "/api/v1/plugins") {
            Answer::json(json!({ "key": "qbt-key", "settings_version": 1 }))
        } else if asked.is("GET", "/api/v1/settings/plugin") {
            Answer::json(json!({
                "version": 1,
                "values": {
                    "url": qbt_url,
                    "username": "admin",
                    "password": "pw",
                    "stalledMinutes": 10
                }
            }))
        } else if asked.is("GET", "/api/v1/store/plugin/download-health/state") {
            match state.stored_health.lock().unwrap().clone() {
                Some(v) => Answer::json(json!({
                    "key": "state",
                    "value": v,
                    "version": 1,
                    "updated_at": "2026-11-26T00:00:00Z"
                })),
                None => Answer::json(json!({ "error": "not found" })).with_status(404),
            }
        } else if asked.is("PUT", "/api/v1/store/plugin/download-health/state") {
            if let Ok(val) = serde_json::from_slice::<Value>(&asked.body) {
                *state.stored_health.lock().unwrap() = Some(val);
            }
            Answer::json(json!({ "key": "state", "version": 1 }))
        } else if asked.is("POST", "/api/v1/events") {
            if state.fail_events.load(Ordering::SeqCst) {
                Answer::json(json!({ "error": "event bus busy" })).with_status(503)
            } else {
                let ev: EmitEvent = serde_json::from_slice(&asked.body).unwrap();
                state.emitted_events.lock().unwrap().push(ev.clone());
                Answer::json(json!({
                    "id": "1-1",
                    "kind": ev.kind,
                    "plugin": "qbittorrent-integration",
                    "media_type": ev.media_type,
                    "item_id": ev.item_id,
                    "payload": ev.payload,
                    "at": "2026-11-26T00:00:00Z"
                }))
            }
        } else {
            Answer::json(json!({ "error": "no route" })).with_status(404)
        }
    })
    .await;
    up.url().to_owned()
}

async fn start_mock_qbt(torrents: Arc<Mutex<Vec<Value>>>) -> Upstream {
    Upstream::start(move |asked| {
        if asked.is("POST", "/api/v2/auth/login") {
            Answer::text("text/plain", "Ok.").with_header("Set-Cookie", "SID=tok123; HttpOnly; Path=/")
        } else if !asked.header("cookie").is_some_and(|c| c.to_ascii_lowercase().contains("sid=tok123")) {
            Answer::status(403)
        } else if asked.is("GET", "/api/v2/torrents/info") {
            Answer::json(&*torrents.lock().unwrap())
        } else if asked.is("POST", "/api/v2/torrents/add") {
            Answer::text("text/plain", if asked.text().contains("bad.torrent") { "Fails." } else { "Ok." })
        } else if asked.is("POST", "/api/v2/torrents/delete")
            || asked.is("POST", "/api/v2/torrents/stop")
            || asked.is("POST", "/api/v2/torrents/start")
        {
            Answer::status(200)
        } else {
            Answer::status(404)
        }
    })
    .await
}

/// A finished torrent and one downloading.
fn two_torrents() -> Vec<Value> {
    vec![
        json!({
            "hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "name": "Existing.Seed",
            "progress": 1.0,
            "state": "uploading",
            "size": 1000,
            "amount_left": 0,
            "eta": 8640000,
            "category": "movies",
            "save_path": "/media/downloads/movies",
            "content_path": "/media/downloads/movies/Existing.Seed"
        }),
        json!({
            "hash": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "name": "Fresh.Movie",
            "progress": 0.4,
            "state": "downloading",
            "size": 2000,
            "amount_left": 1200,
            "eta": 90,
            "category": "movies",
            "save_path": "/media/downloads/movies",
            "content_path": "/media/downloads/movies/Fresh.Movie"
        }),
    ]
}

/// The plugin, served and registered with a mock palantarr server, in front
/// of a mock qBittorrent with [`two_torrents`].
struct Harness {
    _qbt: Upstream,
    served: runtime::Served,
    plugin_url: String,
    client: http::Client,
    torrents: Arc<Mutex<Vec<Value>>>,
    server: Arc<MockServerState>,
}

impl Harness {
    async fn start() -> Self {
        let torrents = Arc::new(Mutex::new(two_torrents()));
        let qbt = start_mock_qbt(torrents.clone()).await;
        let server = Arc::new(MockServerState::default());
        let server_url = start_mock_palantarr_server(qbt.url().to_owned(), server.clone()).await;
        let bound = runtime::bind().await.unwrap();
        let plugin_url = bound.url.clone();
        let served = bound.serve(palantarr_sdk::integration::Integrated(QBittorrent::default()), &server_url, None);
        served.host.register().await.unwrap();
        Harness { _qbt: qbt, served, plugin_url, client: http::Client::new(), torrents, server }
    }

    /// `POST`s `body` to the plugin's `path`, with its key.
    async fn post(&self, path: &str, body: &Value) -> http::Response {
        self.client
            .post(format!("{}{path}", self.plugin_url))
            .header(KEY_HEADER, the_key())
            .json(body)
            .unwrap()
            .send()
            .await
            .unwrap()
    }

    /// `POST`s `body` to the plugin's app route `path` for Ada, with
    /// `permissions` (comma-separated), as the server would.
    async fn app_as(&self, path: &str, permissions: &str, body: &Value) -> http::Response {
        self.client
            .post(format!("{}/v1/app/{path}", self.plugin_url))
            .header(KEY_HEADER, the_key())
            .header(USER_HEADER, "ada@example.com")
            .header(GRANT_HEADER, "ada@example.com")
            .header(USER_PERMISSIONS_HEADER, permissions)
            .json(body)
            .unwrap()
            .send()
            .await
            .unwrap()
    }

    /// Runs the download-health job once.
    async fn health_tick(&self) -> JobOutcome {
        self.client
            .post(format!("{}/v1/jobs/download-health", self.plugin_url))
            .header(KEY_HEADER, the_key())
            .send()
            .await
            .unwrap()
            .json()
            .unwrap()
    }

    fn emitted(&self) -> Vec<EmitEvent> {
        self.server.emitted_events.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn the_manifest_offers_downloads_and_the_health_job() {
    let h = Harness::start().await;
    let manifest: Manifest = h
        .client
        .get(format!("{}/v1/manifest", h.plugin_url))
        .header(KEY_HEADER, the_key())
        .send()
        .await
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(manifest.offers.len(), 3);
    assert!(manifest.offers.iter().any(|o| o.capability == "queue"));
    assert_eq!(manifest.jobs.len(), 1);
    assert_eq!(manifest.jobs[0].id, "download-health");
    h.served.stop();
}

#[tokio::test]
async fn download_submit_falls_back_to_the_url_and_refuses_unsafe_payloads() {
    let h = Harness::start().await;
    let ok = h
        .post(
            "/v1/capabilities/download.submit",
            &json!({
                "magnet": "   ",
                "url": "https://tracker.example/good.torrent",
                "category": "movies",
                "save_path": "/media/downloads/movies"
            }),
        )
        .await;
    assert_eq!(ok.status(), 200);
    let receipt: Value = ok.json().unwrap();
    assert_eq!(receipt["ok"], true);
    assert_eq!(receipt["source"], "https://tracker.example/good.torrent");

    // Newlines, traversal, and other schemes.
    for bad_payload in [
        json!({ "url": "https://a.example/1.torrent\nhttps://evil.example/2.torrent" }),
        json!({ "url": "https://a.example/1.torrent", "save_path": "/media/../../etc" }),
        json!({ "url": "file:///etc/passwd" }),
    ] {
        let r = h.post("/v1/capabilities/download.submit", &bad_payload).await;
        assert_eq!(r.status(), 422, "expected 422 for {bad_payload}");
    }
    h.served.stop();
}

#[tokio::test]
async fn the_queue_is_normalized_with_client_protocol_and_removable() {
    let h = Harness::start().await;
    let act_resp = h.post("/v1/capabilities/queue", &json!({})).await;
    assert_eq!(act_resp.status(), 200);
    let act_val: Value = act_resp.json().unwrap();
    assert_eq!(act_val["items"].as_array().unwrap().len(), 2);
    assert_eq!(act_val["items"][0]["status"], "completed");
    assert_eq!(act_val["items"][0]["client"], "qbittorrent");
    assert_eq!(act_val["items"][0]["protocol"], "torrent");
    assert_eq!(act_val["items"][0]["removable"], true);
    assert_eq!(act_val["items"][1]["status"], "downloading");
    assert_eq!(act_val["items"][1]["progress"], 40.0);
    assert_eq!(act_val["items"][1]["eta_secs"], 90);
    h.served.stop();
}

#[tokio::test]
async fn download_remove_refuses_all_and_several_hashes_and_removes_one() {
    let h = Harness::start().await;
    for dangerous in ["all", "ALL", "aaaa|bbbb", "aaaa bbbb", ""] {
        let r = h.post("/v1/capabilities/download.remove", &json!({ "id": dangerous, "delete_files": true })).await;
        assert_eq!(r.status(), 422, "expected 422 for dangerous id {dangerous:?}");
    }
    let del = h
        .post(
            "/v1/capabilities/download.remove",
            &json!({ "id": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "delete_files": false }),
        )
        .await;
    assert_eq!(del.status(), 200);
    h.served.stop();
}

#[tokio::test]
async fn the_health_job_retries_an_undelivered_event_and_sends_it_once() {
    let h = Harness::start().await;
    // The first tick keeps its state without a storm of events.
    let j1 = h.health_tick().await;
    assert!(j1.ok);
    assert!(h.emitted().is_empty());
    assert!(h.server.stored_health.lock().unwrap().is_some(), "state persisted to host.store()");

    // Fresh.Movie completes while `/api/v1/events` transiently returns 503.
    h.torrents.lock().unwrap()[1]["state"] = json!("uploading");
    h.torrents.lock().unwrap()[1]["progress"] = json!(1.0);
    h.server.fail_events.store(true, Ordering::SeqCst);
    let j2 = h.health_tick().await;
    assert!(!j2.ok, "job must report delivery failure when emit_event fails");
    assert!(h.emitted().is_empty());

    // Once the events are taken again, the next tick delivers `download.completed`.
    h.server.fail_events.store(false, Ordering::SeqCst);
    let j3 = h.health_tick().await;
    assert!(j3.ok);
    let emitted = h.emitted();
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].kind, "download.completed");
    assert_eq!(emitted[0].payload["id"], "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");

    // And no tick after sends it again.
    let j4 = h.health_tick().await;
    assert!(j4.ok);
    assert_eq!(h.emitted().len(), 1);
    h.served.stop();
}

#[tokio::test]
async fn pausing_and_resuming_a_transfer_needs_someone_who_manages_plugins() {
    let h = Harness::start().await;
    let hash = json!({ "hash": "aaa111" });
    for path in ["pause", "resume"] {
        let browsing = h.app_as(path, "browse", &hash).await;
        assert_eq!(browsing.status(), 403, "{path} for a user who only browses");
        let managing = h.app_as(path, "browse,manage_plugins", &hash).await;
        assert_eq!(managing.status(), 200, "{path} for one who manages plugins");
    }
    h.served.stop();
}
