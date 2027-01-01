use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn navidrome_live_container() {
    let up = seed::navidrome().await;
    let mut stack = TestStack::start().await;
    stack
        .mount(
            "navidrome-integration",
            json!({ "url": up.url(), "username": "admin", "password": up.secret, "publicUrl": up.url() }),
        )
        .await;

    stack.assert_doctor_checks("navidrome-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "navidrome library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "navidrome library failures: {lib}");
    assert!(says(&lib["rows"], "Scott Joplin") && says(&lib["rows"], "Erik Satie"), "{lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "navidrome calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "navidrome calendar failures: {cal}");

    let (st, search) = stack.get_json("search?q=joplin&media_type=music").await;
    assert_eq!(st, 200, "navidrome search failed: {search}");
    assert_eq!(search["failures"], json!([]), "navidrome search failures: {search}");
    assert!(says(&search["results"], "Scott Joplin"), "{search}");

    let (st, fill) = stack.get_json("fills/navidrome-integration/recent").await;
    assert_eq!(st, 200, "navidrome fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");
    assert!(says(&fill, "Ragtime"), "{fill}");

    let (st, ds) = stack.get_json("datasets/navidrome-integration/albums").await;
    assert_eq!(st, 200, "navidrome dataset albums failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 2, "the seeded albums: {ds}");

    let count = stack.assert_all_canned_reports_run("navidrome-integration").await;
    assert_eq!(count, 2);
}
