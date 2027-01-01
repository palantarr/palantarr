//! A real video, requested by its link and downloaded into Videos' library:
//! NASA's "Zvezda" animation (public domain), served from a local feed,
//! fetched by palantarr's HTTP downloader through brokered
//! `download.submit`, imported when its download completes, and probed.

use std::time::Duration;

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{ZVEZDA, fetch},
};
use palantarr_sdk::testing::{Answer, TempDir, Upstream, eventually_within};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[tokio::test]
async fn a_public_domain_video_requested_by_its_link_lands_in_the_library() {
    let bytes = std::fs::read(fetch(&ZVEZDA).await).unwrap();
    let feed = Upstream::start(move |asked| match asked.path.as_str() {
        "/zvezda.mpg" => Answer::text("video/mpeg", bytes.clone()),
        _ => Answer::status(404),
    })
    .await;
    let root = TempDir::new("videos-download");
    let (library, downloads) = (root.path().join("library"), root.path().join("downloads"));

    let mut stack = TestStack::start().await;
    stack.mount("palantarr-http-download", json!({ "downloadDir": downloads.to_string_lossy() })).await;
    let videos = stack.mount("palantarr-videos", json!({ "libraryRoot": library.to_string_lossy() })).await;

    let link = format!("{}/zvezda.mpg", feed.url());
    let asked = json!({ "media_type": "video", "item_id": link });
    let outcome = stack.call(&videos, "request", asked).await.unwrap_or_else(|e| panic!("requesting {link}: {e}"));
    assert_eq!(outcome["status"], "requested", "{outcome}");
    assert!(outcome["message"].as_str().is_some_and(|m| m.starts_with("Submitted")), "{outcome}");

    // Imported as its download completes: nothing else is run.
    let held = || async { stack.call(&videos, "library", json!({})).await.unwrap() };
    let available = |l: &Value| l[0]["available"] == true;
    let held = eventually_within(Duration::from_secs(120), Duration::from_secs(1), held, available).await;
    assert!(available(&held), "not imported in time: {held}\nVideos:\n{}", stack.logs(&videos));
    assert_eq!(feed.asked().iter().filter(|a| a.is("GET", "/zvezda.mpg")).count(), 1, "fetched from the feed once");

    let video = &held[0];
    assert_eq!(video["title"], "zvezda", "titled by its file: {video}");
    assert_eq!(video["link"], link.as_str(), "{video}");
    let file = video["files"][0]["name"].as_str().expect("its file");
    let kept = std::fs::read(library.join(file)).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&kept)), ZVEZDA.sha256, "the library's {file}");
    assert_eq!(video["fields"]["size_bytes"], kept.len(), "{video}");
    // Probed as the program stream it is: 352x240 MPEG-1, nine seconds
    // long (no whole minute).
    assert_eq!(video["fields"]["resolution"], "240p", "{video}");
    assert_eq!(video["fields"]["runtime"], 0, "{video}");
}
