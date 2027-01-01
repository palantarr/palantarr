//! A write the plugin can't make is an error, not a success: approving a
//! request that was sent but couldn't be recorded says so, and so does a
//! refused one that couldn't be put back.

mod common;

#[tokio::test]
async fn a_write_that_fails_is_reported() {
    // A document's second write fails.
    let mock =
        common::start(&[("recorded", common::waiting("sent")), ("restored", common::waiting("refused"))], 2).await;

    // Sent, then not recorded.
    let r = mock.approve("recorded").await;
    assert_eq!(r.status(), 502);
    let said = r.text();
    assert!(said.contains("sent, but not recorded") && said.contains("the disk is full"), "{said}");

    // Refused, then not put back: both are said.
    let r = mock.approve("restored").await;
    assert_eq!(r.status(), 502);
    let said = r.text();
    assert!(said.contains("the shelf is closed") && said.contains("not put back"), "{said}");

    mock.served.stop();
}
