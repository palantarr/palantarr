//! What a device keeps offline, copied into a folder on it, and the user's
//! own files the same on two devices, by the `device-sync` component in each
//! device's own plugin host. Real servers. Needs `--features plugin-host`.

#![cfg(feature = "plugin-host")]
#![allow(clippy::unwrap_used)]

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Item, LibraryQuery, Manifest, MediaAsset, MediaType, OfferedCapability,
    runtime::{AssetBytes, Plugin, PluginError},
    service,
    testing::TempDir,
};
use palantarr_server::{
    api::{AppState, plugin_router, router},
    follow::{self, Follow},
    offline,
    plugin_host::{HostConfig, PluginHost},
    registry::Registry,
};
use palantarr_stack_tests::{
    Server,
    components::{self, file_url},
    spawn,
};
use palantarr_store::Store;
use reqwest::Client;
use serde_json::{Value, json};

/// Has one film of one file: its bytes, and which version they are.
#[derive(Clone)]
struct Shelf(Arc<Mutex<(Vec<u8>, String)>>);

impl Shelf {
    fn film() -> Item {
        let (id, media_type, title) = ("1".into(), "film".into(), "Kept Film".into());
        Item { id, media_type, title, available: true, ..Default::default() }
    }

    fn now(&self, bytes: &[u8], version: &str) {
        *self.0.lock().unwrap() = (bytes.to_vec(), version.into());
    }
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("film", "Films")],
            offers: [service::LIBRARY, service::LOOKUP, service::ASSETS]
                .map(|service| OfferedCapability { cache_secs: Some(0), ..OfferedCapability::new(service) })
                .into(),
            ..Manifest::new("shelf", "Shelf", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Shelf::film()])
    }

    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok((id == "1").then(Shelf::film))
    }

    async fn assets(&self, _: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        let (bytes, version) = self.0.lock().unwrap().clone();
        let named = MediaAsset::new("file", AssetRole::Primary, "film.mkv", "video/x-matroska");
        let asset = MediaAsset { size_bytes: Some(bytes.len() as u64), version: Some(version), ..named };
        Ok(AssetsResponse { assets: vec![asset] })
    }

    async fn asset(&self, _: &str, _: Option<&str>) -> Result<AssetBytes, PluginError> {
        Ok(AssetBytes::new("video/x-matroska", self.0.lock().unwrap().0.clone()))
    }
}

/// A device following a server, `device-sync` in its plugin host.
struct Device {
    url: String,
    state: AppState,
}

impl Device {
    async fn following(server: &str, data: &Path) -> Device {
        let plugins = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server_plugin_url = Some(format!("http://{}", plugins.local_addr().unwrap()));
        let (store, registry) = (Store::in_memory().await.unwrap(), Registry::new());
        let cfg = HostConfig { enabled: true, server_plugin_url, ..Default::default() };
        let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
        let kept = Follow::new(server, "default").keeping_in(data, offline::ART_CACHE_DEFAULT).unwrap();
        let state = AppState::new(registry, store, None, false).following(kept).with_host(host);
        let plugin_api = plugin_router(state.clone());
        tokio::spawn(async move { axum::serve(plugins, plugin_api).await.unwrap() });
        let device = Device { url: spawn(router(state.clone())).await, state };
        device.follows().await;
        device
    }

    /// Follows its server once, as it does by itself.
    async fn follows(&self) {
        assert_eq!(follow::pass(&self.state).await.error, None);
    }

    /// Has `device-sync`, its setting `list` one `entry`.
    async fn with_plugin(&self, list: &str, entry: Value) {
        let wasm = components::path(&components::build(&["device-sync"]).unwrap(), "device-sync");
        let install = json!({ "id": "device-sync", "wasm": file_url(&wasm) });
        self.send(reqwest::Method::POST, "host/install", install).await;
        // Off until a folder is set.
        let (status, _) = self.synced("sync").await;
        assert_eq!((&status["folders"], &status["shared"]), (&json!([]), &json!([])));
        let set = json!({ "values": { list: [entry] } });
        self.send(reqwest::Method::PUT, "plugins/device-sync/settings", set).await;
    }

    /// The plugin's pass over the user's own files, and what waits.
    async fn shares(&self) -> Value {
        let status = self.synced("sync").await.0;
        assert_eq!((&status["error"], &status["shared"][0]["error"]), (&Value::Null, &Value::Null), "{status}");
        status["shared"][0]["waiting"].clone()
    }

    /// How many changes its server's still to have, by plugin.
    async fn waiting_to_go(&self) -> Value {
        self.send(reqwest::Method::GET, "sync/status", Value::Null).await["pending_by_plugin"].clone()
    }

    async fn send(&self, method: reqwest::Method, path: &str, body: Value) -> Value {
        let r = Client::new().request(method, format!("{}/api/v1/{path}", self.url)).json(&body).send().await.unwrap();
        let (status, text) = (r.status(), r.text().await.unwrap());
        assert!(status.is_success(), "{path}: {status} {text}");
        serde_json::from_str(&text).unwrap_or_default()
    }

    async fn post(&self, path: &str) -> Value {
        self.send(reqwest::Method::POST, path, json!({})).await
    }

    /// Keeps the film as its server has it now: `bytes`.
    async fn keep(&self, bytes: &[u8]) {
        self.send(reqwest::Method::PUT, "kept/shelf/film/1", json!({})).await;
        for _ in 0..1200 {
            let r = reqwest::get(format!("{}/api/v1/downloads/shelf/film/1/file/file", self.url)).await.unwrap();
            if r.status().is_success() && r.bytes().await.unwrap() == bytes {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("not kept in time");
    }

    /// Calls the plugin until there's no more to do: how it stands, and
    /// how many calls that took.
    async fn synced(&self, first: &str) -> (Value, usize) {
        let mut status = self.post(&format!("plugins/device-sync/app/{first}")).await;
        for calls in 1..200 {
            if status["more"] != true {
                return (status, calls);
            }
            status = self.post("plugins/device-sync/app/sync").await;
        }
        panic!("never done: {status}");
    }
}

#[tokio::test]
async fn a_hosted_plugin_keeps_a_folder_in_step_with_what_the_device_keeps() {
    let (data, out) = (TempDir::new("device-sync-data"), TempDir::new("device-sync-out"));
    // Built first: nothing else is done in time beside it.
    components::build(&["device-sync"]).unwrap();
    let first: Vec<u8> = (0..40_000_000u32).map(|n| (n % 251) as u8).collect();
    let shelf = Shelf(Arc::new(Mutex::new((first.clone(), "v1".into()))));
    let there = Server::start(None, false).await;
    assert!(there.register(shelf.clone(), None).await.status().is_success());
    let here = Device::following(&there.ui, data.path()).await;
    here.keep(&first).await;

    here.with_plugin("folders", json!({ "mediaType": "film", "folder": out.path().to_string_lossy() })).await;
    // Nothing read until approved.
    let (status, _) = here.synced("sync").await;
    assert!(status["error"].as_str().unwrap().contains(service::KEPT_FILES), "{status}");
    here.send(
        reqwest::Method::PUT,
        &format!("broker/grants/device-sync/{}", service::KEPT_FILES),
        json!({ "approved": true }),
    )
    .await;

    // Several parts long.
    let placed = out.path().join("Kept Film").join("film.mkv");
    let (status, _) = here.synced("retry").await;
    assert_eq!((&status["folders"][0]["placed"], &status["error"]), (&json!(1), &Value::Null), "{status}");
    assert!(std::fs::read(&placed).unwrap() == first);

    // A new version, by the job.
    shelf.now(b"another cut", "v2");
    here.keep(b"another cut").await;
    let run = here.post("jobs/device-sync/sync/run").await;
    assert_eq!((&run["ok"], &run["message"]), (&json!(true), &json!("1 files placed, 0 waiting")), "{run}");
    assert_eq!(std::fs::read(&placed).unwrap(), b"another cut");
    let recycled = out.path().join(".palantarr-recycled").join("Kept Film").join("film.mkv");
    assert!(std::fs::read(recycled).unwrap() == first);
    let status = here.synced("sync").await.0;
    assert_eq!(status["folders"][0]["recycled_bytes"], first.len(), "{status}");

    // No longer kept: gone, unchanged as it was.
    here.send(reqwest::Method::DELETE, "kept/shelf/film/1", json!({})).await;
    here.synced("sync").await;
    assert!(!placed.parent().unwrap().exists());
}

#[tokio::test]
async fn a_save_made_on_one_device_is_on_the_other() {
    let there = Server::start(None, false).await;
    let kept = [TempDir::new("shared-data-a"), TempDir::new("shared-data-b")];
    let out = [TempDir::new("shared-a"), TempDir::new("shared-b")];
    let folder = |n: usize| json!({ "name": "Saves", "folder": out[n].path().to_string_lossy() });
    let (one, two) =
        tokio::join!(Device::following(&there.ui, kept[0].path()), Device::following(&there.ui, kept[1].path()));
    one.with_plugin("shared", folder(0)).await;
    two.with_plugin("shared", folder(1)).await;
    let slot = |n: usize| out[n].path().join("game").join("slot.sav");
    let read = |n: usize| std::fs::read(slot(n)).unwrap();

    // Several parts long, and past what a document may hold.
    let first: Vec<u8> = (0..20_000_000u32).map(|n| (n % 251) as u8).collect();
    std::fs::create_dir(slot(0).parent().unwrap()).unwrap();
    std::fs::write(slot(0), &first).unwrap();
    assert_eq!(one.shares().await, json!([]));
    // What the page says of it until it's there.
    assert_eq!(one.waiting_to_go().await, json!({ "device-sync": 1 }));
    one.follows().await;
    assert_eq!(one.waiting_to_go().await, Value::Null);
    two.follows().await;
    assert_eq!(two.shares().await, json!([]));
    assert!(read(1) == first);

    // And back.
    std::fs::write(slot(1), "played on").unwrap();
    two.shares().await;
    two.follows().await;
    one.follows().await;
    one.shares().await;
    assert_eq!(read(0), b"played on");

    // Both played on while neither saw the other: each keeps its own.
    std::fs::write(slot(0), "one's").unwrap();
    std::fs::write(slot(1), "two's").unwrap();
    one.shares().await;
    two.shares().await;
    for device in [&one, &two, &one] {
        device.follows().await;
    }
    let (at_one, at_two) = (one.shares().await, two.shares().await);
    assert_eq!((read(0), read(1)), (b"one's".to_vec(), b"two's".to_vec()));
    for waiting in [&at_one, &at_two] {
        assert_eq!(waiting[0]["path"], "game/slot.sav", "{waiting}");
        assert_eq!(waiting[0]["offers"].as_array().unwrap().len(), 2, "{waiting}");
    }

    // Chosen on one, it's so on both.
    let choose = json!({ "name": "Saves", "path": "game/slot.sav", "keep": "this" });
    two.send(reqwest::Method::POST, "plugins/device-sync/app/choose", choose).await;
    assert_eq!(two.shares().await, json!([]));
    two.follows().await;
    one.follows().await;
    assert_eq!(one.shares().await, json!([]));
    assert_eq!((read(0), read(1)), (b"two's".to_vec(), b"two's".to_vec()));
    let recycled = |n: usize| out[n].path().join(".palantarr-recycled");
    // Beside the first, replaced before.
    assert_eq!(std::fs::read(recycled(0).join("game").join("slot.1.sav")).unwrap(), b"one's");
}
