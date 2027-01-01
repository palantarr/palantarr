//! An integration as a WebAssembly component in the server's plugin host: its
//! upstream reached over WASI HTTP, with the key an admin set. Needs
//! `--features plugin-host`.

#![cfg(feature = "plugin-host")]
#![allow(clippy::unwrap_used)]

use axum::{Json, Router, routing::get};
use palantarr_stack_tests::{components::component, hosted::Hosted};
use serde_json::{Value, json};

const RADARR: &str = "radarr-integration";

#[tokio::test]
async fn an_integration_reaches_its_upstream_over_wasi_http() {
    let films = json!([{
        "id": 7,
        "title": "Dune",
        "year": 2021,
        "tmdbId": 438631,
        "hasFile": true,
        "monitored": true,
        "status": "released",
        "genres": ["Science Fiction"],
        "images": []
    }]);
    let radarr = Router::new()
        .route("/api/v3/system/status", get(async || Json(json!({ "version": "5.9.0" }))))
        .route("/api/v3/movie", get(async move || Json(films)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, radarr).await.unwrap() });

    let hosted =
        Hosted::start(RADARR, &component(&[RADARR], RADARR), json!({ "url": url, "apiKey": "test-key" })).await;
    let page = hosted.http.get(format!("{}/api/v1/library/page", hosted.base)).send().await.unwrap();
    let library: Value = page.json().await.unwrap();
    let titles: Vec<_> = library["rows"].as_array().unwrap().iter().map(|r| &r["title"]).collect();
    assert_eq!(titles, ["Dune"]);

    let check = hosted.check("upstream").await;
    assert_eq!(check["ok"], true, "{check}");
    assert!(check["message"].as_str().unwrap().contains("5.9.0"), "{check}");
}
