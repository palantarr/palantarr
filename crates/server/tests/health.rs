//! `/healthz` is what the probes ask: it says the server can reach its
//! store, not just that the process answers.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use palantarr_server::{api, registry::Registry};

async fn state() -> api::AppState {
    api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
}

#[tokio::test]
async fn healthz_fails_when_the_store_does_not_answer() {
    let state = state().await;
    let store = state.store.clone();
    let ui = common::spawn(api::router(state.clone())).await;
    let plugins = common::spawn(api::plugin_router(state)).await;

    for base in [&ui, &plugins] {
        let r = reqwest::get(format!("{base}/healthz")).await.unwrap();
        assert_eq!(r.status(), 200, "{base}");
    }

    store.close().await;

    for base in [&ui, &plugins] {
        let r = reqwest::get(format!("{base}/healthz")).await.unwrap();
        assert_eq!(r.status(), 503, "{base}");
    }
}

#[tokio::test]
async fn the_healthcheck_command_reports_what_healthz_says() {
    let state = state().await;
    let store = state.store.clone();
    let ui = common::spawn(api::router(state)).await;

    assert!(palantarr_server::healthcheck(&format!("{ui}/healthz")).await);
    store.close().await;
    assert!(!palantarr_server::healthcheck(&format!("{ui}/healthz")).await);
    assert!(!palantarr_server::healthcheck("http://127.0.0.1:9/healthz").await, "nothing listening");
}
