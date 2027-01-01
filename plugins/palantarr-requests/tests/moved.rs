//! A request's status may move on while it's being sent (a status check
//! finds it downloading already): the send is still recorded, over the
//! newer status, not refused.

mod common;

#[tokio::test]
async fn a_request_that_moved_on_while_sent_is_recorded() {
    let mock = common::start(&[("moved", common::waiting("moved"))], i64::MAX).await;

    let r = mock.approve("moved").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let shown: serde_json::Value = r.json().unwrap();
    assert_eq!(shown["status"], "downloading", "the newer status stands: {shown}");
    assert_eq!(shown["decided_by"], "ada@example.com", "{shown}");

    mock.served.stop();
}
