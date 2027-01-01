//! Storage of a user's own as a plugin serves it: opened with its link,
//! then reached by an id alone.
#![cfg(feature = "plugin")]
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use palantarr_sdk::{
    FileBytes, Manifest, OfferedCapability, OwnStorage, Setting, SettingKind, StorageClosed, StorageKind, StorageKinds,
    StorageLink, StorageOpened, StoredFile, StoredFiles,
    plugin::{AssetBytes, AssetStream},
    runtime::{InstancePlugin, Plugin, PluginError, router},
    service,
};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

/// A shelf, whose one key is `right`.
#[derive(Default)]
struct Shelf(Mutex<BTreeMap<String, Vec<u8>>>);

impl Shelf {
    fn known(id: &str) -> Result<(), PluginError> {
        if id == "open" { Ok(()) } else { Err(PluginError::BadRequest("not open".into())) }
    }
}

#[async_trait::async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest { offers: vec![OfferedCapability::new(service::OWN_STORAGE)], ..Manifest::new("shelf", "Shelf", "1") }
    }

    fn own_storage(&self) -> Option<&dyn OwnStorage> {
        Some(self)
    }
}

#[async_trait::async_trait]
impl OwnStorage for Shelf {
    async fn kinds(&self) -> Result<StorageKinds, PluginError> {
        let fields = vec![Setting::new("key", "Key", SettingKind::Secret).required()];
        let kind = StorageKind { id: "shelf".into(), label: "A shelf".into(), description: None, fields };
        Ok(StorageKinds { kinds: vec![kind], not_ready: None })
    }
    async fn open(&self, link: StorageLink) -> Result<StorageOpened, PluginError> {
        match link.text("key") {
            Some("right") => Ok(StorageOpened { id: "open".into() }),
            _ => Err(PluginError::refused("the key isn't right")),
        }
    }
    async fn files(&self, id: &str, under: Option<&str>, depth: Option<u32>) -> Result<StoredFiles, PluginError> {
        Self::known(id)?;
        let shown = |p: &str| {
            under.is_none_or(|u| p.starts_with(&format!("{u}/")))
                && depth.is_none_or(|d| p.split('/').count() <= d as usize)
        };
        let all = self.0.lock().unwrap();
        let files = all.iter().filter(|(p, _)| shown(p));
        Ok(StoredFiles {
            files: files.map(|(p, b)| StoredFile { path: p.clone(), size: b.len() as u64, modified: None }).collect(),
        })
    }
    async fn put(&self, id: &str, path: &str, mut bytes: FileBytes) -> Result<(), PluginError> {
        Self::known(id)?;
        let mut all = vec![];
        while let Some(chunk) = bytes.chunks.recv().await {
            all.extend(chunk.map_err(PluginError::Upstream)?);
        }
        assert_eq!(all.len() as u64, bytes.size);
        self.0.lock().unwrap().insert(path.into(), all);
        Ok(())
    }
    async fn get(&self, id: &str, path: &str) -> Result<AssetStream, PluginError> {
        Self::known(id)?;
        let found = self.0.lock().unwrap().get(path).cloned();
        let bytes = found.ok_or_else(|| PluginError::BadRequest(path.into()))?;
        Ok(AssetStream::whole(AssetBytes::new("application/octet-stream", bytes)))
    }
    async fn remove(&self, id: &str, path: &str) -> Result<(), PluginError> {
        Self::known(id)?;
        self.0.lock().unwrap().retain(|p, _| p != path && !p.starts_with(&format!("{path}/")));
        Ok(())
    }
    async fn close(&self, id: &str) -> Result<StorageClosed, PluginError> {
        Self::known(id)?;
        Ok(StorageClosed { changed: [("key".to_owned(), "righter".to_owned())].into() })
    }
}

async fn asked(req: reqwest::RequestBuilder) -> (StatusCode, Vec<u8>) {
    let r = req.send().await.unwrap();
    (r.status(), r.bytes().await.unwrap().to_vec())
}

#[tokio::test]
async fn it_is_opened_with_its_link_then_reached_by_its_id() {
    // Another id of the plugin's, as an admin may give a copy of it.
    let plugin = InstancePlugin::new(Shelf::default(), Some("second".into()), None);
    let at = format!("{}/v1", palantarr_sdk::testing::serve(router(Arc::new(plugin))).await);
    let http = Client::new();
    let json = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap();

    let (s, kinds) = asked(http.post(format!("{at}/capabilities/own-storage")).json(&json!({}))).await;
    assert_eq!((s, &json(&kinds)["kinds"][0]["fields"][0]["kind"]), (StatusCode::OK, &json!("secret")));

    let open =
        |key: &str| http.post(format!("{at}/own-storage")).json(&json!({ "kind": "shelf", "values": { "key": key } }));
    let (s, why) = asked(open("wrong")).await;
    assert!(!s.is_success() && json(&why)["kind"] == "refused", "{why:?}");
    let (_, opened) = asked(open("right")).await;
    let at = format!("{at}/own-storage/{}", json(&opened)["id"].as_str().unwrap());

    let big = vec![7u8; 3 << 20];
    for (path, bytes) in [("top", b"1".to_vec()), ("a/b%20%C3%BC/big", big.clone())] {
        assert_eq!(asked(http.put(format!("{at}/file/{path}")).body(bytes)).await.0, StatusCode::NO_CONTENT);
    }
    let (_, listed) = asked(http.get(format!("{at}/files?depth=1"))).await;
    assert_eq!(json(&listed), json!({ "files": [{ "path": "top", "size": 1 }] }));
    let (_, listed) = asked(http.get(format!("{at}/files?under=a"))).await;
    assert_eq!(json(&listed)["files"][0]["path"], "a/b ü/big");
    assert_eq!(asked(http.get(format!("{at}/file/a/b%20%C3%BC/big"))).await, (StatusCode::OK, big));

    assert_eq!(asked(http.get(format!("{at}/file/a%2F..%2F..%2Fetc"))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(asked(http.delete(format!("{at}/file/a"))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(asked(http.get(format!("{at}/file/a/b%20%C3%BC/big"))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, closed) = asked(http.delete(&at)).await;
    assert_eq!(json(&closed)["changed"]["key"], "righter");
    assert_eq!(asked(http.get(format!("{}x/files", at))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

struct Without;

impl Plugin for Without {
    fn manifest(&self) -> Manifest {
        Manifest::new("without", "Without", "1")
    }
}

#[tokio::test]
async fn a_plugin_without_any_says_so() {
    let at = palantarr_sdk::testing::serve(router(Arc::new(Without))).await;
    let link = json!({ "kind": "shelf", "values": {} });
    let (s, _) = asked(Client::new().post(format!("{at}/v1/own-storage")).json(&link)).await;
    assert!(s.is_client_error() || s.is_server_error());
}
