//! End-to-end HTTP integration tests for `palantarr-plugin-prowlarr-integration`
//! exercising the real `palantarr_sdk::runtime::Bound::serve` plugin server,
//! registration + settings fetch, and `POST /v1/capabilities/indexer.search`.

#![cfg(not(target_arch = "wasm32"))]

use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};

use palantarr_plugin_prowlarr_integration::Prowlarr;
use palantarr_sdk::testing::{Answer, Upstream};
use palantarr_sdk::{Manifest, http, runtime};
use serde_json::{Value, json};

use palantarr_sdk::KEY_HEADER;

/// The key the mock server issued: shown on every call to the plugin, as
/// the server shows it.
fn the_key() -> &'static str {
    "plug-key"
}

async fn start_mock_prowlarr(status_override: Arc<AtomicU16>) -> Upstream {
    Upstream::start(move |asked| {
        let forced = status_override.load(Ordering::SeqCst);
        if forced != 0 {
            Answer::status(forced)
        } else if asked.header("x-api-key") != Some("secret-key") {
            Answer::status(401)
        } else if asked.is("GET", "/api/v1/search") {
            Answer::text(
                "application/json",
                r#"[
                    {
                        "guid":"rel-1",
                        "title":"Arrival.2016.2160p",
                        "indexer":"Alpha",
                        "indexerId":7,
                        "protocol":"torrent",
                        "size":4294967296,
                        "seeders":99,
                        "leechers":12,
                        "downloadUrl":"http://prowlarr/dl/rel-1",
                        "magnetUrl":"magnet:?xt=urn:btih:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "infoUrl":"https://alpha.example/rel-1",
                        "publishDate":"2026-11-20T08:00:00Z",
                        "categories":[{"id":2045}]
                    },
                    {
                        "guid":"rel-2",
                        "title":"Arrival.2016.1080p.NZB",
                        "indexer":"BetaNZB",
                        "indexerId":8,
                        "protocol":"usenet",
                        "size":1073741824,
                        "downloadUrl":"http://prowlarr/dl/rel-2.nzb",
                        "categories":[{"id":2040}]
                    }
                ]"#,
            )
        } else {
            Answer::status(404)
        }
    })
    .await
}

async fn start_mock_palantarr_server(prowlarr_url: String) -> String {
    let up = Upstream::start(move |asked| {
        if asked.is("POST", "/api/v1/plugins") {
            Answer::json(json!({ "key": "plug-key", "settings_version": 1 }))
        } else if asked.is("GET", "/api/v1/settings/plugin") {
            Answer::json(json!({
                "version": 1,
                "values": {
                    "url": prowlarr_url,
                    "apiKey": "secret-key"
                }
            }))
        } else {
            Answer::text("application/json", "{}").with_status(404)
        }
    })
    .await;
    up.url().to_owned()
}

#[tokio::test]
async fn prowlarr_capability_endpoint_works_over_http_with_settings_and_error_handling() {
    let status_override = Arc::new(AtomicU16::new(0));
    let prowlarr = start_mock_prowlarr(status_override.clone()).await;
    let server_url = start_mock_palantarr_server(prowlarr.url().to_owned()).await;

    let bound = runtime::bind().await.unwrap();
    let plugin_url = bound.url.clone();
    let served = bound.serve(palantarr_sdk::integration::Integrated(Prowlarr::default()), &server_url, None);
    served.host.register().await.unwrap();

    let client = http::Client::new();

    // 1. Manifest over HTTP advertises `indexer.search` with both tags.
    let manifest: Manifest = client
        .get(format!("{plugin_url}/v1/manifest"))
        .header(KEY_HEADER, the_key())
        .send()
        .await
        .unwrap()
        .json()
        .unwrap();
    let offer = manifest.offers.iter().find(|o| o.capability == "indexer.search").unwrap();
    assert_eq!(offer.tags, vec!["torrent", "nzb"]);

    // 2. Valid `POST /v1/capabilities/indexer.search` returns normalized results.
    let resp = client
        .post(format!("{plugin_url}/v1/capabilities/indexer.search"))
        .header(KEY_HEADER, the_key())
        .json(&json!({
            "query": "Arrival",
            "media_type": "movie",
            "categories": [2040, 2045],
            "external_ids": { "imdb": "tt2543164", "tmdb": "329865" },
            "limit": 1,
            "offset": 0
        }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().unwrap();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1, "limit=1 must cap results");
    assert_eq!(results[0]["guid"], "rel-1");
    assert_eq!(results[0]["protocol"], "torrent");
    assert_eq!(results[0]["size_bytes"], 4_294_967_296i64);
    assert_eq!(results[0]["seeders"], 99);
    assert_eq!(results[0]["leechers"], 12);
    let captured = prowlarr.asked().iter().rev().find(|a| a.is("GET", "/api/v1/search")).unwrap().query.clone();
    assert!(captured.contains("type=movie") && captured.contains("ImdbId") && captured.contains("TmdbId"));

    // 3. Invalid payloads return 422 Unprocessable Entity.
    let bad = client
        .post(format!("{plugin_url}/v1/capabilities/indexer.search"))
        .header(KEY_HEADER, the_key())
        .json(&json!({ "external_ids": { "unknown_scheme": "123" } }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 422);

    let bad_cat = client
        .post(format!("{plugin_url}/v1/capabilities/indexer.search"))
        .header(KEY_HEADER, the_key())
        .json(&json!({ "query": "Arrival", "categories": [-5] }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(bad_cat.status(), 422);

    // 4. Unsupported capability returns 501 Not Implemented.
    let unsup = client
        .post(format!("{plugin_url}/v1/capabilities/other.cap"))
        .header(KEY_HEADER, the_key())
        .json(&json!({}))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(unsup.status(), 501);

    // 5. Upstream 500 surfaces as 502 Bad Gateway.
    status_override.store(500, Ordering::SeqCst);
    let err = client
        .post(format!("{plugin_url}/v1/capabilities/indexer.search"))
        .header(KEY_HEADER, the_key())
        .json(&json!({ "query": "Arrival" }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(err.status(), 502);

    served.stop();
}
