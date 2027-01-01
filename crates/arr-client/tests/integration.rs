#![cfg(not(target_arch = "wasm32"))]
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::{collections::HashMap, time::Duration};

use axum::{
    Json, Router,
    extract::Query,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use palantarr_arr_client::{ArrClient, ArrError, parse_media_cover_ref};
use palantarr_sdk::{ImageSize, http, runtime::PluginError};
use serde_json::{Value, json};
use tokio::net::TcpListener;

async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn url_normalization_and_query_encoding_work_across_prefixes() {
    let app = Router::new()
        .route(
            "/api/v3/movie/lookup",
            get(|headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(headers.get("x-api-key").and_then(|v| v.to_str().ok()), Some("k3"));
                Json(json!({ "term": q.get("term").cloned().unwrap_or_default() }))
            }),
        )
        .route("/api/v1/artist", get(|| async { Json(json!([{ "id": 1 }])) }))
        .route("/api/badges", get(|| async { Json(json!({ "movies": 2, "episodes": 3 })) }))
        .route("/custom/ping", get(|| async { Json(json!({ "ok": true })) }));

    let base = spawn(app).await;
    let http = http::Client::new();

    let v3 = ArrClient::v3(&http, &format!("{base}///"), "k3", "Radarr");
    let got: Value = v3.get_json("/movie/lookup", &[("term", "Spider-Man: No Way Home & More".into())]).await.unwrap();
    assert_eq!(got["term"], "Spider-Man: No Way Home & More");

    let v1 = ArrClient::v1(&http, &base, "k1", "Lidarr");
    let artists: Vec<Value> = v1.get_json("artist", &[]).await.unwrap();
    assert_eq!(artists.len(), 1);

    let api = ArrClient::api(&http, &base, "kb", "Bazarr");
    let badges: Value = api.get_json("badges", &[]).await.unwrap();
    assert_eq!(badges["movies"], 2);

    let custom = ArrClient::new(&http, &base, "kc", "/custom/", "Custom");
    let ping: Value = custom.get_json("/ping", &[]).await.unwrap();
    assert_eq!(ping["ok"], true);
}

#[tokio::test]
async fn structured_errors_and_plugin_error_conversion() {
    let app = Router::new()
        .route("/api/v3/bad-json", get(|| async { "not-json" }))
        .route("/api/v3/unauth", get(|| async { StatusCode::UNAUTHORIZED }))
        .route("/api/v3/forbidden", post(|| async { StatusCode::FORBIDDEN }))
        .route("/api/v3/fail", post(|| async { StatusCode::BAD_GATEWAY }));

    let base = spawn(app).await;
    let http = http::Client::new();
    let client = ArrClient::v3(&http, &base, "k", "Sonarr");

    let deser = client.get_json::<Value>("bad-json", &[]).await.unwrap_err();
    assert!(matches!(deser, ArrError::Deserialize { service: "Sonarr", .. }));
    let pe: PluginError = deser.into();
    assert!(matches!(pe, PluginError::Upstream(m) if m.contains("unexpected Sonarr response")));

    let unauth = client.get_json::<Value>("unauth", &[]).await.unwrap_err();
    assert!(matches!(unauth, ArrError::Unauthorized { service: "Sonarr" }));

    let forbidden = client.post_empty("forbidden", &json!({})).await.unwrap_err();
    assert!(matches!(forbidden, ArrError::Unauthorized { service: "Sonarr" }));

    let bad_gw = client.post_json::<_, Value>("fail", &json!({})).await.unwrap_err();
    assert!(matches!(bad_gw, ArrError::HttpStatus { service: "Sonarr", status: 502 }));

    // Closed port triggers Transport error.
    let closed_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed_listener.local_addr().unwrap();
    drop(closed_listener);
    let dead =
        ArrClient::v3(&http, &format!("http://{closed_addr}"), "k", "Sonarr").with_timeout(Duration::from_secs(2));
    let transport = dead.get_json::<Value>("series", &[]).await.unwrap_err();
    assert!(matches!(transport, ArrError::Transport { service: "Sonarr", .. }));
    let status = dead.check_system_status().await;
    assert!(!status.ok);
    assert!(status.message.contains("Sonarr unreachable"), "got: {}", status.message);
}

#[tokio::test]
async fn system_status_and_health_edge_cases() {
    let app = Router::new()
        .route("/api/v3/system/status", get(|| async { Json(json!({ "version": "   " })) }))
        .route(
            "/api/v3/health",
            get(|| async {
                Json(json!([
                    { "type": "", "message": "Plain warning" },
                    { "type": "warning", "message": "   " },
                    { "type": "error", "message": "Indexer down" }
                ]))
            }),
        )
        .route("/api/system/status", get(|| async { Json(json!({ "data": { "bazarr_version": " 1.5.0 " } })) }));

    let base = spawn(app).await;
    let http = http::Client::new();

    let empty_ver = ArrClient::v3(&http, &base, "k", "Radarr").check_system_status().await;
    assert!(empty_ver.ok);
    assert_eq!(empty_ver.message, "Connected");

    let health = ArrClient::v3(&http, &base, "k", "Radarr").check_health().await;
    assert!(!health.ok);
    assert_eq!(health.message, "Plain warning; [error] Indexer down");

    let bazarr = ArrClient::api(&http, &base, "k", "Bazarr").check_system_status().await;
    assert!(bazarr.ok);
    assert_eq!(bazarr.message, "Bazarr v1.5.0");
}

#[tokio::test]
async fn media_cover_default_content_type_and_error_paths() {
    let app = Router::new()
        .route("/MediaCover/7/poster-250.jpg", get(|| async { (StatusCode::OK, vec![1u8, 2, 3]) }))
        .route("/MediaCover/8/poster-250.jpg", get(|| async { StatusCode::UNAUTHORIZED }))
        .route("/MediaCover/9/poster-250.jpg", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }));

    let base = spawn(app).await;
    let http = http::Client::new();
    let client = ArrClient::v3(&http, &base, "k", "Radarr");

    // Axum sets application/octet-stream for Vec<u8>; verify passthrough.
    let img = client.fetch_media_cover(7, "poster-250.jpg").await.unwrap().unwrap();
    assert_eq!(img.body, vec![1, 2, 3]);
    assert!(client.fetch_media_cover(999, "poster-250.jpg").await.unwrap().is_none());

    let unauth = client.fetch_media_cover(8, "poster-250.jpg").await.unwrap_err();
    assert!(matches!(unauth, ArrError::Unauthorized { service: "Radarr" }));

    let err = client.fetch_media_cover(9, "poster-250.jpg").await.unwrap_err();
    assert!(matches!(err, ArrError::HttpStatus { service: "Radarr", status: 500 }));

    // Reject empty variant prefix.
    assert_eq!(parse_media_cover_ref("v//42/poster", ImageSize::Card), None);
}

#[tokio::test]
async fn a_paged_list_is_read_to_its_end() {
    use std::collections::HashMap;

    // 250 queue records, 100 to a page, as an *arr serves them.
    let app = axum::Router::new().route(
        "/api/v3/queue",
        axum::routing::get(|axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>| async move {
            let page: usize = q["page"].parse().unwrap();
            let size: usize = q["pageSize"].parse().unwrap();
            let records: Vec<_> =
                ((page - 1) * size..(page * size).min(250)).map(|i| serde_json::json!({ "id": i })).collect();
            axum::Json(serde_json::json!({ "page": page, "pageSize": size, "totalRecords": 250, "records": records }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let http = palantarr_sdk::http::Client::new();
    let client = palantarr_arr_client::ArrClient::v3(&http, &base, "k", "Radarr");
    let all: Vec<Queued> = client.get_all_records("queue", &[]).await.unwrap();
    assert_eq!(all.len(), 250);
    assert_eq!(all.last().unwrap().id, 249);
    let capped: Vec<Queued> = client.read_pages("queue", &[], 120, 120, Some).await.unwrap();
    assert_eq!(capped.len(), 120);
}

#[tokio::test]
async fn a_list_without_a_total_ends_at_its_short_page() {
    // An upstream that doesn't say its total, or ignores the page asked for.
    let app = axum::Router::new().route(
        "/api/v3/queue",
        axum::routing::get(|| async { axum::Json(serde_json::json!({ "records": [{ "id": 1 }, { "id": 2 }] })) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = palantarr_sdk::http::Client::new();
    let client = palantarr_arr_client::ArrClient::v3(&http, &base, "k", "Radarr");
    let all: Vec<serde_json::Value> = client.get_all_records("queue", &[]).await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn matches_are_read_past_the_first_page_until_there_are_enough() {
    use std::collections::HashMap;

    // 1000 history records, one in ten a match: the third match is past
    // the first page of 100.
    let app = axum::Router::new().route(
        "/api/v3/history",
        axum::routing::get(|axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>| async move {
            let page: usize = q["page"].parse().unwrap();
            let size: usize = q["pageSize"].parse().unwrap();
            let records: Vec<_> = ((page - 1) * size..(page * size).min(1000))
                .map(|i| serde_json::json!({ "id": i, "hit": i % 10 == 0 }))
                .collect();
            axum::Json(serde_json::json!({ "totalRecords": 1000, "records": records }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let http = palantarr_sdk::http::Client::new();
    let client = palantarr_arr_client::ArrClient::v3(&http, &base, "k", "Radarr");
    let hit = |r: Hit| r.hit.then_some(r.id);
    let some: Vec<usize> = client.read_pages("history", &[], 15, 10_000, hit).await.unwrap();
    assert_eq!(some, (0..15).map(|i| i * 10).collect::<Vec<_>>());
    // Every match there is, when fewer than asked.
    let all: Vec<usize> = client.read_pages("history", &[], 500, 10_000, hit).await.unwrap();
    assert_eq!(all.len(), 100);
    // No further than the scan allows.
    let near: Vec<usize> = client.read_pages("history", &[], 500, 200, hit).await.unwrap();
    assert_eq!(near.len(), 20);
}

/// A queue record, as far as these tests read it.
#[derive(serde::Deserialize)]
struct Queued {
    id: usize,
}

/// A history record that may or may not match.
#[derive(serde::Deserialize)]
struct Hit {
    id: usize,
    hit: bool,
}

/// An *arr with two quality profiles and two root folders that records what
/// is added to it.
async fn arr_to_add_to() -> (String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
    let added = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let sink = added.clone();
    let app = Router::new()
        .route(
            "/api/v3/qualityprofile",
            get(|| async { Json(json!([{ "id": 1, "name": "Any" }, { "id": 4, "name": "HD-1080p" }])) }),
        )
        .route(
            "/api/v3/rootfolder",
            get(|| async { Json(json!([{ "id": 2, "path": "/films" }, { "id": 5, "path": "/movies" }])) }),
        )
        .route(
            "/api/v3/movie",
            post(move |Json(body): Json<Value>| async move {
                sink.lock().unwrap().push(body);
                StatusCode::CREATED
            }),
        );
    (spawn(app).await, added)
}

#[tokio::test]
async fn a_title_is_placed_where_the_settings_name_or_else_first() {
    let (base, _) = arr_to_add_to().await;
    let http = http::Client::new();
    let client = ArrClient::v3(&http, &base, "k", "Radarr");
    let first = client.placement(None, None).await.unwrap();
    assert_eq!((first.quality_profile, first.root_folder.as_str()), (1, "/films"));
    let named = client.placement(Some("HD-1080p"), Some("5")).await.unwrap();
    assert_eq!((named.quality_profile, named.root_folder.as_str()), (4, "/movies"));
    let missing = client.placement(None, Some("/nowhere")).await.unwrap_err();
    assert_eq!(missing.to_string(), "Radarr has no root folder /nowhere");
    let missing = client.placement(Some("4K"), None).await.unwrap_err();
    assert_eq!(missing.to_string(), "Radarr has no quality profile 4K");
}

#[tokio::test]
async fn a_title_is_added_as_looked_up_monitored_and_placed() {
    let (base, added) = arr_to_add_to().await;
    let http = http::Client::new();
    let client = ArrClient::v3(&http, &base, "k", "Radarr");
    let placement = client.placement(Some("4"), None).await.unwrap();
    let found = json!({ "title": "Fight Club", "tmdbId": 550, "monitored": false });
    let extra = [("addOptions", json!({ "searchForMovie": true }))];
    client.add("movie", found, &placement, &extra).await.unwrap();
    assert_eq!(
        added.lock().unwrap().as_slice(),
        [json!({
            "title": "Fight Club", "tmdbId": 550, "monitored": true,
            "qualityProfileId": 4, "rootFolderPath": "/films",
            "addOptions": { "searchForMovie": true }
        })]
    );
    // A lookup that is not a title is not sent.
    let err = client.add("movie", json!([]), &placement, &[]).await.unwrap_err();
    assert_eq!(err.to_string(), "unexpected Radarr response: its movie lookup was not one title");
    assert_eq!(added.lock().unwrap().len(), 1);
    // A refusal is the *arr's.
    let err = client.add("series", json!({}), &placement, &[]).await.unwrap_err();
    assert!(matches!(err, ArrError::HttpStatus { service: "Radarr", status: 404 }), "{err:?}");
}
