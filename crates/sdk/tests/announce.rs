#![cfg(feature = "testing")]

//! A removal is answered and announced the same way by every provider.

use palantarr_sdk::{MediaRemoveRequest, TitleRemoved, announce, events::MEDIA_REMOVED, testing::FakeServer};
use serde_json::json;

#[tokio::test]
async fn a_removal_is_answered_and_announced() {
    let server = FakeServer::start().await;
    let req = MediaRemoveRequest {
        media_type: "film".into(),
        item_id: " 7 ".into(),
        delete_files: true,
        reason: Some("bad copy".into()),
        ..Default::default()
    };
    let answer = server.within(announce::removed(&req, "film", "7", "Hollow of the Waking Tide", "Upstream")).await;
    assert_eq!(
        answer,
        TitleRemoved {
            item_id: "7".into(),
            title: "Hollow of the Waking Tide".into(),
            deleted_files: true,
            message: Some("Removed Hollow of the Waking Tide from Upstream".into()),
            ..Default::default()
        }
    );
    let events = server.events();
    assert_eq!(
        (events[0].kind.as_str(), events[0].media_type.as_deref(), events[0].item_id.as_deref()),
        (MEDIA_REMOVED, Some("film"), Some("7"))
    );
    assert_eq!(
        events[0].payload,
        json!({ "title": "Hollow of the Waking Tide", "delete_files": true, "reason": "bad copy" })
    );
}

#[tokio::test]
async fn the_title_asked_for_names_it() {
    let server = FakeServer::start().await;
    let req = MediaRemoveRequest { title: Some("As asked".into()), ..Default::default() };
    let answer = server.within(announce::removed(&req, "film", "7", "As stored", "Upstream")).await;
    assert_eq!(
        (answer.title.as_str(), answer.message.as_deref()),
        ("As asked", Some("Removed As stored from Upstream"))
    );
    assert_eq!(server.events()[0].payload["title"], "As asked");
}

#[tokio::test]
async fn without_a_host_it_still_answers() {
    let req = MediaRemoveRequest::default();
    assert_eq!(announce::removed(&req, "film", "7", "A film", "Upstream").await.item_id, "7");
}
