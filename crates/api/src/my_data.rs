//! What a user is told of all that's theirs, as they take it away and
//! bring it back (*Your settings*).

use palantarr_sdk::Failure;
use serde::{Deserialize, Serialize};

/// `GET /api/v1/my-data`: what an archive of theirs has in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MyData {
    pub settings: usize,
    /// Where they got to in titles.
    pub places: usize,
    pub tags: usize,
    /// What plugins keep for them, and hold of them.
    pub documents: u64,
    pub files: u64,
    /// About how large the archive is.
    pub bytes: u64,
    #[serde(default)]
    pub left_out: Vec<LeftOut>,
    /// What it's made of, each to be left out if they say so.
    #[serde(default)]
    pub parts: Vec<DataPart>,
    /// The plugins that couldn't say what they hold of them, and why.
    #[serde(default)]
    pub unasked: Vec<Failure>,
    /// What was brought back and waits for its title or plugin.
    #[serde(default)]
    pub waiting: Vec<WaitingFor>,
    /// Whether they may bring an archive back here.
    pub may_bring: bool,
}

/// Something of theirs they may leave out of an archive, by its `id`: as
/// `?leave_out=` of `GET /api/v1/my-data/archive` has it, ids with a comma
/// between, and the `leave_out` of a link's options.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DataPart {
    /// `<plugin>/<collection>`, or the server's own (`@places`); the
    /// plugin's id alone leaves out all it keeps, now or later.
    pub id: String,
    /// What it is, as they call it.
    pub label: String,
    /// The plugin that keeps it, as it's called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// How many things it is.
    pub things: u64,
}

/// Something said of a user that isn't in the archive, or wasn't brought
/// back, and why.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LeftOut {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    pub what: String,
    pub why: String,
}

/// A title, or a plugin's data, that has no place here yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WaitingFor {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub media_type: String,
    pub why: String,
    /// How many things of theirs are.
    pub things: usize,
}

/// `PUT /api/v1/my-data/upload?size=&at=`: how much of the archive is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MyDataUpload {
    pub got: u64,
}

/// A line of `POST /api/v1/my-data/bring` and `/match` (NDJSON): how far
/// it is, then what came of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum BringLine {
    Step { step: String, done: u64, of: u64 },
    Brought(Brought),
    Failed { error: String },
}

/// What came of bringing an archive back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Brought {
    /// Kept now.
    pub added: u64,
    /// Here already, or something later is.
    pub there: u64,
    /// Different here: both are kept.
    pub both: u64,
    pub waiting: Vec<WaitingFor>,
    pub left_out: Vec<LeftOut>,
}
