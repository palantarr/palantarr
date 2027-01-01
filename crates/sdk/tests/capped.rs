#![cfg(feature = "testing")]

//! A whole answer read under a cap: one over it is refused, not held.

use palantarr_sdk::{
    http::Client,
    testing::{Answer, Upstream},
};

#[tokio::test]
async fn an_answer_over_its_cap_is_refused() {
    let big = Upstream::start(|_| Answer::text("text/plain", vec![b'x'; 2000])).await;
    let over = Client::new().get(big.url()).max_bytes(1000).send().await;
    assert!(over.is_err_and(|e| e.to_string().contains("cap")));
    let under = Client::new().get(big.url()).max_bytes(5000).send().await.unwrap();
    assert_eq!(under.text().len(), 2000);
}
