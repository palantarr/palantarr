//! The inter-plugin capability broker, the event stream, and scheduled
//! jobs.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Failure, is_zero};

/// A generic capability this plugin implements at `POST /v1/capabilities/{capability}`.
/// Payloads pass through the core unread; shapes are agreed by the offering
/// and consuming plugins (or shared helper crates).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OfferedCapability {
    /// Capability identifier, e.g. `indexer.search`, `download.submit`, `metadata.enrich`.
    pub capability: String,
    /// Media types this offer applies to: empty, the plugin's own (any, for
    /// a plugin of none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
    /// Optional routing tags (e.g. a protocol from `protocol`, or `subtitle`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Dispatch priority: lower numbers are tried first; ties break by plugin id.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: i32,
    /// How long, in seconds, the server may keep an answer, for a service
    /// it keeps answers to (the library, request statuses, a policy's
    /// verdicts): longer for one that changes rarely. Unset, the server's
    /// own lifetime.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_secs: Option<u32>,
    /// Its answers come from what the plugin's one upstream account did, so
    /// they're one user's: the server asks it only for the user whose
    /// account an admin said that is, and never for a plugin asking as
    /// itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
    /// Its answers are the same whoever asks: the server may ask once, for
    /// one user, and answer the others from it. Unset, what one user was
    /// answered is never another's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub everyones: bool,
}

impl OfferedCapability {
    pub fn new(capability: impl Into<String>) -> Self {
        OfferedCapability {
            capability: capability.into(),
            media_types: vec![],
            tags: vec![],
            priority: 0,
            cache_secs: None,
            personal: false,
            everyones: false,
        }
    }
    /// Answered from what the plugin's one upstream account did.
    pub fn personal(mut self) -> Self {
        self.personal = true;
        self
    }
    /// Answered the same whoever asks.
    pub fn everyones(mut self) -> Self {
        self.everyones = true;
        self
    }
    pub fn cache_secs(mut self, secs: u32) -> Self {
        self.cache_secs = Some(secs);
        self
    }
    pub fn media_type(mut self, mt: impl Into<String>) -> Self {
        self.media_types.push(mt.into());
        self
    }
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }
    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// For each of `media_types` too.
    pub fn media_types(self, media_types: &[&str]) -> Self {
        media_types.iter().fold(self, |o, mt| o.media_type(*mt))
    }

    /// `offers`, of a plugin whose library is the same whoever asks: that
    /// one says so ([`Self::everyones`]).
    pub fn everyones_library(offers: impl IntoIterator<Item = Self>) -> Vec<Self> {
        let said = |o: Self| if o.capability == crate::service::LIBRARY { o.everyones() } else { o };
        offers.into_iter().map(said).collect()
    }

    /// Each of `capabilities`, for the plugin's own media types.
    pub fn each(capabilities: &[&str]) -> Vec<Self> {
        capabilities.iter().map(|c| Self::new(*c)).collect()
    }

    /// Each of `capabilities`, for `media_types`.
    pub fn each_for(capabilities: &[&str], media_types: &[&str]) -> Vec<Self> {
        capabilities.iter().map(|c| Self::new(*c).media_types(media_types)).collect()
    }
}

/// A generic capability this plugin asks the core broker to call on its behalf.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NeededCapability {
    /// Capability identifier matching an offering plugin's [`OfferedCapability::capability`].
    pub capability: String,
    /// Optional media-type scope (empty means any media type).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
    /// Short explanation shown to admins when reviewing inter-plugin grants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The plugin can't do its job without it: the Doctor warns while no
    /// live plugin offers it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// How the plugin calls it: one answer, or every provider's.
    #[serde(default, skip_serializing_if = "DispatchMode::is_merge")]
    pub mode: DispatchMode,
}

impl NeededCapability {
    pub fn new(capability: impl Into<String>) -> Self {
        NeededCapability {
            capability: capability.into(),
            media_types: vec![],
            reason: None,
            required: false,
            mode: DispatchMode::Merge,
        }
    }
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    pub fn mode(mut self, mode: DispatchMode) -> Self {
        self.mode = mode;
        self
    }
    pub fn media_type(mut self, mt: impl Into<String>) -> Self {
        self.media_types.push(mt.into());
        self
    }
    pub fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }
}

/// How the broker dispatches a capability call across matching offering plugins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DispatchMode {
    /// Fan out in parallel to every matching plugin and return all answers and failures.
    #[default]
    Merge,
    /// Try matching plugins in priority order (falling back on failure) and stop on the first answer.
    One,
    /// Broadcast in parallel to every matching plugin and collect every outcome and failure.
    All,
}

impl DispatchMode {
    fn is_merge(&self) -> bool {
        *self == DispatchMode::Merge
    }
}

/// `POST /api/v1/broker/call` (plugin port): ask the core to broker a capability call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrokerRequest {
    pub capability: String,
    /// The plugin to ask, of those offering it; any of them if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Opaque JSON payload forwarded untouched to matching plugins.
    #[serde(default)]
    pub payload: Value,
}

impl BrokerRequest {
    /// Asks every plugin offering `capability`, of any media type, with no
    /// payload; the methods below narrow it.
    pub fn new(capability: impl Into<String>) -> Self {
        BrokerRequest { capability: capability.into(), ..Default::default() }
    }
    pub fn plugin(mut self, plugin: impl MaybeName) -> Self {
        self.plugin = plugin.into_name();
        self
    }
    pub fn media_type(mut self, media_type: impl MaybeName) -> Self {
        self.media_type = media_type.into_name();
        self
    }
    pub fn tag(mut self, tag: impl MaybeName) -> Self {
        self.tag = tag.into_name();
        self
    }
    pub fn payload(mut self, payload: Value) -> Self {
        self.payload = payload;
        self
    }
}

/// A name a [`BrokerRequest`] narrows to, or none: a string, or an
/// `Option` of one.
pub trait MaybeName {
    fn into_name(self) -> Option<String>;
}

impl MaybeName for &str {
    fn into_name(self) -> Option<String> {
        Some(self.to_owned())
    }
}

impl MaybeName for String {
    fn into_name(self) -> Option<String> {
        Some(self)
    }
}

impl MaybeName for &String {
    fn into_name(self) -> Option<String> {
        Some(self.clone())
    }
}

impl<T: Into<String>> MaybeName for Option<T> {
    fn into_name(self) -> Option<String> {
        self.map(Into::into)
    }
}

/// One offering plugin's answer to a brokered capability call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrokerAnswer {
    pub plugin: String,
    pub payload: Value,
}

/// Answer to `POST /api/v1/broker/call`: answers from offering plugins alongside failures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrokerResponse {
    #[serde(default)]
    pub answers: Vec<BrokerAnswer>,
    #[serde(default)]
    pub failures: Vec<Failure>,
}

/// `POST /api/v1/events` (plugin port): a change event emitted by a plugin.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct EmitEvent {
    /// Event kind. Those plugins share are named in the SDK's `events`, each
    /// with its payload (`media.available` carries a `MediaAvailable`); any
    /// other is a plugin's own.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// Opaque event metadata passed through unread to subscribers (never to
    /// browsers).
    #[serde(default)]
    pub payload: Value,
    /// The users (ids) it concerns: only they hear it live. Empty, every
    /// user who may see its item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<String>,
}

/// A stamped event published on the server's event stream (delivered to
/// subscribed plugins at `POST /v1/events` and browsers over SSE `GET /api/v1/events`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PluginEvent {
    pub id: String,
    pub kind: String,
    pub plugin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(default)]
    pub payload: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<String>,
    pub at: DateTime<Utc>,
}

/// A background job a plugin declares in its manifest (`POST /v1/jobs/{id}`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ScheduledJob {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Run every N seconds (minimum 10). Mutually exclusive with `cron`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_secs: Option<u64>,
    /// 5-field UTC cron expression (or `@hourly`/`@daily`/`@weekly`/`@monthly`).
    /// Mutually exclusive with `interval_secs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    /// Maximum execution time in seconds (default 60, max 3600).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
}

impl ScheduledJob {
    pub fn every(id: impl Into<String>, label: impl Into<String>, interval_secs: u64) -> Self {
        ScheduledJob {
            id: id.into(),
            label: label.into(),
            description: None,
            interval_secs: Some(interval_secs),
            cron: None,
            timeout_secs: None,
        }
    }
    pub fn cron(id: impl Into<String>, label: impl Into<String>, expr: impl Into<String>) -> Self {
        ScheduledJob {
            id: id.into(),
            label: label.into(),
            description: None,
            interval_secs: None,
            cron: Some(expr.into()),
            timeout_secs: None,
        }
    }
    pub fn describe(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn timeout(mut self, secs: u64) -> Self {
        self.timeout_secs = Some(secs);
        self
    }
}

/// Result returned by a plugin from `POST /v1/jobs/{id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobOutcome {
    pub ok: bool,
    /// What it came to, in a line or two: counts, and a few examples.
    pub message: String,
    /// All the message counts, a line each (every file a scan passed over,
    /// and why): the server keeps the last run's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

impl JobOutcome {
    pub fn ok(message: impl Into<String>) -> Self {
        JobOutcome { ok: true, message: message.into(), details: vec![] }
    }
    pub fn failed(message: impl Into<String>) -> Self {
        JobOutcome { ok: false, message: message.into(), details: vec![] }
    }
    /// With `details`, a line each.
    pub fn with_details(mut self, details: Vec<String>) -> Self {
        self.details = details;
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::{Manifest, event_matches};

    use super::*;

    #[test]
    fn a_broker_request_is_built_by_its_narrowings() {
        let none: Option<&str> = None;
        let built = BrokerRequest::new("thing.ask")
            .plugin("things-a")
            .media_type(Some(String::from("thing")))
            .tag(none)
            .payload(serde_json::json!({ "q": 1 }));
        assert_eq!(
            built,
            BrokerRequest {
                capability: "thing.ask".into(),
                plugin: Some("things-a".into()),
                media_type: Some("thing".into()),
                tag: None,
                payload: serde_json::json!({ "q": 1 }),
            }
        );
        assert_eq!(
            BrokerRequest::new("thing.ask"),
            BrokerRequest { capability: "thing.ask".into(), ..Default::default() }
        );
    }

    #[test]
    fn broker_events_and_jobs_manifest_validation_and_matching() {
        let ok = Manifest {
            id: "acq".into(),
            name: "Acq".into(),
            version: "1.0.0".into(),
            offers: vec![OfferedCapability::new("indexer.search").media_type("movie").tag("torrent").priority(5)],
            needs: vec![NeededCapability::new("download.submit").media_type("movie").reason("Send grabs to client")],
            subscriptions: vec!["media.*".into(), "download.completed".into(), "*".into()],
            jobs: vec![
                ScheduledJob::every("rss-sync", "RSS Sync", 300).timeout(120),
                ScheduledJob::cron("nightly-cleanup", "Nightly Cleanup", "0 3 * * *"),
            ],
            ..Default::default()
        };
        assert_eq!(ok.problems(), Vec::<String>::new());
        let round: Manifest = serde_json::from_value(serde_json::to_value(&ok).unwrap()).unwrap();
        assert_eq!(round, ok);

        // Event matching
        assert!(event_matches("*", "media.added"));
        assert!(event_matches("media.*", "media.added"));
        assert!(event_matches("media.*", "media.episode.available"));
        assert!(!event_matches("media.*", "media"));
        assert!(!event_matches("media.*", "mediax.added"));
        assert!(event_matches("download.failed", "download.failed"));
        assert!(!event_matches("download.failed", "download.completed"));

        // Invalid declarations caught
        let bad = Manifest {
            id: "bad-plug".into(),
            offers: vec![OfferedCapability::new("BadCap").tag("BAD TAG")],
            needs: vec![
                NeededCapability::new("download.submit"),
                NeededCapability::new("download.submit"),
                NeededCapability::new("9invalid"),
            ],
            subscriptions: vec!["bad pattern".into()],
            jobs: vec![
                ScheduledJob::every("too-fast", "Too Fast", 5),
                ScheduledJob {
                    id: "both".into(),
                    label: "Both".into(),
                    interval_secs: Some(60),
                    cron: Some("@hourly".into()),
                    ..Default::default()
                },
                ScheduledJob { id: "neither".into(), label: "Neither".into(), ..Default::default() },
                ScheduledJob::cron("bad-cron", "Bad Cron", "99 * * * *").timeout(0),
            ],
            ..Default::default()
        };
        let p = bad.problems().join("\n");
        for expected in [
            "offered capability \"BadCap\"",
            "tag \"BAD TAG\" is invalid",
            "needed capability \"download.submit\" is declared twice",
            "needed capability \"9invalid\"",
            "subscription \"bad pattern\"",
            "interval_secs (5) must be at least 10",
            "declare either interval_secs or cron, not both",
            "must declare either interval_secs or cron",
            "invalid cron \"99 * * * *\"",
            "timeout_secs (0) must be between 1 and 3600",
        ] {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
    }
}
