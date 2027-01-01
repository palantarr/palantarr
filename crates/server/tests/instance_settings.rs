//! An instance setting that can't be read, or isn't what it should be, is
//! an error said where it's read: never a default that re-enables what an
//! admin switched off, or that a save then writes over what they kept.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    runtime::{Plugin, PluginError},
    service,
};
use palantarr_server::{api::AppState, defaults::DefaultPlugins, registry::Registry};
use palantarr_store::Store;
use serde_json::{Value, json};

/// A library of one thing named after itself.
struct Shelf(&'static str);

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.0.into(),
            name: self.0.into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item { id: "1".into(), media_type: "thing".into(), title: self.0.into(), ..Default::default() }])
    }
}

/// A server on `store`, without login (everyone is the admin).
async fn serve(store: &Store) -> common::Server {
    common::Server::serve(AppState::new(Registry::new(), store.clone(), None, false)).await
}

async fn send(req: reqwest::RequestBuilder) -> (u16, Value) {
    let r = req.send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_provider_order_that_isnt_one_switches_nothing_back_on() {
    let store = Store::in_memory().await.unwrap();
    let s = serve(&store).await;
    for id in ["quick", "slow"] {
        assert!(s.register(Shelf(id), None).await.status().is_success());
    }
    let http = reqwest::Client::new();
    let kept = json!({ "plugin": "slow", "enabled": false });
    store.put_instance_setting("providers:library", &kept).await.unwrap();

    let (status, _) = send(http.get(format!("{}/api/v1/providers/library", s.ui))).await;
    assert_eq!(status, 500, "the order can't be shown");
    let (status, lib) = send(http.get(format!("{}/api/v1/library/page", s.ui))).await;
    assert_eq!(status, 200, "{lib}");
    assert_eq!(lib["rows"], json!([]), "no provider asked while the admin's switches can't be read: {lib}");
    let failed: Vec<&str> = lib["failures"].as_array().unwrap().iter().filter_map(|f| f["plugin"].as_str()).collect();
    assert_eq!(failed, ["quick", "slow"], "{lib}");
    assert_eq!(store.instance_setting_as::<Value>("providers:library").await.unwrap(), Some(kept));
}

#[tokio::test]
async fn frontends_that_arent_what_they_should_be_are_never_written_over() {
    let store = Store::in_memory().await.unwrap();
    let s = serve(&store).await;
    let kept = json!({ "frontends": "not a list" });
    store.put_instance_setting("custom_frontends", &kept).await.unwrap();
    let made = json!({ "slug": "desk", "name": "Desk" });
    let (status, _) = send(reqwest::Client::new().post(format!("{}/api/v1/frontends", s.ui)).json(&made)).await;
    assert_eq!(status, 500);
    assert_eq!(store.instance_setting_as::<Value>("custom_frontends").await.unwrap(), Some(kept));
}

#[tokio::test]
async fn branding_that_isnt_what_it_should_be_is_never_written_over() {
    let store = Store::in_memory().await.unwrap();
    let s = serve(&store).await;
    let kept = json!({ "app_name": 5 });
    store.put_instance_setting("branding", &kept).await.unwrap();
    let http = reqwest::Client::new();
    let (status, _) = send(http.put(format!("{}/api/v1/branding", s.ui)).json(&json!({ "default_theme": "x" }))).await;
    assert_eq!(status, 500);
    assert_eq!(send(http.get(format!("{}/api/v1/branding", s.ui))).await.0, 500);
    assert_eq!(store.instance_setting_as::<Value>("branding").await.unwrap(), Some(kept));
}

#[tokio::test]
async fn a_record_of_defaults_that_cant_be_read_installs_nothing_again() {
    let store = Store::in_memory().await.unwrap();
    let s = AppState::new(Registry::new(), store.clone(), None, true);
    let kept = json!({ "installed": "shelf" });
    store.put_instance_setting(palantarr_server::defaults::KEY, &kept).await.unwrap();
    let pending = DefaultPlugins::new(vec!["shelf".into()], vec![]).install_pending(&s).await;
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(pending[0].1.contains("can't be read"), "{pending:?}");
    assert_eq!(store.instance_setting_as::<Value>(palantarr_server::defaults::KEY).await.unwrap(), Some(kept));

    let doctor = palantarr_server::doctor::doctor(&s, palantarr_server::doctor::Addresses::Shown)
        .await
        .report(String::new())
        .await;
    let doctor = serde_json::to_value(doctor).unwrap();
    let check = doctor["checks"].as_array().unwrap().iter().find(|c| c["id"] == "default-plugins").unwrap();
    assert_eq!(check["ok"], false, "{check}");
    assert!(check["message"].as_str().unwrap().contains("can't be read"), "{check}");
}
