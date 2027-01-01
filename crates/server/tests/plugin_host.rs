//! A lean build (without the `plugin-host` feature) refuses the in-process
//! WebAssembly plugin host, at startup and through the API. The host with
//! real components is tested in `tests/stack` (`wasm_host`).

#![cfg(not(feature = "plugin-host"))]

mod common;

use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus};
use palantarr_server::{
    api::{AppState, router},
    plugin_host::{HostConfig, check_startup},
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::StatusCode;
use serde_json::Value;

#[tokio::test]
async fn lean_build_refuses_plugin_host_at_startup_and_api() {
    use palantarr_server::plugin_host::LEAN_BUILD_ERROR;

    let cfg = HostConfig { enabled: true, ..Default::default() };
    let err = check_startup(&cfg).unwrap_err();
    assert!(err.contains("palantarr-server-wasm"), "unexpected error: {err}");

    let cfg_decl = HostConfig { declarative: vec!["demo-books".into()], ..Default::default() };
    assert_eq!(check_startup(&cfg_decl).unwrap_err(), LEAN_BUILD_ERROR);

    let store = Store::in_memory().await.unwrap();
    let base = common::spawn(router(AppState::new(Registry::new(), store, None, false))).await;
    let http = reqwest::Client::new();

    let resp = http.get(format!("{base}/api/v1/host")).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let status: HostStatus = resp.json().await.unwrap();
    assert!(!status.enabled);
    assert_eq!(status.mode, HostMode::Disabled);

    let req = HostInstallRequest::wasm("x", "file:///tmp/x.wasm");
    let resp = http.post(format!("{base}/api/v1/host/install")).json(&req).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_IMPLEMENTED);
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].as_str().unwrap().contains("palantarr-server-wasm"));
}
