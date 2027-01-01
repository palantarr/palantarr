use palantarr_e2e_integration::{TestStack, seed};
use serde_json::json;

/// Starts a throwaway Jellyfin instance, completes its wizard, and pairs a real
/// Seerr v3.5.2 container to it so Seerr initializes completely and serves live
/// TMDB search, request counts, recent requests, datasets, and canned reports.
#[tokio::test]
async fn seerr_live_container() {
    let up = seed::seerr().await;
    let mut stack = TestStack::start().await;
    stack.mount("seerr-integration", json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url() })).await;

    stack.assert_doctor_checks("seerr-integration", &["upstream"]).await;

    // Verify search hits real TMDB through Seerr!
    let (st, search) = stack.get_json("search?q=The%20Matrix&media_type=movie").await;
    assert_eq!(st, 200, "seerr search failed: {search}");
    assert_eq!(search["failures"], json!([]), "seerr search failures: {search}");
    assert!(
        !search["results"].as_array().unwrap().is_empty(),
        "expected real TMDB search results from Seerr: {search}"
    );

    let (st, counts) = stack.get_json("fills/seerr-integration/counts").await;
    assert_eq!(st, 200, "fill counts failed: {counts}");
    assert_eq!(counts["kind"], "stat");

    let (st, recent) = stack.get_json("fills/seerr-integration/recent").await;
    assert_eq!(st, 200, "fill recent failed: {recent}");
    assert_eq!(recent["kind"], "list");

    let (st, ds) = stack.get_json("datasets/seerr-integration/requests").await;
    assert_eq!(st, 200, "dataset requests failed: {ds}");
    assert!(ds["rows"].is_array());

    let count = stack.assert_all_canned_reports_run("seerr-integration").await;
    assert_eq!(count, 2);
}
