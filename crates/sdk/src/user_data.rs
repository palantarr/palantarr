//! How a plugin's per-user documents travel between a device's server and
//! the server it follows ([`Manifest::user_collections`]), and what a
//! plugin is asked when both changed one (`POST /v1/collections/{collection}/merge`).
//!
//! The servers move a document as it's stored, never reading it: the copies
//! a merge is given are its stored text.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    Manifest,
    store_query::{COLLECTION_RULE, collection_ok},
};

/// Between a document's key and a copy kept beside it on a conflict: a
/// plugin finds the copies of `key` by listing the prefix `key#conflict-`.
pub const CONFLICT_INFIX: &str = "#conflict-";

/// The key a device's copy of `key`, written at `written_at`, is kept under
/// when the server's copy keeps `key` ([`OnConflict::KeepBoth`]):
/// `<key>#conflict-<YYYYMMDDTHHMMSS.mmmZ>`.
pub fn conflict_key(key: &str, written_at: DateTime<Utc>) -> String {
    format!("{key}{CONFLICT_INFIX}{}", written_at.format("%Y%m%dT%H%M%S%.3fZ"))
}

/// One of a plugin's per-user collections, as it travels between a device
/// and the server it follows. A collection not declared follows the user
/// and keeps both copies on a conflict.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserCollection {
    pub collection: String,
    /// What it holds, as its user calls it (`Saves`): they may leave it out
    /// of what they take away. Unsaid, its name in words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Kept::is_default")]
    pub kept: Kept,
    #[serde(default, skip_serializing_if = "OnConflict::is_default")]
    pub on_conflict: OnConflict,
    /// Whether its documents name files kept for the user, each by its
    /// `file` (a `UserFile`): the bytes go with the document.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files: bool,
    /// The top-level fields of its documents that are a secret (an address
    /// with a key in it): never in the archive a user downloads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secret: Vec<String>,
}

impl UserCollection {
    pub fn new(collection: impl Into<String>) -> Self {
        UserCollection { collection: collection.into(), ..Default::default() }
    }

    /// Called `label` to its user.
    pub fn labelled(self, label: impl Into<String>) -> Self {
        UserCollection { label: label.into(), ..self }
    }

    /// Kept on the device it's written on.
    pub fn device_only(self) -> Self {
        UserCollection { kept: Kept::DeviceOnly, ..self }
    }

    /// Settled by `rule` when the device and the server both changed a document.
    pub fn on_conflict(self, rule: OnConflict) -> Self {
        UserCollection { on_conflict: rule, ..self }
    }

    /// Its documents name files kept for the user.
    pub fn with_files(self) -> Self {
        UserCollection { files: true, ..self }
    }

    /// Its documents' top-level `fields` are secrets.
    pub fn secret(self, fields: &[&str]) -> Self {
        UserCollection { secret: fields.iter().map(|f| (*f).to_owned()).collect(), ..self }
    }

    /// Whether its documents go to the server followed: not for one kept on
    /// its device, nor for a way of keeping this build doesn't know.
    pub fn follows_user(&self) -> bool {
        self.kept == Kept::FollowsUser
    }

    /// How a conflict is settled: keeping both for a rule this build
    /// doesn't know.
    pub fn rule(&self) -> OnConflict {
        match self.on_conflict {
            OnConflict::Unknown => OnConflict::KeepBoth,
            rule => rule,
        }
    }

    /// What's wrong with it, if anything.
    pub fn problems(&self) -> Vec<String> {
        let mut p = vec![];
        if !collection_ok(&self.collection) {
            p.push(format!("user collection {:?}: {COLLECTION_RULE}", self.collection));
        }
        if self.kept == Kept::DeviceOnly && self.on_conflict != OnConflict::KeepBoth {
            p.push(format!("user collection {:?}: device_only never conflicts, so it takes no rule", self.collection));
        }
        p
    }
}

/// Where a per-user collection's documents are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Kept {
    /// Wherever the user is: a device's server copies them to and from
    /// the server it follows.
    #[default]
    FollowsUser,
    /// On the device they were written on, never sent anywhere (its
    /// emulator's paths, a window's size).
    DeviceOnly,
    /// One a newer SDK names: kept on the device.
    #[serde(other)]
    Unknown,
}

impl Kept {
    fn is_default(&self) -> bool {
        *self == Kept::default()
    }
}

/// How a document changed on both the device and the server is settled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum OnConflict {
    /// The server's copy keeps the key; the device's is kept beside it, on
    /// both sides, at `<key>#conflict-<YYYYMMDDTHHMMSS.mmmZ>` (its write
    /// time, [`conflict_key`]), for the plugin to find and the user to pick.
    #[default]
    KeepBoth,
    /// The copy written last wins; the other is dropped.
    NewestWins,
    /// The plugin is given both copies (`POST /v1/collections/{collection}/merge`)
    /// and answers with the one to keep.
    AskPlugin,
    /// One a newer SDK names: kept both.
    #[serde(other)]
    Unknown,
}

impl OnConflict {
    fn is_default(&self) -> bool {
        *self == OnConflict::default()
    }
}

impl Manifest {
    /// How its per-user `collection` travels: as declared, or the default.
    pub fn user_collection(&self, collection: &str) -> UserCollection {
        self.user_collections
            .iter()
            .find(|c| c.collection == collection)
            .cloned()
            .unwrap_or_else(|| UserCollection::new(collection))
    }

    /// Its user collections' problems: each well formed, and declared once.
    pub(crate) fn user_collection_problems(&self, p: &mut Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        for c in &self.user_collections {
            p.extend(c.problems());
            if !seen.insert(c.collection.as_str()) {
                p.push(format!("user collection {:?} is declared twice", c.collection));
            }
        }
    }
}

/// One copy of a document in a merge: its stored text, or none where it
/// was deleted, and when it was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncedCopy {
    /// The document as stored (the JSON the plugin wrote); absent: deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub written_at: DateTime<Utc>,
}

impl SyncedCopy {
    /// The document as a `T`; `None` where it was deleted.
    pub fn value<T: serde::de::DeserializeOwned>(&self) -> serde_json::Result<Option<T>> {
        self.body.as_deref().map(serde_json::from_str).transpose()
    }
}

/// What `POST /v1/collections/{collection}/merge` is sent: a document of
/// the user's that the device and the server both changed, in a collection
/// declaring [`OnConflict::AskPlugin`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MergeRequest {
    pub key: String,
    /// The device's copy.
    pub device: SyncedCopy,
    /// The server's copy.
    pub server: SyncedCopy,
}

/// The answer to a merge: the document to keep on both sides; absent,
/// it's deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Merged {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

impl Merged {
    /// Keeps `value`.
    pub fn value<T: Serialize>(value: &T) -> serde_json::Result<Self> {
        Ok(Merged { body: Some(serde_json::to_string(value)?) })
    }

    /// Deletes the document.
    pub fn deleted() -> Self {
        Merged { body: None }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_collection_follows_the_user_and_keeps_both_unless_declared() {
        let m = Manifest {
            user_collections: vec![
                UserCollection::new("paths").device_only(),
                UserCollection::new("progress").on_conflict(OnConflict::NewestWins),
            ],
            ..Default::default()
        };
        assert!(!m.user_collection("paths").follows_user());
        let progress = m.user_collection("progress");
        assert!(progress.follows_user());
        assert_eq!(progress.rule(), OnConflict::NewestWins);
        let undeclared = m.user_collection("notes");
        assert!(undeclared.follows_user());
        assert_eq!(undeclared.rule(), OnConflict::KeepBoth);
    }

    #[test]
    fn a_declaration_reads_and_writes_only_what_isnt_the_default() {
        let c: UserCollection = serde_json::from_value(json!({ "collection": "notes" })).unwrap();
        assert_eq!(c, UserCollection::new("notes"));
        assert_eq!(serde_json::to_value(&c).unwrap(), json!({ "collection": "notes" }));
        let ask = UserCollection::new("saves").on_conflict(OnConflict::AskPlugin);
        assert_eq!(serde_json::to_value(&ask).unwrap(), json!({ "collection": "saves", "on_conflict": "ask_plugin" }));
        let device = json!({ "collection": "paths", "kept": "device_only" });
        assert_eq!(
            serde_json::from_value::<UserCollection>(device).unwrap(),
            UserCollection::new("paths").device_only()
        );
        let named = UserCollection::new("notes").labelled("Notes on books");
        assert_eq!(serde_json::to_value(&named).unwrap(), json!({ "collection": "notes", "label": "Notes on books" }));
        // Absent, a manifest doesn't write them, and an older one reads without.
        let v = serde_json::to_value(Manifest { id: "p".into(), ..Default::default() }).unwrap();
        assert!(v.get("user_collections").is_none());
        assert!(serde_json::from_value::<Manifest>(v).unwrap().user_collections.is_empty());
    }

    #[test]
    fn what_a_newer_sdk_names_is_kept_on_the_device_and_keeps_both() {
        let c: UserCollection =
            serde_json::from_value(json!({ "collection": "c", "kept": "on_the_moon", "on_conflict": "toss" })).unwrap();
        assert_eq!((c.kept, c.on_conflict), (Kept::Unknown, OnConflict::Unknown));
        assert!(!c.follows_user(), "never sent where it might not belong");
        assert_eq!(c.rule(), OnConflict::KeepBoth);
    }

    #[test]
    fn problems_name_a_bad_or_repeated_declaration() {
        let m = Manifest {
            id: "p".into(),
            user_collections: vec![
                UserCollection::new("Notes"),
                UserCollection::new("paths").device_only().on_conflict(OnConflict::NewestWins),
                UserCollection::new("saves"),
                UserCollection::new("saves").on_conflict(OnConflict::AskPlugin),
            ],
            ..Default::default()
        };
        let p = m.problems();
        assert!(p.iter().any(|p| p.contains("\"Notes\"") && p.contains("collection:")), "{p:?}");
        assert!(p.iter().any(|p| p.contains("\"paths\"") && p.contains("takes no rule")), "{p:?}");
        assert!(p.iter().any(|p| p.contains("\"saves\" is declared twice")), "{p:?}");
        assert_eq!(p.len(), 3, "{p:?}");
    }

    #[test]
    fn a_merge_carries_the_stored_text_and_answers_with_one() {
        let at = DateTime::parse_from_rfc3339("2026-12-14T10:11:12.345Z").unwrap().to_utc();
        let req = MergeRequest {
            key: "k".into(),
            device: SyncedCopy { body: Some(r#"{"at":3}"#.into()), written_at: at },
            server: SyncedCopy { body: None, written_at: at },
        };
        let wire = serde_json::to_value(&req).unwrap();
        assert_eq!(
            wire,
            json!({ "key": "k", "device": { "body": "{\"at\":3}", "written_at": "2026-12-14T10:11:12.345Z" },
                    "server": { "written_at": "2026-12-14T10:11:12.345Z" } })
        );
        assert_eq!(serde_json::from_value::<MergeRequest>(wire).unwrap(), req);
        assert_eq!(req.device.value::<serde_json::Value>().unwrap(), Some(json!({ "at": 3 })));
        assert_eq!(req.server.value::<serde_json::Value>().unwrap(), None);
        assert_eq!(Merged::value(&json!({ "at": 3 })).unwrap().body.as_deref(), Some(r#"{"at":3}"#));
        assert_eq!(serde_json::to_value(Merged::deleted()).unwrap(), json!({}));
    }

    #[test]
    fn a_kept_copys_key_starts_with_its_documents() {
        let at = DateTime::parse_from_rfc3339("2026-12-14T10:11:12.345Z").unwrap().to_utc();
        assert_eq!(conflict_key("game:1", at), "game:1#conflict-20261214T101112.345Z");
        assert!(conflict_key("game:1", at).starts_with(&format!("game:1{CONFLICT_INFIX}")));
    }
}
