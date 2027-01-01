//! Storage of a user's own: somewhere that's theirs, outside this server,
//! which copies of what's theirs are put in and read back from. A plugin
//! offering [`OWN_STORAGE`](crate::service::OWN_STORAGE) reaches it; the
//! server keeps each user's link to it, sealed, decides what goes there and
//! when, and is the only one who calls:
//!
//! - `POST /v1/capabilities/own-storage` with `{}`: the kinds of storage
//!   there are, and what a user fills in to link one ([`StorageKinds`]);
//! - `POST /v1/own-storage` ([`StorageLink`]): opens one, answering an id no
//!   one could guess ([`StorageOpened`]). The credentials are in this call
//!   alone, and the plugin keeps them no longer than it's open;
//! - `GET /v1/own-storage/{id}/files?depth=`: what's in it
//!   ([`StoredFiles`]);
//! - `PUT`, `GET` and `DELETE /v1/own-storage/{id}/file/{path}`: a file's
//!   bytes put there, whole or not at all where the storage can; read; and
//!   a file or folder removed, one that isn't there too;
//! - `DELETE /v1/own-storage/{id}`: closes it ([`StorageClosed`]).
//!
//! A path is relative to the folder the user linked, its parts divided by
//! `/`; folders are made as they're needed. An id the plugin doesn't know
//! (it restarted, or closed one nobody used) is refused: open it again.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Setting;

/// The answer to `own-storage`: what a user may link.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageKinds {
    pub kinds: Vec<StorageKind>,
    /// Why none can be used yet, as a user is told, and who can change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_ready: Option<String>,
}

/// A kind of storage, and what links one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageKind {
    pub id: String,
    pub label: String,
    /// What a user should know before they link one: where to get what the
    /// fields ask for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What they fill in. A `secret` is never shown again.
    pub fields: Vec<Setting>,
}

/// `POST /v1/own-storage`: a storage as its user linked it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageLink {
    /// One of the plugin's [`StorageKind`]s.
    pub kind: String,
    /// Its fields, by id; one left empty isn't here.
    pub values: BTreeMap<String, Value>,
}

/// Printed without its values: some are secrets.
impl std::fmt::Debug for StorageLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageLink").field("kind", &self.kind).finish_non_exhaustive()
    }
}

impl StorageLink {
    /// The text in field `id`: none if it's blank.
    pub fn text(&self, id: &str) -> Option<&str> {
        self.values.get(id).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageOpened {
    pub id: String,
}

/// What's in a storage, to the depth asked for: files alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoredFiles {
    pub files: Vec<StoredFile>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoredFile {
    pub path: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<DateTime<Utc>>,
}

/// `DELETE /v1/own-storage/{id}`: what of the link is another now.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageClosed {
    /// Fields whose value changed while it was open, by id, for the next
    /// time (a sign-in some storage renews): kept as they were given,
    /// sealed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub changed: BTreeMap<String, String>,
}

/// Printed without what changed: secrets.
impl std::fmt::Debug for StorageClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageClosed").field("changed", &self.changed.keys()).finish()
    }
}

/// Whether `path` names something inside a storage, and nothing above it.
pub fn stored_path_ok(path: &str) -> bool {
    let part =
        |p: &str| !p.is_empty() && p != "." && p != ".." && !p.contains('\\') && !p.chars().any(char::is_control);
    path.len() <= 1024 && path.split('/').all(part)
}

#[cfg(feature = "plugin")]
pub use reached::{FileBytes, OwnStorage};

#[cfg(feature = "plugin")]
mod reached {
    use super::{StorageClosed, StorageKinds, StorageLink, StorageOpened, StoredFiles};
    use crate::plugin::{AssetStream, PluginError};

    /// A file's bytes as they come, `size` of them: an error, or fewer, and
    /// it isn't kept.
    pub struct FileBytes {
        pub size: u64,
        pub chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>>,
    }

    /// Reaches storage of users' own ([`crate::plugin::Plugin::own_storage`]).
    /// A path given is one [`super::stored_path_ok`] took.
    #[async_trait::async_trait]
    pub trait OwnStorage: Send + Sync {
        async fn kinds(&self) -> Result<StorageKinds, PluginError>;
        async fn open(&self, link: StorageLink) -> Result<StorageOpened, PluginError>;
        /// The files at most `depth` parts down (1: those at the top), or
        /// all of them; of `under` alone, a folder, where it's said, by
        /// their paths from the top. None, if there's no such folder yet.
        async fn files(&self, id: &str, under: Option<&str>, depth: Option<u32>) -> Result<StoredFiles, PluginError>;
        async fn put(&self, id: &str, path: &str, bytes: FileBytes) -> Result<(), PluginError>;
        async fn get(&self, id: &str, path: &str) -> Result<AssetStream, PluginError>;
        async fn remove(&self, id: &str, path: &str) -> Result<(), PluginError>;
        async fn close(&self, id: &str) -> Result<StorageClosed, PluginError>;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_link_and_what_changed_of_it_are_printed_without_their_values() {
        let link = StorageLink { kind: "shelf".into(), values: [("key".to_owned(), json!("s3cret"))].into() };
        assert!(!format!("{link:?}").contains("s3cret"));
        assert_eq!((link.text("key"), link.text("none")), (Some("s3cret"), None));
        let closed = StorageClosed { changed: [("key".to_owned(), "n3w".to_owned())].into() };
        let said = format!("{closed:?}");
        assert!(said.contains("key") && !said.contains("n3w"), "{said}");
    }

    #[test]
    fn a_path_leads_nowhere_but_inside() {
        for ok in ["a", "a/b c/ü.srm", "...", "a..b/c"] {
            assert!(stored_path_ok(ok), "{ok}");
        }
        for bad in ["", "/a", "a/", "a//b", "..", "a/../b", "./a", "a\\b", "a\nb", &"x".repeat(1025)] {
            assert!(!stored_path_ok(bad), "{bad:?}");
        }
    }
}
