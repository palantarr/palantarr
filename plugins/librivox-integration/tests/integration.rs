#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use palantarr_plugin_librivox_integration::{Config, LibriVox};
use palantarr_sdk::integration::{Integration, Requests, Views, Watching};
use palantarr_sdk::{ItemRef, RequestStatus, SearchQuery};
use serde_json::json;
use tokio::net::TcpListener;

#[derive(Default)]
struct MockState {
    user_agents: Vec<String>,
    fail_all: bool,
}

async fn start_mock(state: Arc<Mutex<MockState>>) -> String {
    let app = Router::new()
        .route(
            "/api/feed/audiobooks",
            get(
                |State(st): State<Arc<Mutex<MockState>>>,
                 headers: HeaderMap,
                 Query(params): Query<BTreeMap<String, String>>| async move {
                    let mut g = st.lock().unwrap();
                    if let Some(ua) = headers.get("user-agent").and_then(|v| v.to_str().ok()) {
                        g.user_agents.push(ua.to_owned());
                    }
                    if g.fail_all {
                        return (StatusCode::INTERNAL_SERVER_ERROR, "upstream error".into());
                    }
                    let book = json!({
                        "id": "52",
                        "title": "Pride and Prejudice",
                        "description": "<p>Classic novel by Jane Austen.</p>",
                        "url_librivox": "https://librivox.org/pride-and-prejudice-by-jane-austen/",
                        "url_zip_file": "https://www.archive.org/download/pride_and_prejudice/pride_64kb_mp3.zip",
                        "language": "English",
                        "copyright_year": "1813",
                        "num_sections": "61",
                        "totaltime": "11:35:00",
                        "authors": [{ "first_name": "Jane", "last_name": "Austen" }],
                        "genres": [{ "name": "Romance" }]
                    });
                    if let Some(id) = params.get("id") {
                        if id == "52" {
                            return (StatusCode::OK, json!({ "books": [book] }).to_string());
                        }
                        return (StatusCode::NOT_FOUND, json!({ "error": "not found" }).to_string());
                    }
                    (StatusCode::OK, json!({ "books": [book] }).to_string())
                },
            ),
        )
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn deduplicates_title_and_author_matches_filters_discover_and_sends_user_agent() {
    let st = Arc::new(Mutex::new(MockState::default()));
    let url = start_mock(st.clone()).await;
    let cfg = Config { url, language: None, user_agent: "custom-agent/1.0".into() };
    let plugin = LibriVox::default();

    // Both title & author queries return id "52" — search_with must deduplicate to 1 hit.
    let hits = plugin.search(&cfg, SearchQuery::new("Austen")).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].item.id, "52");

    // Discover respects media_type and single-list filters.
    let wrong_mt = plugin.discover(&cfg, json!({ "media_type": "movie" })).await.unwrap();
    assert_eq!(wrong_mt["lists"].as_array().unwrap().len(), 0);

    let recent_only = plugin.discover(&cfg, json!({ "list": "recent", "limit": 3 })).await.unwrap();
    assert_eq!(recent_only["lists"].as_array().unwrap().len(), 1);
    assert_eq!(recent_only["lists"][0]["id"], json!("recent"));

    // LibriVox ranks nothing: it offers no popular list.
    let popular = plugin.discover(&cfg, json!({ "list": "popular", "limit": 3 })).await.unwrap();
    assert_eq!(popular["lists"].as_array().unwrap().len(), 0);

    // Request declines non-audiobook media types and unknown IDs.
    let declined_mt = plugin
        .request(&cfg, ItemRef { media_type: "movie".into(), item_id: "52".into(), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(declined_mt.status, RequestStatus::Declined);

    let declined_id = plugin
        .request(&cfg, ItemRef { media_type: "audiobook".into(), item_id: "99999".into(), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(declined_id.status, RequestStatus::Declined);

    // Every request sent the configured User-Agent header.
    let uas = st.lock().unwrap().user_agents.clone();
    assert!(!uas.is_empty());
    assert!(uas.iter().all(|ua| ua == "custom-agent/1.0"));

    // Upstream 500 surfaces cleanly as a failed Doctor check.
    st.lock().unwrap().fail_all = true;
    assert!(!plugin.check_upstream(&cfg).await.ok);
}
