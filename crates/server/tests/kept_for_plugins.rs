//! What a device keeps offline, read by a plugin on it: only with its need
//! approved, and only for a user who may download media. Two real servers.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::Path;

use async_trait::async_trait;
use common::{
    Server,
    followed::{FILM, Film, Followed, Vault, device, device_of_one_who_may, keep},
};
use palantarr_sdk::{
    AppRequest, KeptOffline, Manifest, NeededCapability,
    runtime::{self, Expect, Host, HostError, Plugin, PluginError, Served},
    service::KEPT_FILES,
    testing::TempDir,
};
use palantarr_server::{api::AppState, follow};
use serde_json::{Value, json};

/// Reads what's kept: for whoever calls it, whom it then keeps something for.
struct Reader(Vec<String>);

#[async_trait]
impl Plugin for Reader {
    fn manifest(&self) -> Manifest {
        let need = NeededCapability { media_types: self.0.clone(), ..NeededCapability::new(KEPT_FILES) };
        Manifest { needs: vec![need], ..Manifest::new("reader", "Reader", "1") }
    }

    async fn app(&self, _: AppRequest) -> Result<Value, PluginError> {
        let host = runtime::host().unwrap();
        let _ = host.user_store().put("for", "me", &json!({}), Expect::Any).await?;
        Ok(json!(host.kept_offline(None, None).await?))
    }
}

struct Device {
    ui: String,
    reader: Served,
}

impl Device {
    /// `state`'s device with a reader on it, of these media types.
    async fn with(state: &AppState, media_types: &[&str]) -> Device {
        let server = Server::serve(state.clone()).await;
        let types = media_types.iter().map(|t| (*t).to_owned()).collect();
        let reader = runtime::bind().await.unwrap().serve(Reader(types), &server.plugins, None);
        reader.host.register().await.unwrap();
        Device { ui: server.ui, reader }
    }

    fn host(&self) -> &Host {
        &self.reader.host
    }

    async fn approve(&self) {
        Server { ui: self.ui.clone(), plugins: String::new() }.approve("reader", KEPT_FILES).await;
    }

    /// What it reads as the user calling it.
    async fn read(&self) -> (u16, Value) {
        let r = reqwest::get(format!("{}/api/v1/plugins/reader/app/read", self.ui)).await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or_default())
    }
}

/// A device following a server with `vault`, film 1 kept on it.
async fn keeping(vault: Vault, dir: &Path) -> (Followed, String, AppState) {
    let followed = Followed::with(vault).await;
    let (ui, state) = device(&followed.ui, dir).await;
    assert_eq!(follow::pass(&state).await.error, None);
    keep(&ui, "1").await;
    (followed, ui, state)
}

fn refused(e: &HostError, permission: &str) -> bool {
    matches!(e, HostError::PermissionDenied { permission: p, .. } if p == permission)
}

#[tokio::test]
async fn an_unapproved_plugin_reads_no_kept_file() {
    let tmp = TempDir::new("kept-unapproved");
    let (_followed, _ui, state) = keeping(Vault::default(), tmp.path()).await;
    let device = Device::with(&state, &[]).await;

    let (status, body) = device.read().await;
    assert_ne!(status, 200, "for the user, by their grant: {body}");
    let listed = device.host().kept_offline(Some("default"), None).await.unwrap_err();
    assert!(refused(&listed, KEPT_FILES), "{listed}");
    let item = palantarr_sdk::OfflineItem {
        plugin: "vault".into(),
        media_type: "film".into(),
        item_id: "1".into(),
        ..Default::default()
    };
    let file = device.host().kept_file(Some("default"), &item, "file:1", 0, 4).await.unwrap_err();
    assert!(refused(&file, KEPT_FILES), "{file}");

    device.approve().await;
    let (status, body) = device.read().await;
    assert_eq!((status, body["items"][0]["title"].as_str()), (200, Some("Kept Film")), "{body}");
    assert_eq!(device.host().kept_file(Some("default"), &item, "file:1", 0, 4).await.unwrap(), &FILM[..4]);
}

#[tokio::test]
async fn a_kept_item_is_read_with_its_files_sizes_and_versions_a_part_at_a_time() {
    let tmp = TempDir::new("kept-read");
    let vault = Vault::default();
    vault.replace("1", FILM, "v7");
    let (_followed, _ui, state) = keeping(vault, tmp.path()).await;
    let device = Device::with(&state, &[]).await;
    device.approve().await;
    // On its own account it acts for no one it keeps nothing for.
    assert!(device.host().kept_offline(Some("default"), None).await.is_err());
    assert_eq!(device.read().await.0, 200);

    let host = device.host();
    let KeptOffline { keeping, items } = host.kept_offline(Some("default"), None).await.unwrap();
    assert!(keeping && items.len() == 1, "{items:?}");
    let item = &items[0];
    assert_eq!((item.plugin.as_str(), item.media_type.as_str(), item.item_id.as_str()), ("vault", "film", "1"));
    assert!(item.ready);
    assert_eq!(item.fields.get(palantarr_sdk::TAG), Some(&serde_json::json!([])), "its fields as they are there");
    let file = &item.files[0];
    assert_eq!((file.size_bytes, file.version.as_deref()), (Some(FILM.len() as u64), Some("v7")));

    let part = async |from, len| host.kept_file(Some("default"), item, &file.id, from, len).await;
    let mut whole = part(0, 10).await.unwrap();
    whole.extend(part(10, 1000).await.unwrap());
    assert_eq!(whole, FILM);
    assert!(part(FILM.len() as u64, 10).await.is_err(), "past its end");
    assert_eq!(part(0, 0).await.unwrap(), b"");
    assert!(host.kept_file(Some("someone"), item, &file.id, 0, 4).await.is_err(), "no user it keeps for");

    assert_eq!(host.kept_offline(Some("default"), Some("book")).await.unwrap().items, []);
}

#[tokio::test]
async fn a_file_read_in_parts_is_audited_once() {
    let logs = palantarr_sdk::testing::Logs::capture();
    let tmp = TempDir::new("kept-audit");
    let (_followed, _ui, state) = keeping(Vault::default(), tmp.path()).await;
    let device = Device::with(&state, &[]).await;
    device.approve().await;
    device.read().await;
    let host = device.host();
    let item = &host.kept_offline(Some("default"), None).await.unwrap().items[0];
    let entries = || logs.text().lines().filter(|l| l.contains("media.download") && l.contains("by=reader")).count();
    let part = async |from| host.kept_file(Some("default"), item, &item.files[0].id, from, 2).await.unwrap();
    part(2).await;
    assert_eq!(entries(), 1, "one that never reads the first byte is no way round it: {}", logs.text());
    part(4).await;
    assert_eq!(entries(), 1);
    part(0).await;
    part(2).await;
    part(4).await;
    assert_eq!(entries(), 2, "read again from the start");
}

#[tokio::test]
async fn one_who_may_only_keep_has_nothing_placed() {
    for (permission, may) in [("keep_offline", false), ("download_media", true)] {
        let tmp = TempDir::new("kept-may");
        let (ui, state) = device_of_one_who_may(permission, tmp.path()).await;
        if !may {
            keep(&ui, "1").await;
        }
        let device = Device::with(&state, &[]).await;
        device.approve().await;
        let (status, body) = device.read().await;
        assert_eq!(status == 200, may, "{permission}: {status} {body}");
        let listed = device.host().kept_offline(Some("default"), None).await;
        assert_eq!(listed.is_err_and(|e| refused(&e, "download_media")), !may, "{permission}");
    }
}

#[tokio::test]
async fn a_need_of_one_media_type_reads_no_other() {
    let tmp = TempDir::new("kept-types");
    let (_followed, _ui, state) = keeping(Vault::default(), tmp.path()).await;
    let device = Device::with(&state, &["book"]).await;
    device.approve().await;
    device.read().await;
    let host = device.host();
    assert!(host.kept_offline(Some("default"), None).await.is_err(), "every type");
    assert!(host.kept_offline(Some("default"), Some("film")).await.is_err());
    assert_eq!(host.kept_offline(Some("default"), Some("book")).await.unwrap().items, []);
}

#[tokio::test]
async fn an_item_kept_whose_file_is_gone_is_still_kept_but_not_ready() {
    let tmp = TempDir::new("kept-gone");
    let (_followed, _ui, state) = keeping(Vault::of(vec![Film::new("1", "Kept Film")]), tmp.path()).await;
    let device = Device::with(&state, &[]).await;
    device.approve().await;
    device.read().await;
    let film = film_under(tmp.path());
    std::fs::remove_file(film).unwrap();
    let items = device.host().kept_offline(Some("default"), None).await.unwrap().items;
    assert_eq!(items.iter().map(|i| (i.title.as_str(), i.ready)).collect::<Vec<_>>(), [("Kept Film", false)]);
    let gone = device.host().kept_file(Some("default"), &items[0], "file:1", 0, 4).await.unwrap_err();
    assert!(gone.to_string().contains("404"), "{gone}");
}

/// The kept film's file, somewhere under `dir`.
fn film_under(dir: &Path) -> std::path::PathBuf {
    let mut dirs = vec![dir.to_owned()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                dirs.push(e.path());
            } else if std::fs::read(e.path()).unwrap() == FILM {
                return e.path();
            }
        }
    }
    panic!("not kept anywhere");
}

/// A server that follows none says it keeps nothing, rather than that
/// nothing is kept any more.
#[tokio::test]
async fn a_server_that_follows_none_says_it_keeps_nothing() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state = AppState::new(palantarr_server::registry::Registry::new(), store, None, false);
    let device = Device::with(&state, &[]).await;
    device.approve().await;
    let (status, body) = device.read().await;
    assert_eq!((status, &body["keeping"]), (200, &json!(false)), "{body}");
}
