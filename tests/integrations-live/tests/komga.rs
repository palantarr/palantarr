#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use std::time::Duration;

use palantarr_e2e_integration::{TestStack, says, seed};
use palantarr_sdk::testing::eventually_within;
use reqwest::Method;
use serde_json::{Value, json};

#[tokio::test]
async fn komga_live_container() {
    let up = seed::komga().await;
    let mut stack = TestStack::start().await;
    stack.mount("komga-integration", json!({ "url": up.url(), "apiKey": up.secret, "publicUrl": up.url() })).await;

    stack.assert_doctor_checks("komga-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "komga library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "komga library failures: {lib}");
    assert!(says(&lib["rows"], "Little Nemo in Slumberland") && says(&lib["rows"], "Norakuro"), "{lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "komga calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "komga calendar failures: {cal}");

    let (st, search) = stack.get_json("search?q=nemo").await;
    assert_eq!(st, 200, "komga search failed: {search}");
    assert_eq!(search["failures"], json!([]), "komga search failures: {search}");
    assert!(says(&search["results"], "Little Nemo in Slumberland"), "{search}");

    let (st, fill) = stack.get_json("fills/komga-integration/recent").await;
    assert_eq!(st, 200, "komga fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");
    assert!(says(&fill, "Norakuro"), "{fill}");

    let (st, ds) = stack.get_json("datasets/komga-integration/series").await;
    assert_eq!(st, 200, "komga dataset series failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 2, "the seeded series: {ds}");

    let count = stack.assert_all_canned_reports_run("komga-integration").await;
    assert_eq!(count, 2);

    // A series and a book gone from its disk: Komga keeps both, marked so,
    // and palantarr has neither.
    up.container().exec(&["rm", "-r", "/data/manga/Norakuro"]).unwrap();
    let book = "/data/comics/Little Nemo in Slumberland/Little Nemo in Slumberland v02.cbz";
    up.container().exec(&["rm", book]).unwrap();
    let send = |method: Method, path: &str| {
        stack.http.request(method, format!("{}/api/v1/{path}", up.url())).header("X-API-Key", &up.secret).send()
    };
    let libraries: Value = send(Method::GET, "libraries").await.unwrap().json().await.unwrap();
    for library in libraries.as_array().unwrap() {
        let scan = format!("libraries/{}/scan", library["id"].as_str().unwrap());
        assert!(send(Method::POST, &scan).await.unwrap().status().is_success());
    }
    let now = || async {
        let held = stack.call("komga-integration", "library", json!({})).await.unwrap();
        let id = held[0]["id"].as_str().unwrap();
        let (_, books) = stack.get_json(&format!("downloads/komga-integration/comic/{id}/assets")).await;
        (books, held)
    };
    let gone = |(books, held): &(Value, Value)| held.as_array().unwrap().len() == 1 && !says(books, "v02");
    let left = eventually_within(Duration::from_secs(60), Duration::from_secs(1), now, gone).await;
    assert!(gone(&left) && says(&left.0, "v01"), "{left:#?}");
}
