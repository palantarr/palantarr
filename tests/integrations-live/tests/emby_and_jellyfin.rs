#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use palantarr_e2e_integration::{
    TestStack, says,
    seed::{self, Seeded},
};
use serde_json::json;

/// Held to the same.
const PLUGINS: [&str; 2] = ["jellyfin-integration", "emby-integration"];

/// What `url` answers, held to it answering well.
async fn text(url: &str) -> String {
    let r = reqwest::get(url).await.unwrap();
    let (st, said) = (r.status(), r.text().await.unwrap());
    assert_eq!(st, 200, "{url}: {said}");
    said
}

#[tokio::test]
async fn jellyfin_live_container() {
    held_to(seed::jellyfin().await, PLUGINS[0]).await;
}

#[tokio::test]
async fn emby_live_container() {
    held_to(seed::emby().await, PLUGINS[1]).await;
}

/// What `plugin` does, `up` the server it's of.
async fn held_to(up: Seeded, plugin: &str) {
    let base = up.url();

    let mut stack = TestStack::start().await;
    stack
        .mount(plugin, json!({ "url": base, "apiKey": up.secret, "publicUrl": base, "userId": up.value("user") }))
        .await;

    stack.assert_doctor_checks(plugin, &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "library failures: {lib}");
    for title in ["The General", "Night of the Living Dead", "The Twilight Zone"] {
        assert!(says(&lib["rows"], title), "the seeded {title}: {lib}");
    }

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "calendar failures: {cal}");

    let (st, search) = stack.get_json("search?q=general").await;
    assert_eq!(st, 200, "search failed: {search}");
    assert_eq!(search["failures"], json!([]), "search failures: {search}");
    assert!(says(&search["results"], "The General"), "{search}");

    let (st, fill) = stack.get_json(&format!("fills/{plugin}/recent")).await;
    assert_eq!(st, 200, "fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");
    assert!(says(&fill, "Night of the Living Dead"), "{fill}");

    let (st, ds) = stack.get_json(&format!("datasets/{plugin}/counts")).await;
    assert_eq!(st, 200, "dataset counts failed: {ds}");
    assert!(!ds["rows"].as_array().unwrap().is_empty(), "{ds}");

    let count = stack.assert_all_canned_reports_run(plugin).await;
    assert_eq!(count, 1);

    // A film converted as it plays: its playlist, then a piece of it.
    let general = lib["rows"].as_array().unwrap().iter().find(|r| r["title"] == "The General").unwrap();
    let id = general["id"].as_str().unwrap();
    let (st, files) = stack.get_json(&format!("downloads/{plugin}/movie/{id}/assets")).await;
    assert_eq!(st, 200, "{files}");
    let live = files["assets"].as_array().unwrap().iter().find(|a| a["converts"].is_string());
    let live = live.unwrap_or_else(|| panic!("a converted one: {files}"))["id"].as_str().unwrap().to_owned();
    let mint = format!("downloads/{plugin}/movie/{id}/grant/{live}");
    let (st, granted) = stack.post_json(&mint, json!({})).await;
    assert_eq!(st, 200, "{granted}");
    let at = format!("{}{}", stack.ui, granted["url"].as_str().unwrap());
    let list = |text: String| text.lines().find(|l| !l.starts_with('#')).unwrap_or_else(|| panic!("{text}")).to_owned();
    let begun = list(text(&format!("{at}/index.m3u8")).await);
    let piece = list(text(&format!("{at}/{begun}")).await);
    let session = begun.rsplit_once('/').unwrap().0;
    let ts = reqwest::get(format!("{at}/{session}/{piece}")).await.unwrap();
    assert_eq!(ts.status(), 200, "{piece}");
    let ts = ts.bytes().await.unwrap();
    assert!(ts.len() > 188 && ts[0] == 0x47 && ts[188] == 0x47, "an MPEG transport stream: {} bytes", ts.len());

    // Without a userId, the library is still there.
    let mut stack_no_uid = TestStack::start().await;
    stack_no_uid.mount(plugin, json!({ "url": base, "apiKey": up.secret, "publicUrl": base })).await;
    let (st, lib2) = stack_no_uid.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "library without userId failed: {lib2}");
    assert_eq!(lib2["failures"], json!([]), "library without userId had failures: {lib2}");
    assert!(says(&lib2["rows"], "The General"), "{lib2}");
}
