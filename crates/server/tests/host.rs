//! DNS rebinding: without login, the UI's API answers only to the names it
//! is published on. A rebound page sends its own name as `Host`; an IP
//! address can't be rebound, so any is accepted, as is `localhost`.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use palantarr_server::{api, registry::Registry};

async fn ui(require_auth: bool, published_on: Option<&str>) -> String {
    let state =
        api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, require_auth)
            .with_login_secret(common::LOGIN_SECRET)
            .with_published_on(published_on);
    common::spawn(api::router(state)).await
}

async fn status(ui: &str, host: &str) -> u16 {
    reqwest::Client::new()
        .get(format!("{ui}/api/v1/me"))
        .header("host", host)
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn without_login_only_the_published_names_and_addresses_are_answered() {
    let ui = ui(false, Some("0.0.0.0, NAS.lan")).await;
    for host in ["127.0.0.1:8080", "localhost", "palantarr.localhost:8080", "[::1]:8080", "192.168.1.5", "nas.lan:8080"]
    {
        assert_eq!(status(&ui, host).await, 200, "{host}");
    }
    for host in ["attacker.example", "attacker.example:8080", "nas.lan.attacker.example", "localhost.attacker.example"]
    {
        assert_eq!(status(&ui, host).await, 421, "{host}");
    }
}

#[tokio::test]
async fn behind_a_login_the_proxy_decides() {
    let ui = ui(true, Some("palantarr.example")).await;
    assert_eq!(status(&ui, "anything.example").await, 200);
}
