//! What's kept of a shared folder's files: for the user, a document a file
//! that follows them to every device; and on this device alone, what was
//! last agreed for each.

use std::collections::BTreeMap;

use palantarr_file_ops::look::Look;
use palantarr_sdk::{
    CONFLICT_INFIX, StoredDoc, UserFile,
    runtime::{Expect, PluginError, PluginStore},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::record::{Recorded, key};

/// The user's collection of them.
pub const FILES: &str = "files";

/// One file of a shared folder, the same on every device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The folder's name, as every device calls it.
    pub folder: String,
    /// Where in it, `/` between its parts.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<UserFile>,
    /// The digest of the file the user deleted everywhere. Said, as a
    /// document that's only missing is no word that it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<String>,
}

impl Entry {
    pub fn new(folder: &str, path: &str, file: Option<UserFile>) -> Entry {
        Entry { folder: folder.to_owned(), path: path.to_owned(), file, deleted: None }
    }

    /// The key of its document; its copies' go on from it.
    pub fn key(&self) -> String {
        key(&format!("{}\n{}", self.folder, self.path))
    }
}

/// A file as it's stored: its document, and the copies kept beside it when
/// it changed on two devices.
#[derive(Clone, Debug, Default)]
pub struct Stored {
    pub main: Option<StoredDoc<Entry>>,
    pub copies: Vec<StoredDoc<Entry>>,
}

impl Stored {
    pub fn file(&self) -> Option<&UserFile> {
        self.main.as_ref()?.value.file.as_ref()
    }

    pub fn digest(&self) -> Option<String> {
        self.file().map(|f| f.sha256.clone())
    }

    /// The digest of the file deleted everywhere, if it was.
    pub fn deleted(&self) -> Option<&str> {
        self.main.as_ref()?.value.deleted.as_deref()
    }

    /// Whether a copy beside it is of the bytes `digest`.
    pub fn has_copy(&self, digest: &str) -> bool {
        self.copies.iter().any(|c| c.value.file.as_ref().is_some_and(|f| f.sha256 == digest))
    }

    /// The copies that are the same as the one every device has.
    pub fn twins(&self) -> impl Iterator<Item = &StoredDoc<Entry>> {
        self.copies.iter().filter(|c| c.value.file.is_some() && c.value.file.as_ref() == self.file())
    }

    pub fn has_twin(&self) -> bool {
        self.twins().next().is_some()
    }

    /// What a write over its document expects: only what was read.
    pub fn expect(&self) -> Expect {
        self.main.as_ref().map_or(Expect::Absent, |d| Expect::Version(d.version))
    }
}

/// Every file stored, by its folder's name and its path. A document that
/// isn't what its key says is left alone.
pub async fn stored(store: &PluginStore) -> Result<BTreeMap<(String, String), Stored>, PluginError> {
    let mut all: BTreeMap<(String, String), Stored> = BTreeMap::new();
    for d in store.list_all::<Value>(FILES, "", None).await? {
        let of = d.key.split_once(CONFLICT_INFIX);
        let entry = serde_json::from_value::<Entry>(d.value).ok();
        let Some(value) = entry.filter(|e| e.key() == of.map_or(d.key.as_str(), |(k, _)| k)) else {
            palantarr_sdk::log::warn!(key = d.key; "a shared file's document isn't one: left alone");
            continue;
        };
        let at = all.entry((value.folder.clone(), value.path.clone())).or_default();
        let is_copy = of.is_some();
        let doc = StoredDoc { key: d.key, value, version: d.version, updated_at: d.updated_at };
        if is_copy { at.copies.push(doc) } else { at.main = Some(doc) }
    }
    Ok(all)
}

/// What this device knows of one file, in one folder on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The folder's name, and where it is on this device, as the user wrote
    /// them: elsewhere, nothing is agreed yet.
    pub name: String,
    pub folder: String,
    pub path: String,
    /// The digest both this disk and what's stored last had.
    #[serde(default)]
    pub agreed: Option<String>,
    #[serde(default)]
    pub look: Option<Look>,
    #[serde(default)]
    pub waits: Option<Waiting>,
}

impl Recorded for Seen {
    const COLLECTION: &str = "shared";

    fn place(&self) -> String {
        format!("{}\n{}\n{}", self.folder, self.name, self.path)
    }
}

/// Why a file isn't in step, and what the user may choose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub why: String,
    #[serde(default)]
    pub offers: Vec<Offer>,
}

impl Waiting {
    pub fn only(why: impl Into<String>) -> Waiting {
        Waiting { why: why.into(), offers: vec![] }
    }
}

/// One thing the user may choose for a file that waits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// What to send back to choose it: `this`, `stored`, or a copy's digest.
    pub keep: String,
    /// What it's called.
    pub said: String,
    pub size: Option<u64>,
    /// When it was stored, by the clock of the device that did: to tell the
    /// user, and for nothing else.
    pub stored_at: Option<String>,
}
