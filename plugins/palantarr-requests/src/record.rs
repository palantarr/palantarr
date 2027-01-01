//! What Requests keeps: users' requests, follows, problem reports and
//! removal requests, and how they're keyed and shown.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    ItemRef, RequestStatus, StoredDoc,
    events::{ProblemUpdated, RemovalUpdated},
    http, image_ref,
    relay::Relayed,
    service,
};
use serde::{Deserialize, Serialize};

static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);
/// Where the server serves a plugin's own images: `<this><plugin>/images/<reference>`.
const SERVED_IMAGES: &str = "/api/v1/plugins/";

/// Where a request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Waiting for an approver: not yet sent to the item's plugin.
    Waiting,
    /// Sent; the item's plugin has it.
    Requested,
    /// The item's plugin is getting it.
    Approved,
    /// Actively downloading (see `Record::progress`).
    Downloading,
    /// Some requested parts are on hand while others remain missing.
    PartiallyAvailable,
    Declined,
    /// Acquisition or import failed upstream.
    Failed,
    Available,
    #[serde(other)]
    Unknown,
}

impl Status {
    /// Not settled: still waiting, or on its way.
    pub(crate) fn open(self) -> bool {
        matches!(
            self,
            Status::Waiting | Status::Requested | Status::Approved | Status::Downloading | Status::PartiallyAvailable
        )
    }
    /// Sent, and the item's plugin may still move it on.
    pub(crate) fn in_flight(self) -> bool {
        matches!(self, Status::Requested | Status::Approved | Status::Downloading | Status::PartiallyAvailable)
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Status::Waiting => "Waiting for approval",
            Status::Requested => "Requested",
            Status::Approved => "On its way",
            Status::Downloading => "Downloading",
            Status::PartiallyAvailable => "Partially available",
            Status::Declined => "Declined",
            Status::Failed => "Failed",
            Status::Available => "Available",
            Status::Unknown => "Unknown",
        }
    }
    pub(crate) fn from_plugin(s: RequestStatus) -> Self {
        match s {
            RequestStatus::Requested | RequestStatus::Unknown => Status::Requested,
            RequestStatus::Approved => Status::Approved,
            RequestStatus::Downloading => Status::Downloading,
            RequestStatus::PartiallyAvailable => Status::PartiallyAvailable,
            RequestStatus::Declined => Status::Declined,
            RequestStatus::Failed => Status::Failed,
            RequestStatus::Available => Status::Available,
        }
    }
}

/// One user's request for one item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The user's id (who the request is for).
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    /// Set when an approver/admin submitted this request on behalf of `owner`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_by: Option<String>,
    /// The item's plugin, and the item as it names it.
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    /// Its ids elsewhere, by which its other copies are known: what's shown
    /// may be another plugin's copy, or one held since.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// Optional named variant requested (e.g. `4k`, `ebook`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Optional specific part ids requested (e.g. `["s1", "s2"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    /// What those parts are called, as the item's plugin has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub part_names: Vec<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<Cover>,
    pub status: Status,
    /// Optional download/import completion percentage (`0.0..=100.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f32>,
    /// What the item's plugin or the approver said, e.g. why it was declined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Who approved or declined it: a user's id, or `auto`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Record {
    pub(crate) fn item_ref(&self) -> ItemRef {
        ItemRef {
            media_type: self.media_type.clone(),
            item_id: self.item_id.clone(),
            variant: self.variant.clone(),
            parts: self.parts.clone(),
        }
    }
}

/// A title's image, kept as where it lives: another plugin's own image,
/// or a URL. A screen in a frame shows only its own plugin's images, so a
/// plugin's is handed out as Requests' own and streamed from that plugin
/// ([`Cover::served`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    /// The plugin serving it; none for a URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// `plugin`'s `plugin-image:<reference>`, or the URL.
    pub image: String,
}

impl Cover {
    /// `image` as a browser sent it: a plugin's image as the server serves
    /// it (or as another plugin relays it) kept as the plugin's own
    /// reference; an `http(s)` or `data:image/` URL as it is; anything else,
    /// none.
    pub(crate) fn sent(image: &str) -> Option<Self> {
        let image = image.trim();
        let Some(served) = image.strip_prefix(SERVED_IMAGES) else {
            let url = ["https://", "http://", "data:image/"].iter().any(|p| image.starts_with(p));
            return url.then(|| Cover { plugin: None, image: image.to_owned() });
        };
        let served = served.split(['?', '#']).next().unwrap_or_default();
        let (plugin, reference) = served.split_once("/images/")?;
        let (plugin, reference) = (http::decode_component(plugin), http::decode_component(reference));
        let (plugin, reference) = match Relayed::parse(&reference) {
            Some(relayed) => (relayed.plugin, relayed.reference),
            None => (plugin, reference),
        };
        if plugin.is_empty() || plugin.contains('/') || reference.trim_matches('/').is_empty() {
            return None;
        }
        Some(Cover { plugin: Some(plugin), image: image_ref(reference) })
    }

    /// As a browser loads it, for a title of `media_type`: a plugin's
    /// image as one of Requests' own, relayed from that plugin under
    /// `artwork`; a URL as it is.
    pub(crate) fn served(&self, media_type: &str) -> String {
        match &self.plugin {
            Some(plugin) => Relayed::image(crate::ID, service::ARTWORK, Some(media_type), plugin, &self.image),
            None => self.image.clone(),
        }
    }
}

/// An item a user follows, to be told when it becomes available: kept as
/// theirs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowRecord {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    /// Its ids elsewhere, by which its other copies are known: what's shown
    /// may be another plugin's copy, or one held since.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<Cover>,
    pub created_at: DateTime<Utc>,
}

/// Lifecycle of a problem report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemStatus {
    #[default]
    Open,
    Resolved,
    Dismissed,
}

/// A problem report filed by a user against an item or specific part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemReport {
    pub id: String,
    pub reporter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reporter_name: Option<String>,
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub title: String,
    pub kind: String,
    pub message: String,
    pub status: ProblemStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwarded_to: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl ProblemReport {
    pub(crate) fn told(&self) -> ProblemUpdated {
        ProblemUpdated {
            id: self.id.clone(),
            owner: self.reporter.clone(),
            plugin: self.plugin.clone(),
            title: self.title.clone(),
            kind: self.kind.clone(),
            status: named(&self.status),
            resolution: self.resolution.clone(),
            forwarded_to: self.forwarded_to.clone(),
        }
    }
}

/// Lifecycle of a removal request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalStatus {
    #[default]
    Waiting,
    Approved,
    Declined,
    Failed,
}

/// A request to remove an item from the library / upstream service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalRequest {
    pub id: String,
    pub requester: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requester_name: Option<String>,
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub status: RemovalStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forwarded_to: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl RemovalRequest {
    pub(crate) fn told(&self) -> RemovalUpdated {
        RemovalUpdated {
            id: self.id.clone(),
            owner: self.requester.clone(),
            plugin: self.plugin.clone(),
            title: self.title.clone(),
            status: named(&self.status),
            decided_by: self.decided_by.clone(),
            message: self.message.clone(),
            forwarded_to: self.forwarded_to.iter().cloned().collect(),
        }
    }
}

/// A request as the app gets it: with its key, to act on it by, and its
/// cover as the browser loads it.
#[derive(Serialize)]
pub(crate) struct Shown<T> {
    pub(crate) key: String,
    #[serde(flatten)]
    pub(crate) record: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) image: Option<String>,
}

impl<T: Pictured> Shown<T> {
    /// `record`, kept at `key`.
    pub(crate) fn new(key: String, record: T) -> Self {
        let image = record.image();
        Shown { key, record, image }
    }
}

/// Something kept that a browser may be shown a cover of.
pub(crate) trait Pictured {
    /// Its cover, as the browser loads it.
    fn image(&self) -> Option<String> {
        None
    }
}

impl Pictured for Record {
    fn image(&self) -> Option<String> {
        self.cover.as_ref().map(|c| c.served(&self.media_type))
    }
}

impl Pictured for FollowRecord {
    fn image(&self) -> Option<String> {
        self.cover.as_ref().map(|c| c.served(&self.media_type))
    }
}

impl Pictured for ProblemReport {}

impl Pictured for RemovalRequest {}

/// Something a user asked for, kept: who asked, and when.
pub(crate) trait Asked {
    fn asker(&self) -> &str;
    fn asked_at(&self) -> DateTime<Utc>;
}

impl Asked for Record {
    fn asker(&self) -> &str {
        &self.owner
    }
    fn asked_at(&self) -> DateTime<Utc> {
        self.created_at
    }
}

impl Asked for ProblemReport {
    fn asker(&self) -> &str {
        &self.reporter
    }
    fn asked_at(&self) -> DateTime<Utc> {
        self.created_at
    }
}

impl Asked for RemovalRequest {
    fn asker(&self) -> &str {
        &self.requester
    }
    fn asked_at(&self) -> DateTime<Utc> {
        self.created_at
    }
}

pub(crate) fn unique_id(prefix: &str, now: DateTime<Utc>) -> String {
    let seq = NEXT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now.timestamp_millis())
}

/// Where `owner`'s request for `item` of `plugin` is kept: one for all of
/// it, and one for each other set of its parts.
pub(crate) fn key(owner: &str, plugin: &str, item: &ItemRef) -> String {
    let variant = item.variant.as_deref().map_or("", str::trim);
    let whole = format!("{owner}|{plugin}|{}", item.item_id);
    match (variant, item.parts.is_empty()) {
        ("", true) => whole,
        (v, true) => format!("{whole}|{v}"),
        (v, false) => format!("{whole}|{v}|{}", item.parts.join(",")),
    }
}

pub(crate) fn follow_key(plugin: &str, item_id: &str) -> String {
    format!("{plugin}|{item_id}")
}

/// A status, as it's stored and sent.
pub(crate) fn named<T: Serialize>(status: &T) -> String {
    serde_json::to_value(status).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

pub(crate) fn requester_label(r: &Record) -> &str {
    r.owner_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(r.owner.as_str())
}

pub(crate) fn latest_subtitle(r: &Record, include_requester: bool) -> String {
    let status = match (r.status, r.progress) {
        (Status::Downloading, Some(p)) if p.is_finite() => format!("{} {}%", r.status.label(), p.round() as i64),
        _ => r.status.label().to_owned(),
    };
    if include_requester { format!("{status} · {}", requester_label(r)) } else { status }
}

/// `docs` as the app shows them: newest first, then by key.
pub(crate) fn shown<T: Asked + Pictured>(mut docs: Vec<StoredDoc<T>>) -> Vec<Shown<T>> {
    docs.sort_by(|a, b| b.value.asked_at().cmp(&a.value.asked_at()).then_with(|| a.key.cmp(&b.key)));
    docs.into_iter().map(|d| Shown::new(d.key, d.value)).collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    pub(crate) fn sample_record(
        media_type: &str,
        variant: Option<&str>,
        parts: Vec<&str>,
        created_at: DateTime<Utc>,
    ) -> Record {
        Record {
            owner: "bo@example.com".into(),
            owner_name: Some("Bo".into()),
            requested_by: None,
            plugin: "demo".into(),
            media_type: media_type.into(),
            item_id: "1".into(),
            external_ids: BTreeMap::new(),
            variant: variant.map(str::to_owned),
            parts: parts.into_iter().map(str::to_owned).collect(),
            part_names: vec![],
            title: "Item".into(),
            cover: None,
            status: Status::Requested,
            progress: None,
            message: None,
            decided_by: None,
            created_at,
            updated_at: created_at,
        }
    }

    #[test]
    fn statuses_read_as_the_app_shows_them() {
        assert!(Status::Waiting.open() && !Status::Waiting.in_flight());
        assert!(Status::Approved.in_flight());
        assert!(!Status::Declined.open() && !Status::Available.open());
        assert_eq!(serde_json::from_value::<Status>(json!("teleported")).unwrap(), Status::Unknown);
        assert_eq!(Status::from_plugin(RequestStatus::Unknown), Status::Requested);
    }

    #[test]
    fn latest_subtitle_includes_requester_only_for_approvers() {
        let now = Utc::now();
        let rec = Record { status: Status::Waiting, title: "Book".into(), ..sample_record("book", None, vec![], now) };
        assert_eq!(latest_subtitle(&rec, false), "Waiting for approval");
        assert_eq!(latest_subtitle(&rec, true), "Waiting for approval · Bo");

        let fallback =
            Record { owner_name: Some("   ".into()), status: Status::Downloading, progress: Some(42.6), ..rec };
        assert_eq!(latest_subtitle(&fallback, false), "Downloading 43%");
        assert_eq!(latest_subtitle(&fallback, true), "Downloading 43% · bo@example.com");
    }
}
