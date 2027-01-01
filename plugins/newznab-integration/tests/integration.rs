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
use palantarr_plugin_newznab_integration::{Config, IndexerEntry, Newznab};
use palantarr_sdk::{SearchQuery, runtime::PluginError};
use serde_json::json;
use tokio::net::TcpListener;

#[derive(Default)]
struct Capture {
    queries: Vec<BTreeMap<String, String>>,
    user_agents: Vec<String>,
}

async fn start_mock_indexers(cap: Arc<Mutex<Capture>>) -> String {
    let app = Router::new()
        .route(
            "/good/api",
            get(|State(st): State<Arc<Mutex<Capture>>>, headers: HeaderMap, Query(params): Query<BTreeMap<String, String>>| async move {
                {
                    let mut g = st.lock().unwrap();
                    g.queries.push(params.clone());
                    if let Some(ua) = headers.get("user-agent").and_then(|v| v.to_str().ok()) {
                        g.user_agents.push(ua.to_owned());
                    }
                }
                if params.get("t").map(String::as_str) == Some("caps") {
                    return (
                        StatusCode::OK,
                        r#"<caps><server title="GoodNZB"/><searching><search available="yes"/></searching><categories><category id="2000" name="Movies"/></categories></caps>"#.to_owned(),
                    );
                }
                (
                    StatusCode::OK,
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/">
  <channel>
    <item>
      <title>Arrival.2016.2160p</title>
      <guid>nzb-101</guid>
      <pubDate>Mon, 26 Oct 2026 12:00:00 +0000</pubDate>
      <enclosure url="https://good.example/101.nzb" length="9000000000" type="application/x-nzb" />
      <newznab:attr name="category" value="2000" />
      <newznab:attr name="imdb" value="2543164" />
    </item>
  </channel>
</rss>"#.to_owned(),
                )
            }),
        )
        .route(
            "/error-xml/api",
            get(|| async {
                (
                    StatusCode::OK,
                    r#"<?xml version="1.0"?><error code="100" description="Incorrect user credentials"/>"#,
                )
            }),
        )
        .route("/broken/api", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .with_state(cap);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn sends_exact_newznab_params_survives_partial_indexer_failure_and_validates_inputs() {
    let cap = Arc::new(Mutex::new(Capture::default()));
    let base = start_mock_indexers(cap.clone()).await;
    let plugin = Newznab::default();

    let cfg = Config {
        indexers: vec![
            IndexerEntry {
                name: "GoodNZB".into(),
                url: format!("{base}/good/api"),
                api_key: Some("k-123".into()),
                protocol: "nzb".into(),
                categories: vec![2000],
                enabled: true,
            },
            IndexerEntry {
                name: "BrokenIndexer".into(),
                url: format!("{base}/broken/api"),
                api_key: None,
                protocol: "nzb".into(),
                categories: vec![],
                enabled: true,
            },
            IndexerEntry {
                name: "DisabledBad".into(),
                url: format!("{base}/error-xml/api"),
                api_key: None,
                protocol: "torrent".into(),
                categories: vec![],
                enabled: false,
            },
        ],
        user_agent: "palantarr-test/1.0".into(),
    };

    // Partial failure resilience: BrokenIndexer returns 500, GoodNZB still succeeds.
    let res = plugin
        .indexer_search_with(
            &cfg,
            json!({
                "query": "Arrival",
                "media_type": "movie",
                "external_ids": { "imdb": "tt2543164", "tmdb": "329865" },
                "categories": [2000, 2040],
                "limit": 10,
                "offset": 5
            }),
        )
        .await
        .unwrap();
    let items = res["results"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], json!("Arrival.2016.2160p"));
    assert_eq!(items[0]["publish_date"], json!("2026-10-26T12:00:00+00:00"));

    // Verify exact outbound Newznab query parameters & User-Agent.
    let queries = cap.lock().unwrap().queries.clone();
    assert_eq!(queries.len(), 1);
    let q = &queries[0];
    assert_eq!(q.get("t").map(String::as_str), Some("movie"));
    assert_eq!(q.get("q").map(String::as_str), Some("Arrival"));
    assert_eq!(q.get("imdbid").map(String::as_str), Some("2543164"));
    assert_eq!(q.get("tmdbid").map(String::as_str), Some("329865"));
    assert_eq!(q.get("cat").map(String::as_str), Some("2000,2040"));
    assert_eq!(q.get("apikey").map(String::as_str), Some("k-123"));
    assert_eq!(q.get("limit").map(String::as_str), Some("10"));
    assert_eq!(q.get("offset").map(String::as_str), Some("5"));
    assert_eq!(cap.lock().unwrap().user_agents[0], "palantarr-test/1.0");

    // Protocol filter ("torrent") skips all nzb indexers and disabled torrent indexer -> empty results.
    let tor_only =
        plugin.indexer_search_with(&cfg, json!({ "query": "Arrival", "protocol": "torrent" })).await.unwrap();
    assert_eq!(tor_only["results"].as_array().unwrap().len(), 0);

    // Interactive search_with maps results and filters by media_type.
    let interactive =
        plugin.search_with(&cfg, SearchQuery { q: "Arrival".into(), media_type: Some("movie".into()) }).await.unwrap();
    assert_eq!(interactive.len(), 1);
    assert_eq!(interactive[0].item.media_type, "movie");

    // Validation errors.
    assert!(matches!(
        plugin.indexer_search_with(&cfg, json!({ "external_ids": { "isbn": "9780441172719" } })).await,
        Err(PluginError::BadRequest(_))
    ));
    assert!(matches!(
        plugin.indexer_search_with(&cfg, json!({ "query": "x", "categories": [-1] })).await,
        Err(PluginError::BadRequest(_))
    ));
    assert!(matches!(
        plugin.indexer_search_with(&cfg, json!({ "query": "x", "limit": 0 })).await,
        Err(PluginError::BadRequest(_))
    ));

    // Doctor check fails when one enabled indexer is broken, and reports error XML cleanly.
    let doc_check = plugin.check_indexers(&cfg).await;
    assert!(!doc_check.ok);
    assert!(doc_check.message.contains("BrokenIndexer"));

    // All-fail configuration propagates Upstream error.
    let all_bad = Config {
        indexers: vec![IndexerEntry {
            name: "BadAuth".into(),
            url: format!("{base}/error-xml/api"),
            api_key: Some("wrong".into()),
            protocol: "nzb".into(),
            categories: vec![],
            enabled: true,
        }],
        ..Config::default()
    };
    assert!(matches!(
        plugin.indexer_search_with(&all_bad, json!({ "query": "test" })).await,
        Err(PluginError::Upstream(_))
    ));
}
