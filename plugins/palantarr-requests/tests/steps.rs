//! A request says where it waits: kept, asked of its item's plugin, and
//! what that plugin answered (or why not) and how long it took, each step
//! logged by the request's key.

mod common;

use serde_json::json;

#[tokio::test]
async fn each_step_of_a_request_is_logged_by_its_key() {
    let logs = palantarr_sdk::testing::Logs::capture();
    let mock =
        common::start(&[("sent", common::waiting("sent")), ("closed", common::waiting("closed"))], i64::MAX).await;

    let asked = mock.ask(&json!({"plugin": "shelf", "media_type": "thing", "item_id": "new", "title": "New"})).await;
    assert_eq!(asked.status(), 200, "{}", asked.text());
    assert_eq!(mock.approve("sent").await.status(), 200);
    assert_eq!(mock.approve("closed").await.status(), 502);

    let said = logs.text();
    let line = |has: &[&str]| {
        assert!(said.lines().any(|l| has.iter().all(|h| l.contains(h))), "no line with {has:?} in:\n{said}");
    };
    line(&["request=bo@example.com|shelf|new", "kept: Waiting for approval", "ms="]);
    line(&["request=sent", "asking shelf"]);
    line(&["request=sent", "shelf answered: requested", "ms="]);
    line(&["request=closed", "asking shelf"]);
    line(&["WARN", "request=closed", "shelf didn't take it", "the shelf is closed", "ms="]);

    mock.served.stop();
}
