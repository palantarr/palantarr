//! What palantarr's server sends its own UI and takes from it: branding,
//! frontends, jobs, providers, broker grants, sidebar groups. Not the
//! plugin contract (that's `palantarr-sdk`): plugins never see these, so
//! changing an admin screen isn't a contract change.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    Failure, Fill, FromPlugin, FrontendViewRef, FrontendWidgetRef, ItemRef, MediaAsset, MediaTypeView, OnDevices,
    ProgressItem, ProgressUpdate, Section, SessionInputs, SessionPlace, SessionSize, View, Viewer,
};
use serde::{Deserialize, Serialize};

pub use palantarr_sdk::{KeepRules, LibraryFacets, LibraryPage, LibraryRow};

pub mod my_data;
#[cfg(feature = "schema")]
pub mod openapi;
pub mod own_storage;

/// The versioned OpenAPI 3.1.0 document for `/api/media/v1`, generated from
/// `crates/api` and `crates/sdk` schemas and verified by `tests/openapi.rs`.
pub const MEDIA_API_OPENAPI: &str = include_str!("../media-api.openapi.json");

fn yes() -> bool {
    true
}

/// Merged sidebar group returned by `GET /api/v1/contributions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SidebarGroupView {
    /// Globally qualified group identifier (`"<plugin>:<group_id>"`).
    pub id: String,
    /// Owning plugin id.
    pub plugin: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub section: Section,
    #[serde(default)]
    pub order: i32,
    #[serde(default = "yes")]
    pub collapsible: bool,
    #[serde(default)]
    pub shareable: bool,
}

/// An admin's place for one provider of a service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProviderPref {
    pub plugin: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// A live provider of a service, in order (`GET /api/v1/providers/{service}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProviderView {
    pub plugin: String,
    pub name: String,
    pub enabled: bool,
}

/// Whether a plugin that offers no service is on
/// (`PUT /api/v1/plugins/{id}/switch`). One that offers any is switched for
/// each ([`ProviderPref`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginSwitch {
    pub enabled: bool,
}

/// One declared inter-plugin capability need and its current grant state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginGrantView {
    pub consumer: String,
    pub consumer_name: String,
    pub capability: String,
    #[serde(default)]
    pub media_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The plugin can't do its job without it.
    #[serde(default)]
    pub required: bool,
    /// One answer, or every provider's.
    #[serde(default)]
    pub mode: palantarr_sdk::DispatchMode,
    /// Explicit admin decision (`Some(true)` approved, `Some(false)` revoked, `None` default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<bool>,
    /// Whether the broker allows it now: only when an admin approved it.
    pub effective_allowed: bool,
    /// Live plugins currently offering this capability.
    #[serde(default)]
    pub providers: Vec<String>,
    /// For a program (`runs.<program>`), the path it was approved at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// For a program, its download for the server's machine: what the
    /// server fetches, checks and keeps if an admin approves it without a
    /// path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<palantarr_sdk::ProgramSource>,
    /// For a file set (`fetches.<set>`), what it comes to: approving it lets
    /// the server fetch each file as the plugin first needs it, on any server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<FileSetView>,
    /// For a program, on a server whose launcher starts apps (Android): the
    /// package of the app it declares, approved as installed with its
    /// signing certificate. None: it declares none, and isn't launched there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// The files of a plugin's set, as the admin approving them is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileSetView {
    pub count: usize,
    /// Together, in bytes.
    pub size: u64,
    /// The hosts they're fetched from.
    pub from: Vec<String>,
    /// They changed since they were approved: not allowed until approved
    /// again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

/// `GET /api/v1/broker/grants` (UI port, admins): what the live plugins ask
/// for, and what's approved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrokerGrantsView {
    #[serde(default)]
    pub grants: Vec<PluginGrantView>,
    /// Whether this server runs plugins' programs: only on the user's own
    /// machine (the desktop app's), so only there is one approved.
    #[serde(default)]
    pub launcher: bool,
    /// Whether its launcher starts apps, by intent, rather than programs at
    /// paths (the Android app's): each program is the app it declares.
    #[serde(default)]
    pub apps: bool,
}

/// `GET /api/v1/plugins/{id}/replaces` (UI port, admins): what a live
/// plugin can take over of those it replaces (`Manifest::replaces`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReplacedPlugins {
    /// Only those that keep something.
    pub plugins: Vec<ReplacedPlugin>,
}

/// A plugin another can take over from
/// (`POST /api/v1/plugins/{id}/replaces/{plugin}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReplacedPlugin {
    pub plugin: String,
    pub name: String,
    /// How many documents it keeps, its own and its users'.
    pub documents: u64,
    /// It still runs: it's stopped first.
    pub running: bool,
}

/// One recorded scheduled job execution (`GET /api/v1/jobs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobRunView {
    pub id: i64,
    pub plugin: String,
    pub job_id: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub ok: bool,
    pub message: String,
    pub duration_ms: i64,
    /// How many lines `GET /api/v1/jobs/runs/{id}` has on it: only its job's
    /// last run has any.
    #[serde(default)]
    pub details: i64,
}

/// What a job run's message counts, a line each
/// (`GET /api/v1/jobs/runs/{id}`, those who may run fixes: it names files).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobRunDetails {
    pub details: Vec<String>,
}

/// A live scheduled job with its most recent recorded run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ScheduledJobView {
    pub plugin: String,
    pub plugin_name: String,
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<JobRunView>,
}

/// `GET /api/v1/jobs`: live declared scheduled jobs and recent run history.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobsOverview {
    #[serde(default)]
    pub jobs: Vec<ScheduledJobView>,
    #[serde(default)]
    pub runs: Vec<JobRunView>,
}

/// Instance-wide animation mode for the built-in palantarr logo mark.
/// Ignored (forced to `Off`) whenever a custom logo is configured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LogoAnimation {
    Always,
    #[default]
    Hover,
    Click,
    Off,
}

/// Resolved instance branding returned by `GET /api/v1/branding` (fast boot).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrandingView {
    /// Display name for the instance (`PALANTARR_APP_NAME` → stored → `"palantarr"`).
    pub app_name: String,
    /// True when a custom logo (via env or admin upload) replaces the default logo.
    pub has_custom_logo: bool,
    /// URL to fetch the custom logo (`<img>` / favicon), or `None` for the built-in logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
    /// Effective logo animation (`Off` whenever `has_custom_logo` is true).
    pub logo_animation: LogoAnimation,
    /// Configured logo animation preference (preserved if a custom logo is later removed).
    pub stored_logo_animation: LogoAnimation,
    /// Optional instance-wide default theme id (`"light"`, `"dark"`, `"system"`, or `"<plugin>:<fill_id>"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_theme: Option<String>,
    /// True when `PALANTARR_APP_NAME` locks the instance name.
    pub app_name_locked: bool,
    /// True when `PALANTARR_APP_LOGO` locks the instance logo.
    pub logo_locked: bool,
}

/// Admin update payload for `PUT /api/v1/branding`. Omitted fields are left
/// unchanged; an empty string clears `app_name`, `logo_data_url`, or `default_theme`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrandingUpdate {
    /// New instance name; `Some("")` clears to default (`"palantarr"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    /// Validated `data:image/(png|webp|svg+xml);base64,...` or `http(s)://` logo;
    /// `Some("")` clears the custom logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_data_url: Option<String>,
    /// Explicit flag to remove the custom logo and restore the default.
    #[serde(default)]
    pub clear_logo: bool,
    /// Instance-wide animation mode for the built-in palantarr logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_animation: Option<LogoAnimation>,
    /// Default theme id (`"light"`, `"dark"`, `"system"`, or `"<plugin>:<fill_id>"`);
    /// `Some("")` clears to default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_theme: Option<String>,
}

/// Which address a media type's files come by, given a media address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FilesGo {
    /// The media address from `from_mb` up, the app's below.
    #[default]
    BySize,
    /// Always the app's own address.
    App,
    /// Always the media address.
    Media,
}

/// What's done when the media address can't be reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum OutOfReach {
    /// It's said, and nothing is played or fetched.
    #[default]
    Say,
    /// The app's own address is used.
    App,
}

/// The address large media comes by (`GET /api/v1/media-address`), and when
/// it does. With no `address`, everything comes by the app's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaAddressView {
    /// Its origin, from the deployment alone (`PALANTARR_MEDIA_ADDRESS`).
    #[serde(default)]
    pub address: Option<String>,
    /// The SHA-256 of each certificate it may show, in hex: an app trusts
    /// those there and no other. None, whatever the device trusts.
    #[serde(default)]
    pub certificates: Vec<String>,
    /// From what size a file comes by it, in MB; 0, every file.
    #[serde(default)]
    pub from_mb: u64,
    /// The media types that don't go by size.
    #[serde(default)]
    pub types: BTreeMap<String, FilesGo>,
    #[serde(default)]
    pub out_of_reach: OutOfReach,
    /// Which of these the deployment set: what an admin keeps gives way.
    #[serde(default)]
    pub set_by_deployment: Vec<String>,
}

/// What an admin keeps of it (`PUT /api/v1/media-address`), whole: a field
/// left out goes back to its default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct MediaAddressUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificates: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_mb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub types: Option<BTreeMap<String, FilesGo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out_of_reach: Option<OutOfReach>,
}

/// Optional per-frontend branding and theme overrides (inherits instance branding when omitted).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FrontendBrandingOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
}

/// One admin-configured custom frontend stored on the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CustomFrontend {
    pub slug: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Opt-in unauthenticated public access at `/p/<slug>` and `/api/v1/public/frontends/<slug>/...`.
    /// Always `false` by default; requests execute strictly as a read-only `anonymous` principal.
    #[serde(default)]
    pub public: bool,
    /// Groups allowed to open this frontend (empty means all signed-in users).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_groups: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<FrontendViewRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<FrontendWidgetRef>,
    #[serde(default)]
    pub allow_search: bool,
    #[serde(default = "yes")]
    pub hide_sidebar: bool,
    /// Large type and controls that never wait for a hover ([`palantarr_sdk::PremadeFrontend::large`]).
    #[serde(default)]
    pub large: bool,
    /// The media types it shows ([`palantarr_sdk::PremadeFrontend::media_types`]; none: all).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
    /// What a device starts by keeping offline ([`palantarr_sdk::PremadeFrontend::keep`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<KeepRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branding: Option<FrontendBrandingOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_premade_id: Option<String>,
}

/// Admin update payload for `PUT /api/v1/frontends/{slug}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CustomFrontendUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_groups: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<Vec<FrontendViewRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Vec<FrontendWidgetRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_sidebar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_types: Option<Vec<String>>,
    /// Rules that keep nothing clear it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<KeepRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branding: Option<FrontendBrandingOverride>,
}

/// Locks members of `group` into `frontend_slug` (non-admin users only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GroupFrontendLock {
    pub group: String,
    pub frontend_slug: String,
}

/// Runtime bootstrap payload returned by `GET /api/v1/frontends/{slug}/bootstrap`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FrontendBootstrap {
    pub slug: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub allow_search: bool,
    pub hide_sidebar: bool,
    #[serde(default)]
    pub large: bool,
    /// True when served via the unauthenticated public route (`/p/<slug>`).
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub views: Vec<FromPlugin<View>>,
    #[serde(default)]
    pub widgets: Vec<FrontendWidgetRef>,
    #[serde(default)]
    pub fills: Vec<FromPlugin<Fill>>,
    /// What opens an item, for a frontend with a screen of the library.
    #[serde(default)]
    pub viewers: Vec<FromPlugin<Viewer>>,
    #[serde(default)]
    pub in_app: Vec<String>,
    /// The viewers whose threads an admin approved, each `"<plugin>:<id>"`.
    #[serde(default)]
    pub threads: Vec<String>,
    pub branding: BrandingView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
}

/// Downloadable assets for one library item (`GET /api/media/v1/downloads/{plugin}/{media_type}/{item_id}/assets`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemAssetsView {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub assets: Vec<MediaAsset>,
}

/// Short-lived grant URL for a sandboxed component viewer to stream one asset
/// without holding the user's session cookie.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssetGrantResponse {
    pub url: String,
    pub expires_in: u64,
}

/// Opens an item in a session viewer
/// (`POST /api/v1/viewers/{plugin}/{viewer}/sessions`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OpenSession {
    /// The item, and the plugin it's from.
    pub item: FromPlugin<ItemRef>,
    /// The screen's size, in its own pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SessionSize>,
    /// Where the user last got to in it, as their progress has it: handed
    /// to the plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<SessionPlace>,
}

/// What [`OpenSession`] answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionOpened {
    /// It's starting. `POST …/sessions/{id}/alive` every `alive_every_secs`
    /// while it's open (answered with a [`palantarr_sdk::SessionState`]), and
    /// `DELETE …/sessions/{id}` to close it.
    Started {
        id: String,
        /// Its stream, a WebSocket (`palantarr.session.v1`) opened without the
        /// login: good while the session runs.
        url: String,
        alive_every_secs: u64,
        inputs: SessionInputs,
    },
    /// Its plugin runs as many as it can, and says so in `message`.
    Full { message: String },
}

/// Whether a viewer can open items now (`GET /api/v1/viewers/{plugin}/{viewer}/available`),
/// by its plugin's own check: `missing` is what that says it lacks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViewerAvailability {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

impl ViewerAvailability {
    /// It can.
    pub fn available() -> Self {
        ViewerAvailability { available: true, missing: None }
    }

    /// It can't, lacking `missing`.
    pub fn missing(missing: impl Into<String>) -> Self {
        ViewerAvailability { available: false, missing: Some(missing.into()) }
    }
}

/// Merged playback/reading progress for an item across all plugins offering `progress`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MergedProgress {
    pub items: Vec<FromPlugin<ProgressItem>>,
    pub failures: Vec<Failure>,
}

/// Where the signed-in user got to in an item
/// (`PUT /api/v1/progress/{plugin}/{media_type}/{item_id}`). One with a
/// `reached_at` was reached before now, on a device out of the server's
/// reach: it's kept only if nothing later stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PlaceReached {
    #[serde(flatten)]
    pub update: ProgressUpdate,
    /// The sender's clock as it was sent: what it's out by is taken off
    /// `reached_at`, which is never later than its arrival.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<DateTime<Utc>>,
    /// Whose place it is, by their id there: refused (403) as anyone else's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

/// Result of saving a place: broadcast (`progress.write`) to all offering plugins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProgressWriteResult {
    /// Plugin ids that accepted the update.
    pub updated: Vec<String>,
    pub failures: Vec<Failure>,
    /// The place that stands instead, reached later than the one sent:
    /// nothing was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub later: Option<ProgressItem>,
}

/// One of the signed-in user's documents as it last changed
/// (`GET /api/v1/sync/changes`): a server following this one, a device's,
/// pulls these, and pushes its own with
/// `PUT /api/v1/sync/docs/{plugin}/{collection}/{key}` (a [`SyncWrite`],
/// `If-Match: "<version>"` or `If-None-Match: *`; a `Written`, or 409) and
/// `DELETE` (204, 404 or 409).
/// The server never reads a document: `body` is stored text, moved as it
/// came. A collection its plugin keeps on the device is never sent, nor
/// taken (422).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncChange {
    /// Where it is in the order changes were made here.
    pub seq: i64,
    pub plugin: String,
    pub collection: String,
    pub key: String,
    /// Its version here; for a deletion, one more than its last.
    pub version: i64,
    pub written_at: DateTime<Utc>,
    /// The document as stored; absent, it was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// A page of changes after `since` (`GET /api/v1/sync/changes?since=&limit=&run=`),
/// in order: pass `next` as `since` for the rest, while `more`. `run` is the
/// last of its runs the follower knows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncChanges {
    pub changes: Vec<SyncChange>,
    pub next: i64,
    #[serde(default)]
    pub more: bool,
    /// The server's runs, in order, if `run` wasn't the one it's in: a
    /// follower tells by them whether it's still the server it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs: Option<Vec<SyncRun>>,
}

/// A server's changes from one start to the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncRun {
    /// Random, and no other server's but one restored from its backup.
    pub id: String,
    /// The `seq` of the last change before it.
    pub first: i64,
}

/// The header a change pushed (`PUT` or `DELETE
/// /api/v1/sync/docs/{plugin}/{collection}/{key}`) is answered with: its
/// `seq` among the server's changes, or that of one since to the same key.
pub const SEQ_HEADER: &str = "x-palantarr-seq";

/// A document pushed to `PUT /api/v1/sync/docs/{plugin}/{collection}/{key}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncWrite {
    /// The document as stored, kept as it came.
    pub body: String,
    /// When it was written where it was.
    pub written_at: DateTime<Utc>,
}

/// The signed-in user's settings with when each top-level key was last
/// written or removed (`POST /api/v1/sync/settings`): a server following
/// this one, a device's, sends its copy; the server keeps, per key, the
/// one written last (a tie, the greater as JSON text), and answers the
/// settings then, for the device to take the same way. Nothing below a
/// top-level key is read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncedSettings {
    #[serde(default)]
    pub settings: serde_json::Map<String, serde_json::Value>,
    /// By top-level key: when it was last written, or removed (a key here
    /// but not in `settings`).
    #[serde(default)]
    pub written_at: std::collections::BTreeMap<String, DateTime<Utc>>,
}

/// How a server following another (a device's, keeping a copy of the
/// server it connects to) keeps in step with it (`GET /api/v1/sync/status`;
/// `POST /api/v1/sync/now` runs a pass at once and answers the same, and
/// with `?look=true` one that reads the server's library and its copies of
/// what's kept offline too, however lately it did): what the user is shown. A server following none has no `following`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SyncStatus {
    /// The server followed: its address.
    pub following: Option<String>,
    /// When a pass was last tried.
    pub last_tried: Option<DateTime<Utc>>,
    /// When a pass last got through.
    pub last_synced: Option<DateTime<Utc>>,
    /// The changes made here waiting to go (counted to a thousand).
    #[serde(default)]
    pub pending: usize,
    /// The same, by the plugin whose they are: none, nothing of its waits.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub pending_by_plugin: std::collections::BTreeMap<String, usize>,
    /// There are more changes than were looked at: some may wait that
    /// aren't counted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncounted: bool,
    /// Why the last pass stopped short; what's left goes next pass.
    pub error: Option<String>,
    /// The server followed wants the user signed in again: nothing goes or
    /// comes until they are, and what's here stays.
    #[serde(default)]
    pub sign_in: bool,
    /// The plugins taken from the server followed, run here.
    #[serde(default)]
    pub plugins: TakenPlugins,
    /// The places reached here the server refused: they stay here, and are
    /// tried again when a pass is asked for.
    #[serde(default)]
    pub refused_places: Vec<RefusedPlace>,
    /// The places that gave way to one reached later, on this device or
    /// another, though they were further on: each until there's another
    /// place in its item.
    #[serde(default)]
    pub passed_places: Vec<PassedPlace>,
}

/// A place in an item of `plugin`'s that gave way to one reached later
/// ([`SyncStatus::passed_places`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PassedPlace {
    pub plugin: String,
    /// The one that gave way.
    pub left: ProgressItem,
    /// The one that stands.
    pub stands: ProgressItem,
}

/// A place in an item the server followed refused, and why
/// ([`SyncStatus::refused_places`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RefusedPlace {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub error: String,
}

/// The plugins a device takes from the server it follows and runs itself
/// ([`SyncStatus::plugins`]), so their screens work with it out of reach.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TakenPlugins {
    /// Whether the server said which it has, since this one started.
    pub asked: bool,
    /// Those running, under way or that failed, by id.
    pub items: Vec<TakenPlugin>,
    /// Why none, or not all, can be taken.
    pub problem: Option<String>,
}

/// One of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TakenPlugin {
    pub plugin: String,
    pub name: String,
    pub version: String,
    /// Whether it runs here: while a new one is fetched, the one before.
    pub running: bool,
    /// How taking it, or its new version, goes; none once it's done.
    pub progress: Option<KeepProgress>,
    /// The device's user installs, updates and removes it: it's never taken
    /// by itself (`POST /api/v1/sync/plugins/{plugin}`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_request: bool,
    /// The server has it, or another version than the one here, for them to
    /// ask for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offered: bool,
    /// It's for files other programs keep, which this device hides from the
    /// app: it does nothing for them here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files_hidden: bool,
}

/// The plugins a server has for a device to run itself, each with its
/// module (`GET /api/v1/modules`), for who may keep things offline.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DeviceModules {
    pub modules: Vec<DeviceModule>,
    /// Plugins that didn't say what theirs is.
    pub failures: Vec<Failure>,
}

/// One plugin's module, fetched at `GET /api/v1/modules/{plugin}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DeviceModule {
    pub plugin: String,
    pub name: String,
    pub version: String,
    /// Its SHA-256, hex: what's fetched is held to it.
    pub sha256: String,
    pub size_bytes: u64,
    /// Whether the device takes it by itself or its user asks, as its
    /// manifest says.
    pub on_devices: OnDevices,
}

/// The server a device's server follows, as its user is there (`GET
/// /api/v1/followed`): what the screens of its plugins shown on the device
/// go by. As last seen, so it's there offline; empty for a server
/// following none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FollowedServer {
    /// Its address.
    pub server: Option<String>,
    /// Who the user is there: none until it's first asked.
    pub user: Option<FollowedUser>,
    /// What they may do there, by name.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Its media types, as its plugins offer them there.
    #[serde(default)]
    pub media_types: Vec<MediaTypeView>,
}

/// A user on the server followed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FollowedUser {
    pub id: String,
    pub name: String,
}

/// Why a device's server couldn't pass a call on to the server it follows
/// (`503`): what was asked needs that server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NeedsServer {
    /// For the user: what's the matter, and whether what they sent went.
    pub error: String,
    /// The server's address.
    pub needs_server: String,
    /// It wants the user signed in again; else it can't be reached.
    pub sign_in: bool,
}

/// What a device's server keeps offline of the server it follows (`GET
/// /api/v1/kept`): each item's files and art in its data folder, with
/// sizes. A server following none keeps nothing (`keeping` false).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct KeptItems {
    /// Whether this server keeps items offline: it follows one, with a data folder.
    pub keeping: bool,
    /// Kept, being kept, or failed to be, by title.
    pub items: Vec<KeptItem>,
    /// What the kept files and art take on disk.
    pub total_bytes: u64,
    /// Of it, the files of plugins' programs that open what's kept, each once.
    #[serde(default)]
    pub openers_bytes: u64,
    /// What the user may do on the server followed, by name, as it last
    /// said: empty until its listing is first taken.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// The user's rules for what's kept without asking.
    #[serde(default)]
    pub rules: KeepRules,
    /// Whether the network this device is on is a metered one; none where
    /// the app it's in doesn't say.
    #[serde(default)]
    pub metered: Option<bool>,
    /// What a rule matches and isn't kept, and why.
    #[serde(default)]
    pub passed_over: Vec<PassedOver>,
    /// What the rules did lately, the latest first.
    #[serde(default)]
    pub did: Vec<RuleAct>,
}

/// An item a rule matches that isn't kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PassedOver {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub title: String,
    pub why: String,
}

/// What a rule did with a title, in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RuleAct {
    pub at: DateTime<Utc>,
    pub title: String,
    pub what: String,
}

/// What the user asked for (`GET /api/v1/requested`), as each plugin that
/// takes requests says it (`requested`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RequestedItems {
    /// Each item, by the plugin that has it.
    pub items: Vec<FromPlugin<ItemRef>>,
    #[serde(default)]
    pub failures: Vec<Failure>,
}

/// One item kept offline (`PUT /api/v1/kept/{plugin}/{media_type}/{item_id}`
/// keeps one, `DELETE` removes it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct KeptItem {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub title: String,
    /// Its files and art, kept so far.
    pub size_bytes: u64,
    /// Its files (art aside).
    pub files: usize,
    /// When it was kept; none while it's being kept, or failed.
    pub kept_at: Option<DateTime<Utc>>,
    /// Kept files no longer there: it isn't available offline until kept again.
    #[serde(default)]
    pub missing: Vec<String>,
    /// While it's being kept, or why it couldn't be.
    pub progress: Option<KeepProgress>,
    /// Whether the server has this copy still, when last asked.
    #[serde(default)]
    pub server_copy: ServerCopy,
    /// Why one of the user's rules keeps it, in words; none, it was kept
    /// by hand.
    #[serde(default)]
    pub rule: Option<String>,
    /// Why a plugin here that opens it can't with the server out of reach.
    #[serde(default)]
    pub needs_server: Option<String>,
}

/// A kept copy against the server's, each file's `version` compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ServerCopy {
    Same,
    /// The kept copy is out of date.
    Changed,
    /// Not asked yet, or a file's version isn't known.
    #[default]
    #[serde(other)]
    Unknown,
}

/// How keeping an item goes: its step, bytes so far of how many, and why it stopped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct KeepProgress {
    pub step: String,
    pub done_bytes: u64,
    /// None where the server followed didn't say every file's size.
    pub total_bytes: Option<u64>,
    pub error: Option<String>,
}

/// The signed-in user's own tags, each once, ignoring case, in order
/// (`GET /api/v1/tags`): what to offer as they type one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UserTags {
    pub tags: Vec<String>,
}

/// The item a tag is put on or taken off (`PUT` and `DELETE
/// /api/v1/tags/{tag}`): of `media_type`, by its `external_ids` as a library
/// row has them. It's on every copy sharing one of them; one without any
/// can't be tagged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TaggedItem {
    pub media_type: String,
    pub external_ids: std::collections::BTreeMap<String, String>,
}
