use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn lidarr_live_container() {
    let up = seed::lidarr().await;
    let mut stack = TestStack::start().await;
    stack.mount("lidarr-integration", json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url() })).await;

    stack.assert_doctor_checks("lidarr-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "lidarr library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "lidarr library failures: {lib}");
    assert!(says(&lib["rows"], "Daft Punk"), "the seeded artist: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "lidarr calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "lidarr calendar failures: {cal}");

    let (st, ds) = stack.get_json("datasets/lidarr-integration/artists").await;
    assert_eq!(st, 200, "lidarr dataset artists failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 1, "the seeded artist: {ds}");
    assert!(says(&ds, "Daft Punk"), "{ds}");

    let count = stack.assert_all_canned_reports_run("lidarr-integration").await;
    assert_eq!(count, 3);
}
