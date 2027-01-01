//! Storage of a user's own that a test holds: a shelf, apart from any
//! server, and the plugin that reaches it.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use palantarr_sdk::{
    FileBytes, Manifest, OfferedCapability, OwnStorage, Setting, SettingKind, StorageClosed, StorageKind, StorageKinds,
    StorageLink, StorageOpened, StoredFile, StoredFiles,
    plugin::{AssetBytes, AssetStream},
    runtime::{Plugin, PluginError},
    service,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::arcade::{ADA, GAMES, There, arcade, there};

/// What's on a shelf, apart from any server, and how it behaves.
#[derive(Default)]
pub struct Kept {
    pub files: BTreeMap<String, Vec<u8>>,
    pub key: String,
    /// The key becomes another each time it's closed.
    pub renews: bool,
    /// Says it keeps a file that ends so, and doesn't.
    pub loses: Option<&'static str>,
    /// Waits on each file put, until it's let go.
    pub held: bool,
    pub open: usize,
}

#[derive(Clone, Default)]
pub struct Shelf(pub Arc<Mutex<Kept>>);

pub fn shelf() -> Shelf {
    Shelf(Arc::new(Mutex::new(Kept { key: "right-key".into(), ..Default::default() })))
}

impl Shelf {
    pub fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().files.keys().cloned().collect()
    }

    /// The copies there, whole.
    pub fn whole(&self) -> Vec<String> {
        let ending = "/palantarr.json";
        self.names().iter().filter_map(|n| Some(n.strip_suffix(ending)?.to_owned())).collect()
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
        let fields = vec![
            Setting::new("room", "Room", SettingKind::Text).required(),
            Setting::new("key", "Key", SettingKind::Secret).required(),
        ];
        let kind = StorageKind { id: "shelf".into(), label: "A shelf".into(), description: None, fields };
        Ok(StorageKinds { kinds: vec![kind], not_ready: None })
    }
    async fn open(&self, link: StorageLink) -> Result<StorageOpened, PluginError> {
        let mut kept = self.0.lock().unwrap();
        if link.text("key") != Some(&kept.key) {
            return Err(PluginError::refused("the key isn't the shelf's"));
        }
        kept.open += 1;
        Ok(StorageOpened { id: "opened".into() })
    }
    async fn files(&self, _: &str, under: Option<&str>, depth: Option<u32>) -> Result<StoredFiles, PluginError> {
        let kept = self.0.lock().unwrap();
        let shown = |p: &str| {
            under.is_none_or(|u| p.starts_with(&format!("{u}/")))
                && depth.is_none_or(|d| p.split('/').count() <= d as usize)
        };
        let one = |(p, b): (&String, &Vec<u8>)| StoredFile { path: p.clone(), size: b.len() as u64, modified: None };
        Ok(StoredFiles { files: kept.files.iter().filter(|(p, _)| shown(p)).map(one).collect() })
    }
    async fn put(&self, _: &str, path: &str, mut bytes: FileBytes) -> Result<(), PluginError> {
        let mut all = vec![];
        while let Some(chunk) = bytes.chunks.recv().await {
            all.extend(chunk.map_err(PluginError::Upstream)?);
        }
        while self.0.lock().unwrap().held {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        if all.len() as u64 != bytes.size {
            return Err(PluginError::Upstream("cut short".into()));
        }
        let mut kept = self.0.lock().unwrap();
        if !kept.loses.is_some_and(|ending| path.ends_with(ending)) {
            kept.files.insert(path.into(), all);
        }
        Ok(())
    }
    async fn get(&self, _: &str, path: &str) -> Result<AssetStream, PluginError> {
        let found = self.0.lock().unwrap().files.get(path).cloned();
        let bytes = found.ok_or_else(|| PluginError::Upstream(format!("{path} isn't there")))?;
        Ok(AssetStream::whole(AssetBytes::new("application/octet-stream", bytes)))
    }
    async fn remove(&self, _: &str, path: &str) -> Result<(), PluginError> {
        self.0.lock().unwrap().files.retain(|p, _| p != path && !p.starts_with(&format!("{path}/")));
        Ok(())
    }
    async fn close(&self, _: &str) -> Result<StorageClosed, PluginError> {
        let mut kept = self.0.lock().unwrap();
        kept.open -= 1;
        if !kept.renews {
            return Ok(StorageClosed::default());
        }
        kept.key.push('+');
        Ok(StorageClosed { changed: [("key".to_owned(), kept.key.clone())].into() })
    }
}

/// A server with `shelf` to reach, and Ada's account on it if `played`.
pub async fn reaching(shelf: &Shelf, played: bool) -> There {
    let s = there(arcade(&GAMES)).await;
    assert!(s.server.register(shelf.clone(), None).await.status().is_success());
    if played {
        s.played().await;
    }
    s
}

pub fn link(key: &str, options: &Value) -> Value {
    json!({ "plugin": "shelf", "kind": "shelf", "values": { "room": "attic", "key": key }, "options": options })
}

impl There {
    pub async fn linked(&self, options: &Value) -> String {
        let r = self.send(ADA, Method::POST, "my-data/storage", Some(link("right-key", options))).await;
        assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text().await.unwrap());
        r.json::<Value>().await.unwrap()["id"].as_str().unwrap().to_owned()
    }
}
