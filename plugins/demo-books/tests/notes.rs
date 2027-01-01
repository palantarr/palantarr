#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! The Shelf's notes: one per book, kept for the user who wrote it.

use palantarr_plugin_demo_books::DemoBooks;
use palantarr_sdk::{
    http::Method::{Get, Post},
    testing::FakeServer,
};
use serde_json::{Value, json};

#[tokio::test]
async fn a_note_is_kept_per_book_changed_and_cleared_by_its_text() {
    let server = FakeServer::start().await;
    let books = server.serve(DemoBooks::default()).await;
    let reader = Some("browse");
    let notes = || async {
        let r = books.call(Get, "/v1/app/notes", reader, None).await;
        assert_eq!(r.status(), 200, "{}", r.text());
        r.json::<Value>().unwrap()["notes"].clone()
    };
    assert_eq!(notes().await, json!({}));

    for (book, text) in [("moby-dick", " Call me Ishmael. "), ("emma", "Box Hill"), ("emma", "Box Hill, again")] {
        let r = books.call(Post, &format!("/v1/app/notes/{book}"), reader, Some(&json!({ "text": text }))).await;
        assert_eq!((r.status(), r.json::<Value>().unwrap()), (200, json!({ "saved": book })));
    }
    assert_eq!(notes().await, json!({ "emma": "Box Hill, again", "moby-dick": "Call me Ishmael." }));

    // No text, or none but spaces: the note is gone.
    for body in [None, Some(json!({ "text": "  " }))] {
        let r = books.call(Post, "/v1/app/notes/emma", reader, body.as_ref()).await;
        assert_eq!(r.status(), 200, "{body:?}: {}", r.text());
    }
    assert_eq!(notes().await, json!({ "moby-dick": "Call me Ishmael." }));

    for (method, path) in [(Get, "notes/emma"), (Post, "notes"), (Get, "shelves")] {
        let r = books.call(method, &format!("/v1/app/{path}"), reader, None).await;
        assert_eq!(r.status(), 422, "{path}: {}", r.text());
        assert!(r.text().contains("no "), "{path}: {}", r.text());
    }
}
