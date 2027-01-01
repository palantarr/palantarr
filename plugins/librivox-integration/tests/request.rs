//! Requesting an audiobook: saved to the library, and its ZIP handed to an
//! HTTP downloader where there is one.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{Arc, Mutex};

use palantarr_plugin_librivox_integration::{Config, LibriVox};
use palantarr_sdk::integration::{Requests, Views};
use palantarr_sdk::{
    BrokerAnswer, BrokerRequest, BrokerResponse, Failure, ItemRef, LibraryQuery, RequestOutcome, RequestStatus,
    testing::{Answer, FakeServer, Upstream},
};
use serde_json::{Value, json};

const ZIP: &str = "https://archive.example/pride_64kb_mp3.zip";

/// A LibriVox with book 52 (its ZIP `zip`) and nothing else.
async fn librivox(zip: Option<&'static str>) -> (Upstream, Config) {
    let up = Upstream::start(move |asked| match asked.query_value("id").as_deref() {
        Some("52") => Answer::json(json!({ "books": [{
            "id": "52", "title": " Pride and Prejudice ", "url_zip_file": zip,
            "authors": [{ "first_name": "Jane", "last_name": "Austen" }]
        }] })),
        _ => Answer::json(json!({ "error": "Audiobooks could not be found" })).with_status(404),
    })
    .await;
    let cfg = Config { url: up.url().into(), language: None, user_agent: "test".into() };
    (up, cfg)
}

fn audiobook(id: &str) -> ItemRef {
    ItemRef::new("audiobook", id)
}

/// The brokered calls the server is asked, answered as `answer` says.
fn downloader(
    server: &FakeServer,
    answer: impl Fn() -> Result<BrokerResponse, String> + Send + Sync + 'static,
) -> Arc<Mutex<Vec<BrokerRequest>>> {
    let asked = Arc::new(Mutex::new(vec![]));
    let log = asked.clone();
    server.answer_broker(move |req| {
        log.lock().unwrap().push(req.clone());
        answer()
    });
    asked
}

fn queued(payload: Value) -> Result<BrokerResponse, String> {
    Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "http-dl".into(), payload }], failures: vec![] })
}

fn outcome(o: &RequestOutcome) -> (RequestStatus, &str) {
    (o.status, o.message.as_deref().unwrap_or_default())
}

#[tokio::test]
async fn a_book_is_saved_and_its_zip_handed_to_a_downloader() {
    let (_up, cfg) = librivox(Some(ZIP)).await;
    let server = FakeServer::start().await;
    let asked = downloader(&server, || queued(json!({ "id": "dl-7" })));
    let lv = LibriVox::default();
    let out = server.within(lv.request(&cfg, audiobook("52"))).await.unwrap();
    assert_eq!(
        outcome(&out),
        (RequestStatus::Requested, "Saved to LibriVox library and submitted to HTTP downloader (dl-7)")
    );
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let call = &asked[0];
    assert_eq!(
        (call.capability.as_str(), call.media_type.as_deref(), call.tag.as_deref()),
        ("download.submit", Some("audiobook"), Some("http"))
    );
    assert_eq!(
        call.payload,
        json!({ "url": ZIP, "name": "Pride and Prejudice.zip", "media_type": "audiobook", "category": "audiobooks" })
    );
    // Saved: it is in the library now.
    let library = server.within(lv.library(&cfg, LibraryQuery::default())).await.unwrap();
    assert_eq!(library.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["52"]);

    // A downloader that doesn't say its id.
    downloader(&server, || queued(json!({})));
    let out = server.within(lv.request(&cfg, audiobook("52"))).await.unwrap();
    assert_eq!(outcome(&out).1, "Saved to LibriVox library and submitted to HTTP downloader (queued)");
}

#[tokio::test]
async fn a_zip_link_with_a_space_is_handed_off_as_a_url() {
    // As LibriVox gives an Archive bundle: its format named in the path.
    let (_up, cfg) = librivox(Some("https://archive.example/compress/pride/formats=64KBPS MP3&file=/pride.zip")).await;
    let server = FakeServer::start().await;
    let asked = downloader(&server, || queued(json!({ "id": "dl-8" })));
    let out = server.within(LibriVox::default().request(&cfg, audiobook("52"))).await.unwrap();
    assert_eq!(outcome(&out).0, RequestStatus::Requested);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked[0].payload["url"], "https://archive.example/compress/pride/formats=64KBPS%20MP3&file=/pride.zip");
}

#[tokio::test]
async fn a_downloader_refusing_the_zip_says_why() {
    let (_up, cfg) = librivox(Some(ZIP)).await;
    let server = FakeServer::start().await;
    downloader(&server, || {
        Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("http-dl", "download url refused")] })
    });
    let out = server.within(LibriVox::default().request(&cfg, audiobook("52"))).await.unwrap();
    assert_eq!(
        outcome(&out),
        (
            RequestStatus::Available,
            "Saved to LibriVox library; not handed to a downloader: http-dl: download url refused \
             (ZIP: https://archive.example/pride_64kb_mp3.zip)"
        )
    );
}

#[tokio::test]
async fn with_no_downloader_to_take_it_the_book_is_saved_with_its_zip_named() {
    let (_up, cfg) = librivox(Some(ZIP)).await;
    let lv = LibriVox::default();
    let saved =
        (RequestStatus::Available, "Saved to LibriVox library (ZIP: https://archive.example/pride_64kb_mp3.zip)");
    // None offers download.submit.
    let server = FakeServer::start().await;
    let out = server.within(lv.request(&cfg, audiobook("52"))).await.unwrap();
    assert_eq!(outcome(&out), saved);
    // The server failing the call: kept, so saved, and why it wasn't handed.
    downloader(&server, || Err("the server is down".into()));
    let out = server.within(lv.request(&cfg, audiobook("52"))).await.unwrap();
    assert_eq!(outcome(&out).0, RequestStatus::Available);
    assert!(outcome(&out).1.contains("not handed to a downloader: server: HTTP 500: the server is down"), "{out:?}");
}

#[tokio::test]
async fn not_run_by_a_server_it_says_nothing_was_saved_and_names_the_zip() {
    let lv = LibriVox::default();
    let (_up, cfg) = librivox(Some(ZIP)).await;
    let out = lv.request(&cfg, audiobook("52")).await.unwrap();
    assert_eq!(
        outcome(&out),
        (
            RequestStatus::Available,
            "Not saved: no palantarr server to keep it (ZIP: https://archive.example/pride_64kb_mp3.zip)"
        )
    );
    let (_up, cfg) = librivox(None).await;
    let out = lv.request(&cfg, audiobook("52")).await.unwrap();
    assert_eq!(outcome(&out), (RequestStatus::Available, "Not saved: no palantarr server to keep it"));
}

#[tokio::test]
async fn a_book_without_a_zip_is_saved_and_nothing_submitted() {
    for zip in [None, Some("  ")] {
        let (_up, cfg) = librivox(zip).await;
        let server = FakeServer::start().await;
        let asked = downloader(&server, || queued(json!({ "id": "dl-1" })));
        let out = server.within(LibriVox::default().request(&cfg, audiobook("52"))).await.unwrap();
        assert_eq!(outcome(&out), (RequestStatus::Available, "Saved to LibriVox library"), "{zip:?}");
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn what_it_cannot_request_is_declined_and_a_failing_store_fails_it() {
    let (_up, cfg) = librivox(Some(ZIP)).await;
    let server = FakeServer::start().await;
    let lv = LibriVox::default();
    let film = server.within(lv.request(&cfg, ItemRef::new("movie", "52"))).await.unwrap();
    assert_eq!(outcome(&film), (RequestStatus::Declined, "LibriVox only offers audiobooks"));
    for id in ["99999", "  "] {
        let unknown = server.within(lv.request(&cfg, audiobook(id))).await.unwrap();
        assert_eq!(outcome(&unknown), (RequestStatus::Declined, "Not found in LibriVox's catalogue"));
    }
    server.fail_store(Some("disk full"));
    assert!(server.within(lv.request(&cfg, audiobook("52"))).await.is_err());
}

/// A search marks the books saved; a store that fails fails it, never
/// "none saved".
#[tokio::test]
async fn a_search_marks_whats_saved_and_a_failing_store_fails_it() {
    let (_up, cfg) = librivox(Some(ZIP)).await;
    let up = Upstream::start(|_| {
        Answer::json(json!({ "books": [{ "id": "52", "title": "Pride and Prejudice", "authors": [] }] }))
    })
    .await;
    let found = Config { url: up.url().into(), ..cfg.clone() };
    let server = FakeServer::start().await;
    downloader(&server, || queued(json!({ "id": "dl-7" })));
    let lv = LibriVox::default();
    let marked = server.within(lv.search(&found, palantarr_sdk::SearchQuery::new("Pride"))).await.unwrap();
    assert_eq!(marked.iter().map(|r| r.in_library).collect::<Vec<_>>(), [false]);

    server.within(lv.request(&cfg, audiobook("52"))).await.unwrap();
    let marked = server.within(lv.search(&found, palantarr_sdk::SearchQuery::new("Pride"))).await.unwrap();
    assert_eq!(marked.iter().map(|r| r.in_library).collect::<Vec<_>>(), [true]);

    server.fail_store(Some("the disk is full"));
    assert!(server.within(lv.search(&found, palantarr_sdk::SearchQuery::new("Pride"))).await.is_err());
}
