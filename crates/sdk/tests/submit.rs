#![cfg(feature = "testing")]

//! Handing a download to a client is asked and answered the same way by
//! every plugin that does it.

use palantarr_sdk::{BrokerAnswer, BrokerResponse, DownloadSubmitRequest, Failure, downloads, testing::FakeServer};
use serde_json::json;

#[tokio::test]
async fn a_download_goes_to_the_client_for_its_protocol_or_says_why_not() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        assert_eq!(asked.capability, "download.submit");
        assert_eq!(asked.media_type.as_deref(), Some("film"));
        assert_eq!(asked.payload["url"], "https://idx/a.nzb");
        Ok(match asked.tag.as_deref() {
            Some("nzb") => BrokerResponse {
                answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({ "id": "n1" }) }],
                failures: vec![],
            },
            Some("torrent") => BrokerResponse { answers: vec![], failures: vec![Failure::new("t-client", "full")] },
            _ => BrokerResponse::default(),
        })
    });
    let host = server.host();
    let asked = DownloadSubmitRequest {
        url: "https://idx/a.nzb".into(),
        media_type: Some("film".into()),
        ..Default::default()
    };
    let taken = downloads::submit(&host, Some("nzb"), &asked).await;
    assert_eq!(taken, Ok(Some(json!({ "id": "n1" }))));
    assert_eq!(downloads::submit(&host, Some("torrent"), &asked).await, Err("t-client: full".into()));
    assert_eq!(downloads::submit(&host, None, &asked).await, Ok(None));
}
