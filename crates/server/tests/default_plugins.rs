//! A deployment's default plugins (`PALANTARR_DEFAULT_PLUGINS`): each
//! resolved from the registries' index and installed through the active
//! installer, once. One already running is left as it is; one that can't be
//! installed yet stays pending, and the Doctor says why; one an admin
//! removed isn't installed again.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use palantarr_sdk::testing::TempDir;
use palantarr_server::testing::{self as k8s, FakeK8s, spawn_fake_k8s};
use palantarr_server::{api::AppState, defaults::DefaultPlugins, registry::Registry};
use palantarr_store::Store;
use serde_json::Value;

const INDEX: &str = r#"version: 1
plugins:
  - id: shelf
    name: Shelf
    description: Things on a shelf.
    kind: native
    status: tested-deployed
    icon: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>"
    versions:
      - version: 2.0.0
        image: registry.example/shelf:2.0.0
      - version: 1.0.0
        image: registry.example/shelf:1.0.0
  - id: desk
    name: Desk
    description: A desk.
    kind: native
    status: tested-deployed
    icon: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>"
    versions:
      - version: 1.0.0
        image: registry.example/desk:1.0.0
"#;

/// An index file of its own, as a `file://` URL.
fn index(dir: &TempDir) -> String {
    let path = dir.path().join("index.yaml");
    std::fs::write(&path, INDEX).unwrap();
    format!("file:///{}", path.to_string_lossy().replace('\\', "/").trim_start_matches('/'))
}

/// An installer on `fake` that checks no signature: an index lists another
/// machine's images, and none of these is signed.
async fn on_kubernetes(fake: &FakeK8s) -> AppState {
    let api_url = spawn_fake_k8s(fake.clone()).await;
    let (registry, store) = (Registry::new(), Store::in_memory().await.unwrap());
    let unchecked = palantarr_server::signing::SignaturePolicy::Disabled;
    let k8s = k8s::installer_checking(api_url, registry.clone(), store.clone(), unchecked);
    AppState::new(registry, store, None, true).with_k8s_installer(Some(k8s))
}

fn image_of(fake: &FakeK8s, id: &str) -> Option<String> {
    let d = fake.get("deployments", &format!("palantarr-plugin-{id}"))?;
    d["spec"]["template"]["spec"]["containers"][0]["image"].as_str().map(str::to_owned)
}

async fn doctor_check(s: &AppState) -> Value {
    let doctor = palantarr_server::doctor::doctor(s, palantarr_server::doctor::Addresses::Shown)
        .await
        .report(String::new())
        .await;
    let doctor = serde_json::to_value(doctor).unwrap();
    doctor["checks"].as_array().unwrap().iter().find(|c| c["id"] == "default-plugins").cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn each_default_is_installed_once_from_the_index() {
    let fake = FakeK8s::default();
    let s = on_kubernetes(&fake).await;
    let tmp = TempDir::new("defaults-once");
    let defaults = DefaultPlugins::new(vec!["shelf".into(), "desk@1.0.0".into()], vec![index(&tmp)]);

    assert_eq!(defaults.install_pending(&s).await, vec![]);
    assert_eq!(image_of(&fake, "shelf").as_deref(), Some("registry.example/shelf:2.0.0"));
    assert_eq!(image_of(&fake, "desk").as_deref(), Some("registry.example/desk:1.0.0"));
    assert_eq!(doctor_check(&s).await["ok"], true);

    // An admin removes one: the next start leaves it removed.
    s.installer.uninstall("shelf").await.unwrap();
    assert_eq!(defaults.install_pending(&s).await, vec![]);
    assert_eq!(image_of(&fake, "shelf"), None);
}

#[tokio::test]
async fn one_that_cant_be_installed_yet_stays_pending_and_the_doctor_says_why() {
    let fake = FakeK8s::default();
    let s = on_kubernetes(&fake).await;
    let tmp = TempDir::new("defaults-pending");
    let defaults = DefaultPlugins::new(vec!["nowhere".into(), "shelf".into()], vec![index(&tmp)]);

    let pending = defaults.install_pending(&s).await;
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0].0, "nowhere");
    assert!(pending[0].1.contains("no registry lists it"), "{pending:?}");
    assert!(image_of(&fake, "shelf").is_some());
    let check = doctor_check(&s).await;
    assert_eq!(check["ok"], false);
    assert!(check["message"].as_str().unwrap().contains("nowhere"), "{check}");

    // Still pending next time; what was installed isn't asked again.
    fake.clear();
    assert_eq!(defaults.install_pending(&s).await.len(), 1);
    assert_eq!(image_of(&fake, "shelf"), None);
}

/// A device set to keep a copy of a server asks for none: what it still
/// waited for as its own server isn't said to be missing.
#[tokio::test]
async fn with_no_defaults_any_more_none_is_pending() {
    let s = on_kubernetes(&FakeK8s::default()).await;
    let tmp = TempDir::new("defaults-none-left");
    let before = DefaultPlugins::new(vec!["nowhere".into()], vec![index(&tmp)]);
    assert_eq!(before.install_pending(&s).await.len(), 1);
    DefaultPlugins::default().spawn(s.clone());
    let said = palantarr_sdk::testing::eventually(|| doctor_check(&s), |said| said["ok"] != false).await;
    assert_ne!(said["ok"], false, "still said to be missing: {said}");
}

#[tokio::test]
async fn a_default_already_running_is_left_as_it_is() {
    let fake = FakeK8s::default();
    let s = on_kubernetes(&fake).await;
    let ui = common::spawn(palantarr_server::api::router(s.clone())).await;
    let plugins = common::spawn(palantarr_server::api::plugin_router(s.clone())).await;
    let server = common::Server { ui, plugins };
    let desk = palantarr_sdk::Manifest {
        id: "desk".into(),
        name: "Desk".into(),
        version: "0.1.0".into(),
        ..Default::default()
    };
    assert!(server.register(common::Fixed(desk), None).await.status().is_success());

    let tmp = TempDir::new("defaults-running");
    let defaults = DefaultPlugins::new(vec!["desk".into()], vec![index(&tmp)]);
    assert_eq!(defaults.install_pending(&s).await, vec![]);
    assert_eq!(image_of(&fake, "desk"), None);
}

#[tokio::test]
async fn without_an_installer_nothing_can_be_installed() {
    let s = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, true);
    let tmp = TempDir::new("defaults-none");
    let defaults = DefaultPlugins::new(vec!["shelf".into()], vec![index(&tmp)]);
    let pending = defaults.install_pending(&s).await;
    assert_eq!(pending.len(), 1);
    assert!(pending[0].1.contains("no plugin installer"), "{pending:?}");
}
