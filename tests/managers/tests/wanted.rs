//! The Wanted plugin through a real server: a wish whose download fails is
//! wanted again, and the next sync takes another release.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_plugin_palantarr_wanted::Wanted;
use palantarr_sdk::events;
use palantarr_sdk::testing::eventually;
use palantarr_stack_tests::{
    Server,
    managers::{Feeds, release},
    requests::Ui,
};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";

/// The wish called `title` as the merged library shows it.
async fn shown(ui: &Ui, title: &str) -> Value {
    let (_, library) = ui.get("library/page?limit=500", ADA).await;
    let items = library["rows"].as_array().cloned().unwrap_or_default();
    items.into_iter().find(|i| i["title"] == title).unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_wish_whose_download_fails_is_wanted_again_and_taken_from_another_release() {
    let (first, second) = ("debian-13-netinst.iso", "debian-13-netinst-dvd.iso");
    let feeds = Feeds { releases: vec![release(first), release(second)], ..Default::default() };
    let s = Server::start(None, true).await;
    s.run(Requests).await;
    s.run(Wanted::default()).await;
    let client = s.serve(feeds.clone()).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);
    let asked = json!({"plugin": "palantarr-wanted", "media_type": "file", "item_id": "Debian 13 netinst", "title": "Debian 13 netinst"});
    let (status, made) = ui.post("plugins/palantarr-requests/app/requests", ADA, asked).await;
    assert_eq!(status, 200, "{made}");

    let sync = || ui.post("jobs/palantarr-wanted/rss-sync/run", ADA, json!({}));
    assert_eq!(sync().await.0, 200);
    let handed = feeds.handed_at_least(1).await;
    assert_eq!(handed.len(), 1, "a wish takes one release: {handed:?}");

    Feeds::give_up(&client, events::DOWNLOAD_FAILED, "file", "wish-file-debian-13-netinst", &handed[0]).await;
    let wish = eventually(|| shown(&ui, "Debian 13 netinst"), |w| w["subtitle"] == "wanted").await;
    assert_eq!(wish["subtitle"], "wanted", "{wish}");

    assert_eq!(sync().await.0, 200);
    let handed = feeds.handed_at_least(2).await;
    assert_eq!(handed.len(), 2, "{handed:?}");
    assert_ne!(handed[0], handed[1], "the failed release isn't taken again");
}
