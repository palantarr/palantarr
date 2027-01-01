use std::time::Duration;

use palantarr_e2e_integration::{TestStack, says, seed};
use palantarr_sdk::testing::eventually_within;
use serde_json::{Value, json};

#[tokio::test]
async fn romm_live_container() {
    let seeded = seed::romm().await;
    let (user, password) = seed::ROMM_LOGIN;
    let mut stack = TestStack::start().await;
    stack
        .mount(
            "romm-integration",
            json!({ "url": seeded.url(), "username": user, "password": password, "publicUrl": seeded.url() }),
        )
        .await;

    stack.assert_doctor_checks("romm-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "romm library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "romm library failures: {lib}");
    assert!(says(&lib["rows"], "Super Mario Bros"), "a scanned ROM: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "romm calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "romm calendar failures: {cal}");

    let (st, search) = stack.get_json("search?q=mario&media_type=game").await;
    assert_eq!(st, 200, "romm search failed: {search}");
    assert_eq!(search["failures"], json!([]), "romm search failures: {search}");
    assert!(says(&search["results"], "Super Mario Advance"), "a ROM found: {search}");

    let (st, fill) = stack.get_json("fills/romm-integration/recent").await;
    assert_eq!(st, 200, "romm fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");

    let (st, ds) = stack.get_json("datasets/romm-integration/roms").await;
    assert_eq!(st, 200, "romm dataset roms failed: {ds}");
    assert!(says(&ds["rows"], "Super Mario Advance"), "a scanned ROM: {ds}");

    let count = stack.assert_all_canned_reports_run("romm-integration").await;
    assert_eq!(count, 2);

    // One gone from RomM's disk isn't held, though RomM keeps saying it had it.
    let roms = seed::romm_without(&seeded, "gba/Super Mario Advance (USA).gba").await;
    assert_eq!(roms.len(), 2, "RomM forgets it: this holds nothing: {roms:?}");
    // The server keeps a library's page a while.
    let page = || async { stack.get_json("library/page?limit=500").await.1["rows"].clone() };
    let gone = |rows: &Value| !says(rows, "Super Mario Advance");
    let left = eventually_within(Duration::from_secs(60), Duration::from_secs(1), page, gone).await;
    assert!(gone(&left) && says(&left, "Super Mario Bros"), "{left:#}");
    let (_, search) = stack.get_json("search?q=mario&media_type=game").await;
    assert!(!says(&search["results"], "Super Mario Advance"), "gone from disk: {search}");
}
