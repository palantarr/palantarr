//! The built-in search plugin through a real server: its view's module.

use palantarr_plugin_search::Search;
use palantarr_sdk::testing::eventually;

#[tokio::test]
async fn the_search_view_is_served() {
    let s = {
        let s = palantarr_stack_tests::Server::start(None, false).await;
        s.run(Search).await;
        s
    };
    let get = |path: &str| reqwest::get(format!("{}/api/v1/plugins/search/{path}", s.ui));
    eventually(|| async { get("ui/search.js").await.unwrap().status() }, |s| *s == 200).await;
    let js = get("ui/search.js").await.unwrap().text().await.unwrap();
    assert!(js.contains("customElements.define('palantarr-search'"));
}
