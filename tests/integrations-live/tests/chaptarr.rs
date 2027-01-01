use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn chaptarr_live_container() {
    let up = seed::chaptarr().await;
    let mut stack = TestStack::start().await;
    let settings = json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url(), "flavour": "chaptarr" });
    stack.mount("readarr-integration", settings).await;

    stack.assert_doctor_checks("readarr-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "library failures: {lib}");
    assert!(says(&lib["rows"], "Dracula"), "the seeded book: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "calendar failures: {cal}");

    let (st, ds) = stack.get_json("datasets/readarr-integration/books").await;
    assert_eq!(st, 200, "dataset books failed: {ds}");
    assert!(says(&ds["rows"], "Dracula"), "the seeded book: {ds}");

    let count = stack.assert_all_canned_reports_run("readarr-integration").await;
    assert_eq!(count, 3);
}
