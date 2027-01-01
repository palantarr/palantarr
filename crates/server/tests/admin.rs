//! `palantarr-server check`: what it says about a data directory before a
//! server is started on it.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_sdk::testing::TempDir;
use palantarr_server::{admin, secrets::Sealer};
use palantarr_store::{Store, plugin_settings::SettingChange};

const KEY_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const KEY_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn dir(name: &str) -> TempDir {
    TempDir::new(&format!("admin-{name}"))
}

/// Data holding one secret, sealed under `key`.
async fn with_secret(dir: &std::path::Path, key: &str) {
    let store = Store::open(dir).await.unwrap();
    let sealed = Sealer::from_key(key).unwrap().seal("acme/apiKey", "hunter2");
    store
        .change_plugin_settings("acme", &[SettingChange::Set { id: "apiKey", value: sealed, secret: true }])
        .await
        .unwrap();
    store.close().await;
}

async fn check(dir: &std::path::Path, key: Option<&str>) -> Result<(), String> {
    admin::run(&["check".into()], Some(dir), Ok(key.map(str::to_owned))).await.expect("check is a command")
}

#[tokio::test]
async fn check_passes_when_the_key_opens_the_stored_secrets() {
    let d_dir = dir("ok");
    let d = d_dir.path();
    with_secret(d, KEY_A).await;
    check(d, Some(KEY_A)).await.unwrap();
    let _ = std::fs::remove_dir_all(d);
}

#[tokio::test]
async fn check_fails_when_the_key_given_opens_none_of_them() {
    let d_dir = dir("wrong-key");
    let d = d_dir.path();
    with_secret(d, KEY_A).await;
    let e = check(d, Some(KEY_B)).await.unwrap_err();
    assert!(e.contains("1 stored secret"), "{e}");
    assert!(!e.contains("  "), "one sentence, not a broken line: {e}");
    let e = check(d, None).await.unwrap_err();
    assert!(e.contains("PALANTARR_SECRET_KEY"), "no key at all: {e}");
    let _ = std::fs::remove_dir_all(d);
}
