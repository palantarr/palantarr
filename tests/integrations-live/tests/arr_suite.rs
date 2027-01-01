use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn radarr_live_container() {
    let up = seed::radarr().await;
    let mut stack = TestStack::start().await;
    stack.mount("radarr-integration", json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url() })).await;

    stack.assert_doctor_checks("radarr-integration", &["upstream"]).await;

    // Real TMDB lookup through Radarr.
    let (st, search) = stack.get_json("search?q=The%20Matrix&media_type=movie").await;
    assert_eq!(st, 200, "radarr search failed: {search}");
    assert_eq!(search["failures"], json!([]), "radarr search failures: {search}");
    assert_eq!(search["results"][0]["media_type"], "movie", "{search}");
    assert!(says(&search["results"], "The Matrix"), "{search}");

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "library failures: {lib}");
    let mut ids: Vec<&str> = lib["rows"].as_array().unwrap().iter().filter_map(|i| i["id"].as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["10331", "603"], "the seeded films: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "calendar failures: {cal}");

    let (st, ds) = stack.get_json("datasets/radarr-integration/movies").await;
    assert_eq!(st, 200, "dataset movies failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 2, "the seeded films: {ds}");
    assert!(says(&ds, "The Matrix") && says(&ds, "Night of the Living Dead"), "{ds}");

    let count = stack.assert_all_canned_reports_run("radarr-integration").await;
    assert_eq!(count, 2);
}

#[tokio::test]
async fn sonarr_live_container() {
    let up = seed::sonarr().await;
    let mut stack = TestStack::start().await;
    stack.mount("sonarr-integration", json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url() })).await;

    stack.assert_doctor_checks("sonarr-integration", &["upstream"]).await;

    // Real TVDB lookup through Sonarr.
    let (st, search) = stack.get_json("search?q=Breaking%20Bad&media_type=series").await;
    assert_eq!(st, 200, "sonarr search failed: {search}");
    assert_eq!(search["failures"], json!([]), "sonarr search failures: {search}");
    assert_eq!(search["results"][0]["media_type"], "series", "{search}");

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "library failures: {lib}");
    assert_eq!(lib["rows"].as_array().unwrap().len(), 1, "the seeded series: {lib}");
    assert_eq!(lib["rows"][0]["id"], "81189");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "calendar failures: {cal}");

    let (st, ds) = stack.get_json("datasets/sonarr-integration/series").await;
    assert_eq!(st, 200, "dataset series failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 1, "the seeded series: {ds}");
    assert_eq!(ds["rows"][0]["year"], 2008);

    let count = stack.assert_all_canned_reports_run("sonarr-integration").await;
    assert_eq!(count, 3);
}

#[tokio::test]
async fn prowlarr_live_container() {
    let up = seed::prowlarr().await;
    let mut stack = TestStack::start().await;
    stack.mount("prowlarr-integration", json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url() })).await;

    stack.assert_doctor_checks("prowlarr-integration", &["upstream", "indexers"]).await;

    let (st, fill) = stack.get_json("fills/prowlarr-integration/indexers").await;
    assert_eq!(st, 200, "fill indexers failed: {fill}");
    assert_eq!(fill["kind"], "stat");
    assert_eq!(fill["value"], "1", "the seeded indexer: {fill}");

    let (st, ds) = stack.get_json("datasets/prowlarr-integration/indexers").await;
    assert_eq!(st, 200, "dataset indexers failed: {ds}");
    assert_eq!(ds["rows"][0]["indexer"], seed::FEED, "{ds}");

    let count = stack.assert_all_canned_reports_run("prowlarr-integration").await;
    assert_eq!(count, 2);
}
