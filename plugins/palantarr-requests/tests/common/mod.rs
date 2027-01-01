#![allow(dead_code)] // each test binary uses part of it
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A server for the requests plugin to run against: its store, the plugins
//! it sends requests to (an item `sent` is taken; `moved` is taken, its
//! request moved on meanwhile, as a status check would; any other refused),
//! who takes requests for what, and what it emits.
//!
//! The live plugins: `films-a` (movies and series), `films-b` (movies) and
//! `shows` (series). Movies are taken by `films-b`, then `films-a`, in the
//! admin's order; series by none (`shows` switched off, `films-a` taking
//! only movies).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    GRANT_HEADER, KEY_HEADER, Manifest, MediaType, USER_HEADER, USER_PERMISSIONS_HEADER, http, runtime::Served,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct Shared {
    /// Documents by key, with their versions.
    docs: Arc<Mutex<HashMap<String, (Value, i64)>>>,
    /// A write over a document at this version fails.
    fails_at: i64,
    events: Arc<Mutex<Vec<Value>>>,
    /// Where each item's plugin says its requests stand (`ItemStatus`es).
    statuses: Arc<Mutex<Value>>,
}

pub struct Mock {
    pub plugin: String,
    shared: Shared,
    pub served: Served,
}

/// A waiting request for `item_id`, Bo's.
pub fn waiting(item_id: &str) -> Value {
    json!({"owner": "bo@example.com", "plugin": "shelf", "media_type": "thing", "item_id": item_id,
           "title": "A thing", "status": "waiting",
           "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"})
}

/// The requests kept; no other collection has any.
async fn listed(State(s): State<Shared>, Path(collection): Path<String>) -> Json<Value> {
    let docs = s.docs.lock().unwrap();
    let kept = docs.iter().filter(|_| collection == "requests");
    let items: Vec<Value> = kept
        .map(|(key, (v, version))| {
            json!({"key": key, "value": v, "version": version, "updated_at": "2026-01-01T00:00:00Z"})
        })
        .collect();
    Json(json!({"items": items, "next": null}))
}

/// The plugin, registered with a server holding `docs` (each at version 1),
/// where a document's write at `fails_at` fails.
pub async fn start(docs: &[(&str, Value)], fails_at: i64) -> Mock {
    let shared = Shared {
        docs: Arc::new(Mutex::new(docs.iter().map(|(k, v)| ((*k).to_owned(), (v.clone(), 1))).collect())),
        fails_at,
        events: Default::default(),
        statuses: Arc::new(Mutex::new(json!([]))),
    };
    let app = Router::new()
        .route(
            "/api/v1/plugins",
            post(|| async { Json(json!({"key": "requests-key", "settings_version": 1})) })
                .get(|| async { Json(live_plugins()) }),
        )
        .route(
            "/api/v1/broker/providers",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                if q.get("capability").map(String::as_str) == Some("request.parts") {
                    return Json(json!([]));
                }
                assert_eq!(q.get("capability").map(String::as_str), Some("request"));
                let order: &[&str] = match q.get("media_types").map(String::as_str) {
                    Some("movie") => &["films-b", "films-a"],
                    _ => &[],
                };
                Json(json!(order))
            }),
        )
        .route(
            "/api/v1/plugins/{plugin}/requests/status",
            post(|State(s): State<Shared>| async move { Json(s.statuses.lock().unwrap().clone()) }),
        )
        .route("/api/v1/plugins/{plugin}/requests/allowed", post(|| async { Json(json!({"allowed": true})) }))
        .route("/api/v1/settings/plugin", get(|| async { Json(json!({"version": 1, "values": {}})) }))
        .route("/api/v1/store/plugin/{collection}", get(listed))
        .route(
            "/api/v1/store/plugin/{collection}/{key}",
            get(|State(s): State<Shared>, Path((_, key)): Path<(String, String)>| async move {
                match s.docs.lock().unwrap().get(&key) {
                    Some((v, version)) => (
                        StatusCode::OK,
                        Json(json!({"key": key, "value": v, "version": version,
                                    "updated_at": "2026-01-01T00:00:00Z"})),
                    ),
                    None => (StatusCode::NOT_FOUND, Json(json!({"error": "not found"}))),
                }
            })
            .put(
                |State(s): State<Shared>,
                 Path((_, key)): Path<(String, String)>,
                 headers: HeaderMap,
                 Json(value): Json<Value>| async move {
                    let mut docs = s.docs.lock().unwrap();
                    let version = docs.get(&key).map_or(0, |(_, v)| *v);
                    let expected =
                        headers.get("if-match").and_then(|v| v.to_str().ok()?.trim_matches('"').parse::<i64>().ok());
                    if expected.is_some_and(|e| e != version) {
                        return (StatusCode::CONFLICT, Json(json!({"error": "changed", "current": version})));
                    }
                    if version >= s.fails_at {
                        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "the disk is full"})));
                    }
                    docs.insert(key.clone(), (value, version + 1));
                    (StatusCode::OK, Json(json!({"key": key, "version": version + 1})))
                },
            ),
        )
        .route(
            "/api/v1/plugins/{plugin}/requests",
            post(|State(s): State<Shared>, Json(item): Json<Value>| async move {
                match item["item_id"].as_str() {
                    Some("sent") => (StatusCode::OK, Json(json!({"status": "requested"}))),
                    Some("moved") => {
                        let mut docs = s.docs.lock().unwrap();
                        let (doc, version) = docs.get_mut("moved").unwrap();
                        doc["status"] = json!("downloading");
                        *version += 1;
                        (StatusCode::OK, Json(json!({"status": "requested"})))
                    }
                    _ => (StatusCode::BAD_GATEWAY, Json(json!({"error": "the shelf is closed"}))),
                }
            }),
        )
        .route(
            "/api/v1/events",
            post(|State(s): State<Shared>, Json(ev): Json<Value>| async move {
                s.events.lock().unwrap().push(ev);
                Json(json!({}))
            }),
        )
        .with_state(shared.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let plugin = bound.url.clone();
    let served = bound.serve(Requests, &format!("http://{addr}"), None);
    served.host.register().await.unwrap();
    Mock { plugin, shared, served }
}

/// The live plugins' manifests.
fn live_plugins() -> Vec<Manifest> {
    let plugin = |id: &str, types: &[&str]| Manifest {
        id: id.into(),
        name: format!("The {id}"),
        media_types: types.iter().map(|&t| MediaType { id: t.into(), name: t.into(), ..Default::default() }).collect(),
        ..Default::default()
    };
    vec![plugin("films-a", &["movie", "series"]), plugin("films-b", &["movie"]), plugin("shows", &["series"])]
}

impl Mock {
    /// Bo asks for `body` (a `NewRequest`).
    pub async fn ask(&self, body: &Value) -> http::Response {
        self.as_bo(http::Client::new().post(format!("{}/v1/app/requests", self.plugin)).json(body).unwrap()).await
    }

    /// What the plugin's app answers Bo at `GET path`.
    pub async fn get(&self, path: &str) -> http::Response {
        self.as_bo(http::Client::new().get(format!("{}/v1/app/{path}", self.plugin))).await
    }

    async fn as_bo(&self, req: http::RequestBuilder) -> http::Response {
        req.header(KEY_HEADER, "requests-key")
            .header(USER_HEADER, "bo@example.com")
            .header(GRANT_HEADER, "g2")
            .header(USER_PERMISSIONS_HEADER, "request")
            .send()
            .await
            .unwrap()
    }

    /// Ada, an approver, approves the request at `key`.
    pub async fn approve(&self, key: &str) -> http::Response {
        http::Client::new()
            .post(format!("{}/v1/app/approve", self.plugin))
            .header(KEY_HEADER, "requests-key")
            .header(USER_HEADER, "ada@example.com")
            .header(GRANT_HEADER, "g1")
            .header(USER_PERMISSIONS_HEADER, "approve_requests")
            .json(&json!({"key": key}))
            .unwrap()
            .send()
            .await
            .unwrap()
    }

    /// Each item's plugin says its requests stand as `statuses` do from now
    /// on, and the `refresh` job asks them.
    pub async fn refresh(&self, statuses: Value) {
        *self.shared.statuses.lock().unwrap() = statuses;
        let job = http::Client::new().post(format!("{}/v1/jobs/refresh", self.plugin));
        let ran = job.header(KEY_HEADER, "requests-key").send().await.unwrap();
        assert_eq!(ran.status(), 200, "{}", ran.text());
    }

    /// The document kept at `key`.
    pub fn doc(&self, key: &str) -> Value {
        self.shared.docs.lock().unwrap().get(key).map(|(v, _)| v.clone()).unwrap()
    }

    /// What the plugin emitted, as sent.
    pub fn events(&self) -> Vec<Value> {
        self.shared.events.lock().unwrap().clone()
    }
}
