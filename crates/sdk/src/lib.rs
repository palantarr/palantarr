//! The palantarr plugin contract.
//!
//! A plugin is its own service. The server knows nothing about films, books or
//! where their data comes from: it asks each plugin what it offers (its [`Manifest`]) and calls the
//! services it offers, over HTTP and JSON:
//!
//! | Plugin endpoint | Takes | Returns |
//! |---|---|---|
//! | `GET /v1/manifest` | | [`Manifest`] |
//! | `POST /v1/capabilities/{service}` | the service's payload | its answer |
//!
//! The core's own services and their payloads are in [`service`]. Bodies
//! are JSON. A failure is an HTTP error status with an [`ErrorBody`].
//!
//! A plugin announces itself by sending a [`Registration`] to the server's
//! `POST /api/v1/plugins`, and again every [`REGISTER_EVERY_SECS`]; the server
//! forgets a plugin it hasn't heard from in [`EXPIRE_AFTER_SECS`].
//!
//! Plugins can be written in anything that speaks HTTP. For Rust, the
//! `plugin` feature adds `runtime`: implement `runtime::Plugin` and call
//! `runtime::serve`.

use serde::{Deserialize, Serialize};

/// A builder's setters for its optional fields: `name => field: T` makes
/// `fn name(self, value: impl Into<T>) -> Self`, setting `field`.
macro_rules! optional_setters {
    ($($name:ident => $field:ident: $ty:ty),* $(,)?) => {$(
        pub fn $name(mut self, value: impl Into<$ty>) -> Self {
            self.$field = Some(value.into());
            self
        }
    )*};
}

mod artwork;
mod assets;
mod broker;
mod contributions;
mod format;
mod frontend;
mod hosting;
#[cfg(any(feature = "plugin", feature = "wasm"))]
mod image_reading;
mod items;
mod least_used;
mod manifest;
mod media;
mod merged;
mod own_data;
mod own_storage;
mod plugin_api;
mod policy;
mod problems;
mod registration;
mod sessions;
mod store;
mod user_data;
mod user_files;
mod user_table;
mod viewer_needs;

pub mod outbound;
pub use outbound::forbidden_ip;

pub mod cron;
pub mod disk;
pub mod events;
pub mod features;
pub mod file_names;
mod file_sets;
pub mod icon;
#[cfg(feature = "index")]
pub mod index;
pub mod log;
pub mod payloads;
pub use file_sets::{FileSet, SET_FILE_MAX_BYTES, SetFile, SetFileState};
pub mod programs;
pub use programs::{
    AndroidApp, ArchiveKind, ArgPart, ArgTemplate, Intent, IntentExtra, IntentTemplate, Launch, LaunchRequest,
    LaunchState, OutputLine, Program, ProgramSource, SlotKind,
};
#[cfg(feature = "schema")]
pub mod reference;
pub use payloads::{
    AboutTitle, Artwork, Candidate, CatalogueExport, CatalogueExportRequest, CatalogueLookup, CatalogueLookupRequest,
    CatalogueResults, CatalogueSearchRequest, CatalogueTaggedRequest, CatalogueTitle, DISCOVER_LISTS, DashboardTile,
    DashboardTiles, DashboardTilesRequest, DiscoverItem, DiscoverList, DiscoverRequest, Discovered, Download,
    DownloadImported, DownloadQueue, DownloadRemoveRequest, DownloadReview, DownloadSubmitRequest, Evidence,
    ExportedFile, ExportedPart, ExportedTitle, FileTag, FileTags, FileTagsRequest, HISTORY_EVENTS, HistoryEntry,
    HistoryPage, HistoryRequest, Identified, IdentifiedItem, IdentifyCase, IdentifyClaim, IdentifyHint, IdentifyHints,
    IdentifyItem, IdentifyRequest, ImportAction, ImportedTitle, IndexerSearchRequest, IndexerSearchResponse, LLM,
    LibraryImportReport, LibraryImportRequest, LlmAnswer, LlmRequest, MediaRemoveRequest, PartsFit, ProblemHandled,
    ProblemReportRequest, Progress, ProgressItem, ProgressQuery, ProgressUpdate, QueueRequest, Release, ReleaseScore,
    ReleaseScoreRequest, ReleaseScores, ReleaseToScore, RequestParts, ReviewHeld, SeedGoal, SidecarFile,
    SidecarWriteRequest, SidecarsWritten, TaggedFile, TileStat, TitleRemoved, UntaggedFile, file_hash, file_tag,
    protocol,
};
pub mod service;
pub mod settings;
pub mod store_query;
pub mod sync;
pub mod ttl_cache;
pub use store_query::{DocFilter, DocQuery, DocSort, FilterOp, QueryPage, StoreBound, StoreIndex};
pub use ttl_cache::{LastGood, TtlCache};
pub mod under_way;
pub mod uses;
pub use settings::{
    Resolved, Setting, SettingKind, SettingSource, StoredSettings, env_name, host_path, local_path, needs, wasi_path,
};

#[cfg(any(feature = "plugin", feature = "wasm"))]
mod asset_source;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod plugin;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod announce;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod answering;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod catalogue_cache;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod downloads;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod http;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod integration;

#[cfg(any(feature = "plugin", feature = "wasm"))]
mod host;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod one_user;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod relay;

#[cfg(any(feature = "plugin", feature = "wasm"))]
pub mod variant;

#[cfg(feature = "plugin")]
pub mod runtime;
#[cfg(any(feature = "testing", all(test, feature = "plugin")))]
pub mod testing;

#[cfg(feature = "plugin")]
pub mod telemetry;

#[cfg(feature = "wasm")]
pub mod wasm;

#[cfg(all(feature = "wasm", not(feature = "plugin")))]
pub use crate::wasm as runtime;

pub use artwork::*;
pub use assets::*;
pub use broker::*;
pub use contributions::*;
pub use format::*;
pub use frontend::*;
pub use hosting::*;
pub use items::*;
pub use manifest::*;
pub use media::*;
pub use merged::*;
pub use own_data::*;
pub use own_storage::*;
pub use plugin_api::*;
pub use policy::*;
pub use registration::*;
pub use sessions::*;
pub use store::*;
pub use user_data::*;
pub use user_files::*;
pub use user_table::*;
pub use viewer_needs::*;

/// The contract's version, part of every plugin endpoint's path.
pub const API_VERSION: &str = "v1";

/// How often a plugin re-registers.
pub const REGISTER_EVERY_SECS: u64 = 30;

/// How long the server keeps a plugin it has stopped hearing from.
pub const EXPIRE_AFTER_SECS: u64 = 90;

/// The body of an error response, from the server or a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ErrorBody {
    pub error: String,
    /// The permission refused, when an admin's approval would allow it: an
    /// acting permission (`acts-with.<permission>`) or a capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    /// Why, as a [`Failure`] passes it on: what it talks to refused its
    /// credentials, limited it, or took too long.
    #[serde(flatten)]
    pub why: Why,
}

impl ErrorBody {
    pub fn new(error: impl Into<String>) -> Self {
        ErrorBody { error: error.into(), permission: None, why: Why::default() }
    }
}

/// Whether a count or offset is zero: serde's `skip_serializing_if` for the
/// ones that default to it.
pub(crate) fn is_zero<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}
