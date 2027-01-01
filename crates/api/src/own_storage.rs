//! What a user is told of the storage of their own they keep copies in,
//! and what they say of it (*Your settings*). No secret of a link is ever
//! in what they're told.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use palantarr_sdk::{Failure, StorageKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// When a copy is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CopyWhen {
    /// Soon after something of theirs changes.
    #[default]
    Soon,
    Daily,
    Weekly,
    /// Only when they ask.
    Asked,
}

/// What a copy is, there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CopyForm {
    /// A folder of ordinary files.
    #[default]
    Files,
    /// The same, in one zip.
    Zip,
}

/// When copies are made, how many days have one, and what each is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct CopyOptions {
    pub when: CopyWhen,
    /// The last copy of each day is kept, of this many days that have one.
    pub keep: u32,
    pub form: CopyForm,
    /// What isn't in it, each a `DataPart`'s `id`.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub leave_out: BTreeSet<String>,
}

impl CopyOptions {
    pub const KEEP_MAX: u32 = 365;
}

impl Default for CopyOptions {
    fn default() -> Self {
        CopyOptions { when: CopyWhen::default(), keep: 7, form: CopyForm::default(), leave_out: BTreeSet::new() }
    }
}

/// `GET /api/v1/my-data/storage`: what can be linked, and what is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OwnStorages {
    pub offered: Vec<StorageOffer>,
    pub linked: Vec<LinkedStorage>,
    /// The plugins that couldn't say what they reach, and why.
    #[serde(default)]
    pub unasked: Vec<Failure>,
    /// Why nothing can be linked here, whatever plugins there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<String>,
}

/// What one plugin reaches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageOffer {
    pub plugin: String,
    pub name: String,
    pub kinds: Vec<StorageKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_ready: Option<String>,
}

/// One they linked, and how its copies went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LinkedStorage {
    pub id: String,
    pub plugin: String,
    pub kind: String,
    /// The kind, as it's called.
    pub label: String,
    /// What they filled in, but its secrets.
    pub values: BTreeMap<String, Value>,
    /// The secrets that have a value.
    pub secrets: BTreeSet<String>,
    pub options: CopyOptions,
    /// When the last copy was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_at: Option<DateTime<Utc>>,
    /// When it was last seen that the last copy has everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<DateTime<Utc>>,
    /// What the last copy came to.
    pub files: u64,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<CopyFailure>,
    /// A copy being made now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<CopyStep>,
}

/// Why the last copy wasn't made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CopyFailure {
    pub error: String,
    /// The sign-in was refused: only another one helps.
    pub refused: bool,
    /// When the first of those since the last copy failed.
    pub since: DateTime<Utc>,
    pub at: DateTime<Utc>,
    /// When it's tried again: none, only when asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<DateTime<Utc>>,
}

/// How far a copy is: `done` of `of` bytes, once that's known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CopyStep {
    pub step: String,
    pub done: u64,
    pub of: u64,
}

/// `POST /api/v1/my-data/storage`: links one, tried before it's kept.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LinkStorage {
    pub plugin: String,
    pub kind: String,
    pub values: BTreeMap<String, Value>,
    #[serde(default)]
    pub options: CopyOptions,
}

/// `PATCH /api/v1/my-data/storage/{id}`: what's here is changed.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ChangeStorage {
    /// All it's reached by, but for the secrets left out, which stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<CopyOptions>,
}

/// `GET /api/v1/my-data/storage/{id}/copies`: the whole ones there, the
/// newest first, whichever server made them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct KeptCopies {
    pub copies: Vec<KeptCopy>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct KeptCopy {
    pub name: String,
    pub made_at: DateTime<Utc>,
    pub form: CopyForm,
    /// Whether this server's link here made it.
    pub ours: bool,
}

/// `POST /api/v1/my-data/storage/{id}/bring`: brings one back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BringCopy {
    pub copy: String,
}

/// `GET /api/v1/my-data/storage/trouble`: what of it they should know
/// wherever they are in the app.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StorageTrouble {
    /// What no copy has reached for a while.
    pub failing: Vec<FailingStorage>,
    /// They have something to lose, storage could be linked, and none is.
    pub uncopied: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FailingStorage {
    pub label: String,
    pub since: DateTime<Utc>,
}
