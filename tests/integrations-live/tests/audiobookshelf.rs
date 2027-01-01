use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn audiobookshelf_live_container() {
    let up = seed::audiobookshelf().await;
    let mut stack = TestStack::start().await;
    stack
        .mount("audiobookshelf-integration", json!({ "url": up.url(), "token": up.secret, "publicUrl": up.url() }))
        .await;

    stack.assert_doctor_checks("audiobookshelf-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "audiobookshelf library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "audiobookshelf library failures: {lib}");
    assert!(says(&lib["rows"], "Frankenstein") && says(&lib["rows"], "The Hound of the Baskervilles"), "{lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "audiobookshelf calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "audiobookshelf calendar failures: {cal}");

    let (st, fill) = stack.get_json("fills/audiobookshelf-integration/recent").await;
    assert_eq!(st, 200, "audiobookshelf fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");
    assert!(says(&fill, "Frankenstein"), "{fill}");

    let (st, ds) = stack.get_json("datasets/audiobookshelf-integration/items").await;
    assert_eq!(st, 200, "audiobookshelf dataset items failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 2, "the seeded books: {ds}");

    let count = stack.assert_all_canned_reports_run("audiobookshelf-integration").await;
    assert_eq!(count, 2);
}
