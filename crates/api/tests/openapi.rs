//! The public media API OpenAPI 3.1.0 document
//! (`crates/api/media-api.openapi.json`), generated from the
//! Rust response types' JSON Schemas. Fails when out of date; regenerate with
//!
//!   PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test openapi

#![cfg(feature = "schema")]

use std::path::PathBuf;

#[test]
fn the_public_media_openapi_matches_the_types() {
    let doc = palantarr_api::openapi::document();
    assert_eq!(doc["openapi"], "3.1.0");
    assert!(doc["paths"].get("/api/media/v1/library").is_none(), "the library is paged only");
    assert!(doc["paths"].get("/api/media/v1/search").is_some());
    assert!(doc["paths"].get("/api/media/v1/calendar").is_some());
    assert!(doc["paths"].get("/api/media/v1/events").is_some());
    assert!(doc["components"]["schemas"].get("LibraryPage").is_some());
    assert!(doc["components"]["schemas"].get("ItemAssetsView").is_some());
    // The calendar's range is the server's `start` and `end`.
    let names: Vec<&str> = doc["paths"]["/api/media/v1/calendar"]["get"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert_eq!(names, ["start", "end", "media_types"]);

    let mut rendered = serde_json::to_string_pretty(&doc).unwrap();
    rendered.push('\n');

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("media-api.openapi.json");
    if std::env::var_os("PALANTARR_UPDATE_REFERENCE").is_some() {
        std::fs::write(&path, &rendered).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        on_disk == rendered,
        "crates/api/media-api.openapi.json is out of date: run\n  \
         PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test openapi"
    );
}
