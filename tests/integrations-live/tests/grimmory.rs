use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn grimmory_live_container() {
    let seeded = seed::grimmory().await;
    let (user, password) = seed::GRIMMORY_LOGIN;
    let mut stack = TestStack::start().await;
    stack
        .mount(
            "grimmory-integration",
            json!({ "url": seeded.url(), "username": user, "password": password, "publicUrl": seeded.url() }),
        )
        .await;

    stack.assert_doctor_checks("grimmory-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "library failures: {lib}");
    assert!(says(&lib["rows"], "Frankenstein") && says(&lib["rows"], "Dracula"), "the two books: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "calendar failures: {cal}");

    let (st, fill) = stack.get_json("fills/grimmory-integration/recent").await;
    assert_eq!(st, 200, "fill recent failed: {fill}");
    assert!(says(&fill["items"], "Dracula"), "a recent book: {fill}");

    let (st, ds) = stack.get_json("datasets/grimmory-integration/books").await;
    assert_eq!(st, 200, "dataset books failed: {ds}");
    assert!(says(&ds["rows"], "Mary Shelley"), "a book's author: {ds}");

    let count = stack.assert_all_canned_reports_run("grimmory-integration").await;
    assert_eq!(count, 2);
}
