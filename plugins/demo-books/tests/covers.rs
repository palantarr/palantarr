#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A cover is the plugin's own: served from its `covers/` folder, never
//! fetched from where the image came from.

use palantarr_plugin_demo_books::DemoBooks;
use palantarr_sdk::{http::Method::Get, testing::FakeServer};

#[tokio::test]
async fn a_cover_is_the_thumbnail_in_the_plugins_folder() {
    let server = FakeServer::start().await;
    let books = server.serve(DemoBooks::default()).await;
    for (reference, file) in [("cover/book/b2.jpg", "book/b2.jpg"), ("cover/audiobook/a1.jpg", "audiobook/a1.jpg")] {
        let r = books.call(Get, &format!("/v1/images/{reference}"), Some("browse"), None).await;
        assert_eq!(r.status(), 200, "{reference}: {}", r.text());
        assert_eq!(r.header("content-type"), Some("image/jpeg"), "{reference}");
        let kept = std::fs::read(format!("{}/covers/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(r.bytes() == kept.as_slice(), "{reference}: the committed thumbnail, not the source's image");
    }
}
