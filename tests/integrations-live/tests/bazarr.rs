use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn bazarr_live_container() {
    let seeded = seed::bazarr().await;
    let mut stack = TestStack::start().await;
    stack
        .mount("bazarr-integration", json!({ "url": seeded.url(), "apiKey": seeded.secret, "publicUrl": seeded.url() }))
        .await;

    stack.assert_doctor_checks("bazarr-integration", &["upstream", "providers"]).await;

    let (st, fill) = stack.get_json("fills/bazarr-integration/missing").await;
    assert_eq!(st, 200, "fill missing failed: {fill}");
    assert_eq!(fill["kind"], "stat");

    let (st, wanted) = stack.get_json("fills/bazarr-integration/wanted").await;
    assert_eq!(st, 200, "fill wanted failed: {wanted}");
    assert!(says(&wanted["items"], "The Matrix"), "the film without subtitles: {wanted}");

    let (st, ds) = stack.get_json("datasets/bazarr-integration/wanted").await;
    assert_eq!(st, 200, "dataset wanted failed: {ds}");
    assert!(says(&ds["rows"], "The Matrix"), "the film without subtitles: {ds}");
    assert!(says(&ds["rows"], "English"), "wanted in English: {ds}");

    let count = stack.assert_all_canned_reports_run("bazarr-integration").await;
    assert_eq!(count, 2);
}
