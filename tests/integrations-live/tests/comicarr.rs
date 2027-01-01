use palantarr_e2e_integration::{TestStack, says, seed};
use serde_json::json;

#[tokio::test]
async fn comicarr_live_container() {
    let seeded = seed::comicarr().await;
    let (user, password) = seed::COMICARR_LOGIN;
    let mut stack = TestStack::start().await;
    stack
        .mount(
            "comicarr-integration",
            json!({
                "url": seeded.url(),
                "apiKey": seeded.secret,
                "username": user,
                "password": password,
                "publicUrl": seeded.url()
            }),
        )
        .await;

    stack.assert_doctor_checks("comicarr-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "library failures: {lib}");
    assert!(says(&lib["rows"], "Yotsuba"), "the added manga: {lib}");

    let (st, ds) = stack.get_json("datasets/comicarr-integration/series").await;
    assert_eq!(st, 200, "dataset series failed: {ds}");
    assert!(says(&ds["rows"], "Yotsuba"), "the added manga: {ds}");

    let count = stack.assert_all_canned_reports_run("comicarr-integration").await;
    assert_eq!(count, 2);
}
