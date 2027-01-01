//! What the plugin tells others, in the SDK's event types: a request's
//! move, once, to its owner; and a title's arrival, where its plugin
//! doesn't say it.

mod common;

use palantarr_sdk::{
    EmitEvent,
    events::{MEDIA_AVAILABLE, MediaAvailable, REQUEST_UPDATED, RequestUpdated},
};
use serde_json::{Value, json};

#[tokio::test]
async fn an_approval_is_one_request_updated_event() {
    let mock = common::start(&[("asked", common::waiting("sent"))], i64::MAX).await;
    assert_eq!(mock.approve("asked").await.status(), 200);

    let sent = mock.events();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["kind"], REQUEST_UPDATED);
    let heard = serde_json::from_value::<EmitEvent>(sent[0].clone()).unwrap().stamped("1".into(), "requests");
    let u: RequestUpdated = heard.payload_as().expect("a RequestUpdated");
    assert_eq!(
        (u.owner.as_str(), u.status.as_str(), u.previous_status.as_deref(), u.title.as_str()),
        ("bo@example.com", "requested", Some("waiting"), "A thing")
    );
    mock.served.stop();
}

/// `owner`'s request for film `item_id` of `plugin`, on its way.
fn on_its_way(owner: &str, plugin: &str, item_id: &str) -> Value {
    let mut r = common::waiting(item_id);
    r["owner"] = json!(owner);
    r["plugin"] = json!(plugin);
    r["media_type"] = json!("movie");
    r["status"] = json!("approved");
    r
}

#[tokio::test]
async fn a_title_that_arrives_is_said_once_unless_its_plugin_says_it() {
    let asked = [
        ("bo", on_its_way("bo@example.com", "films-a", "1")),
        ("ada", on_its_way("ada@example.com", "films-a", "1")),
        ("own", on_its_way("bo@example.com", "films-b", "2")),
        ("late", on_its_way("bo@example.com", "films-a", "3")),
    ];
    let mock = common::start(&asked, i64::MAX).await;
    let stands = |id: &str, status: &str| json!({ "media_type": "movie", "item_id": id, "status": status });
    let mut says_so = stands("2", "available");
    says_so["announces"] = json!(true);
    mock.refresh(json!([stands("1", "available"), says_so, stands("3", "downloading")])).await;
    for key in ["bo", "ada", "own"] {
        assert_eq!(mock.doc(key)["status"], "available", "{key}");
    }

    let arrived = |events: Vec<Value>| -> Vec<EmitEvent> {
        let all = events.into_iter().map(|e| serde_json::from_value::<EmitEvent>(e).unwrap());
        all.filter(|e| e.kind == MEDIA_AVAILABLE).collect()
    };
    let said = arrived(mock.events());
    assert_eq!(said.len(), 1, "one title for its two requests, and none for the plugin that says its own: {said:?}");
    assert_eq!((said[0].media_type.as_deref(), said[0].item_id.as_deref()), (Some("movie"), Some("1")));
    let title: MediaAvailable = serde_json::from_value(said[0].payload.clone()).unwrap();
    assert_eq!(title, MediaAvailable { title: "A thing".into(), ..Default::default() });

    mock.refresh(json!([stands("3", "available")])).await;
    assert_eq!(arrived(mock.events()).len(), 2, "the next, when it arrives");
    mock.served.stop();
}
