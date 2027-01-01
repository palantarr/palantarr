//! Downloads: submitting and removing them (`download.submit`,
//! `download.remove`), importing a finished one (`download.import`), the
//! queue and the history.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use super::protocol;
use super::{Candidate, Evidence, SeedGoal, asks_for};

/// The kinds of history event.
pub const HISTORY_EVENTS: [&str; 5] = ["grabbed", "imported", "held", "failed", "deleted"];

/// `download.remove`: take a download off its client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DownloadRemoveRequest {
    /// The client's id for it ([`Download::id`]).
    pub id: String,
    /// Its files too; kept if not asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delete_files: bool,
}

/// `download.submit`: hand a release to a download client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DownloadSubmitRequest {
    /// What to fetch: an `http(s)://` URL or a `magnet:` link.
    #[serde(default)]
    pub url: String,
    /// The download's name in the client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The file to save it as, for clients that fetch one file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The client's category (or label) for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The caller's id for what it's downloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The release's quality, as the caller judged it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
    /// Added paused, not started.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// What it's seeded to, for a client that seeds; others ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_goal: Option<SeedGoal>,
}

/// A download, as its client tells it: an item of `queue`'s
/// and `queue`'s answers, and the payload of the `download.completed`,
/// `download.failed` and `download.stalled` events.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Download {
    /// The client's id for it.
    pub id: String,
    pub title: String,
    /// `queued`, `downloading`, `importing` (being unpacked or checked),
    /// `paused`, `stalled`, `completed` or `failed`.
    pub status: String,
    /// Done, from 0 to 100.
    #[serde(default)]
    pub progress: f64,
    /// One of [`protocol`]'s tags, or the client's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// What it's for, as `download.submit` said, when the client can keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// Where its files are, as the client sees the shared storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eta_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What to know of one that finished: what was left out of it, or isn't
    /// as asked, and what to do about it. Its failing is `error`'s to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// It failed because its source didn't answer, or was failing for now:
    /// nothing is known against the release, which may be fetched later.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_away: bool,
    /// The client that has it, when another reports it (a manager's queue):
    /// its plugin's id, where `client_id` is given too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// That client's own `id` for it: with `client`, the two are one download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Ids it has wherever it's listed, scheme to value, compared as they
    /// are ([`Download::shared_ids`]): two listing the same are one download.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// `download.remove` can take it off its client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removable: bool,
    /// Seeded, or to be: removing it would cut its seeding short. A client
    /// that seeds says so until it's done seeding (its seed goal met); one
    /// saying nothing doesn't seed, and its download can go once it's
    /// imported.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seeding: bool,
    /// What it is, when the plugin handing it to `download.import` knows
    /// (a person's pick of `identify`'s candidates): the importer files it
    /// as this rather than by its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identified: Option<Candidate>,
}

impl Download {
    /// A tag naming what a download is for, for a client that keeps tags:
    /// `palantarr:<media_type>:<item_id>`.
    pub fn item_tag(media_type: &str, item_id: &str) -> Option<String> {
        let plain = |s: &str| !s.is_empty() && !s.contains([',', ':']) && !s.chars().any(char::is_whitespace);
        (plain(media_type) && plain(item_id)).then(|| format!("palantarr:{media_type}:{item_id}"))
    }

    /// The ids a download has wherever it's listed, from its client's own
    /// `id` for it over `protocol`: a torrent's is its info hash, a usenet
    /// client's its job's. None for one another client may give too: a
    /// count, or what isn't a hash.
    pub fn shared_ids(protocol: &str, id: &str) -> BTreeMap<String, String> {
        let id = id.trim();
        let hash = matches!(id.len(), 40 | 64) && id.chars().all(|c| c.is_ascii_hexdigit());
        let named = match protocol {
            "torrent" if hash => Some(("btih", id.to_ascii_lowercase())),
            "usenet" | "nzb" if id.len() >= 8 && !id.chars().all(|c| c.is_ascii_digit()) => {
                Some(("nzo", id.to_owned()))
            }
            _ => None,
        };
        named.map(|(scheme, id)| (scheme.to_owned(), id)).into_iter().collect()
    }

    /// Whether it's for the manager of `media_type` filing its downloads
    /// under `category`: the type it names, else, naming none, the category
    /// it was filed under. One saying neither is no manager's.
    pub fn is_for(&self, media_type: &str, category: &str) -> bool {
        match (self.media_type.as_deref(), self.category.as_deref()) {
            (Some(named), _) => named == media_type,
            (None, Some(filed)) => filed.eq_ignore_ascii_case(category),
            (None, None) => false,
        }
    }

    /// Fills in what it's for from its client's tags (comma-separated).
    pub fn with_item_from_tags(mut self, tags: &str) -> Self {
        if let Some((media_type, item_id)) =
            tags.split(',').map(str::trim).find_map(|t| t.strip_prefix("palantarr:")?.split_once(':'))
        {
            self.media_type = Some(media_type.to_owned());
            self.item_id = Some(item_id.to_owned());
        }
        self
    }
}

/// The answer to `download.import`: the title a finished download (a
/// [`Download`], its `item_id` left out, being the caller's) was filed
/// under, by the importer's id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DownloadImported {
    pub item_id: String,
    pub title: String,
}

/// `download.review`: a finished download's file its importer doubts (the
/// title it was fetched for isn't what the file reads as surely enough),
/// handed to a person to confirm or pick what it is. Their pick goes back
/// to `importer` as a `download.import`, `identified` as the pick.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DownloadReview {
    /// The plugin that imports it, by id.
    pub importer: String,
    /// The file, as the importer reads it.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// What it may be, best first: the title it was fetched for among them.
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    /// Why a person is asked.
    pub asks: String,
    /// The importer takes back what it asked about the file: it waits no
    /// longer, unless a person has acted on it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub withdrawn: bool,
}

/// The answer to `download.review`: whether the file waits for a person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReviewHeld {
    pub held: bool,
}

/// `queue`: what's being fetched, from managers and download clients
/// alike.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct QueueRequest {
    /// Only this media type's; all if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

impl QueueRequest {
    /// Read from a call's payload: none is all.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, serde_json::Error> {
        if payload.is_null() { Ok(Self::default()) } else { serde_json::from_value(payload) }
    }

    /// Whether `media_type` is asked for (a blank ask is all).
    pub fn wants(&self, media_type: Option<&str>) -> bool {
        asks_for(self.media_type.as_deref(), media_type)
    }
}

/// The answer to `queue`: the downloads.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DownloadQueue {
    #[serde(default)]
    pub items: Vec<Download>,
}

impl DownloadQueue {
    /// A download client's answer to `queue`: its downloads of the media
    /// type `asked` for, each `client`'s and removable.
    pub fn for_queue(self, client: &str, asked: &QueueRequest) -> Self {
        let items = self
            .items
            .into_iter()
            .filter(|d| asked.wants(d.media_type.as_deref()))
            .map(|d| Download { client: Some(client.to_owned()), removable: true, ..d })
            .collect();
        DownloadQueue { items }
    }
}

/// `history`: what happened to a manager's titles, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HistoryRequest {
    /// Only this kind: `grabbed`, `imported`, `failed` or `deleted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Only this media type's; all if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// At most this many (50 if none, 200 at most).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// After skipping this many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
}

#[cfg(any(feature = "plugin", feature = "wasm"))]
impl HistoryRequest {
    /// `history` answered by a plugin keeping `media_types`: `page` of what
    /// `payload` asks, or an empty page when it asks for another media type.
    /// An unreadable payload is a bad request.
    pub async fn paged(
        payload: serde_json::Value,
        media_types: &[&str],
        page: impl AsyncFnOnce(Self) -> Result<HistoryPage, crate::plugin::PluginError>,
    ) -> Result<serde_json::Value, crate::plugin::PluginError> {
        let req = Self::from_payload(payload).map_err(crate::plugin::PluginError::BadRequest)?;
        let answered = match media_types.iter().any(|mt| req.wants_media(Some(mt))) {
            true => page(req).await?,
            false => HistoryPage::default(),
        };
        serde_json::to_value(answered).map_err(crate::plugin::PluginError::upstream)
    }
}

impl HistoryRequest {
    /// Read from a call's payload: none is everything. An unknown
    /// `event_type` is an error.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        let mut req: Self = if payload.is_null() {
            Self::default()
        } else {
            serde_json::from_value(payload).map_err(|e| e.to_string())?
        };
        req.event_type = req.event_type.map(|e| e.trim().to_ascii_lowercase()).filter(|e| !e.is_empty());
        if let Some(e) = &req.event_type
            && !HISTORY_EVENTS.contains(&e.as_str())
        {
            return Err(format!("unsupported event_type {e:?}; expected one of {}", HISTORY_EVENTS.join(", ")));
        }
        Ok(req)
    }

    /// Whether `media_type` is asked for (a blank ask is all).
    pub fn wants_media(&self, media_type: Option<&str>) -> bool {
        asks_for(self.media_type.as_deref(), media_type)
    }

    /// Whether `entry` is of the kind asked for.
    pub fn wants(&self, entry: &HistoryEntry) -> bool {
        self.event_type.as_deref().is_none_or(|e| entry.event_type == e)
    }

    /// How many to skip, and how many to answer.
    pub fn page(&self) -> (usize, usize) {
        (self.offset.unwrap_or(0), self.limit.unwrap_or(50).clamp(1, 200))
    }

    /// The page asked for of `entries` (newest first), those of the kind
    /// asked for.
    pub fn answer(&self, entries: impl IntoIterator<Item = HistoryEntry>) -> HistoryPage {
        let (skip, take) = self.page();
        HistoryPage { items: entries.into_iter().filter(|e| self.wants(e)).skip(skip).take(take).collect() }
    }
}

/// One thing that happened to a title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HistoryEntry {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// `grabbed`, `imported`, `failed` or `deleted`.
    pub event_type: String,
    pub at: chrono::DateTime<chrono::Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Of an import: each thing its file disagreed with, as identifying it
    /// against the title it was imported as found (reported, not refused).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disagrees: Vec<Evidence>,
}

/// The answer to `history`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HistoryPage {
    #[serde(default)]
    pub items: Vec<HistoryEntry>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_download_to_import_is_the_finished_download_and_its_answer_the_title_it_was_filed_under() {
        let asked: Download =
            serde_json::from_value(json!({ "id": "7", "title": "Orbit.Line.2031", "status": "completed",
                                           "media_type": "film", "path": "/downloads/Orbit.Line.2031" }))
            .unwrap();
        assert_eq!((asked.path.as_deref(), asked.item_id), (Some("/downloads/Orbit.Line.2031"), None));
        let filed = DownloadImported { item_id: "4031".into(), title: "Orbit Line".into() };
        assert_eq!(serde_json::to_value(&filed).unwrap(), json!({ "item_id": "4031", "title": "Orbit Line" }));
    }

    #[test]
    fn a_download_seeds_only_when_its_client_says_so() {
        let said: Download = serde_json::from_value(json!({ "id": "1", "title": "t", "status": "completed" })).unwrap();
        assert!(!said.seeding, "a client saying nothing doesn't seed");
        assert!(serde_json::to_value(&said).unwrap().get("seeding").is_none());
        let seeding: Download =
            serde_json::from_value(json!({ "id": "1", "title": "t", "status": "completed", "seeding": true })).unwrap();
        assert!(seeding.seeding);
        assert_eq!(serde_json::to_value(&seeding).unwrap()["seeding"], true);
    }

    #[test]
    fn a_download_says_what_its_for_through_its_clients_tags() {
        let tag = Download::item_tag("film", "42").unwrap();
        let d = Download::default().with_item_from_tags(&format!("palantarr, {tag},4k"));
        assert_eq!((d.media_type.as_deref(), d.item_id.as_deref()), (Some("film"), Some("42")));
        assert_eq!(Download::default().with_item_from_tags("palantarr,4k").item_id, None);
        // What a tag can't carry, it doesn't.
        assert_eq!(Download::item_tag("film", "a,b"), None);
        assert_eq!(Download::item_tag("film", ""), None);
    }

    #[test]
    fn an_id_is_shared_only_where_no_other_download_can_have_it() {
        let hash = "0123456789ABCDEF0123456789ABCDEF01234567";
        for (protocol, id, shared) in [
            ("torrent", hash, json!({ "btih": hash.to_ascii_lowercase() })),
            ("torrent", "17", json!({})),
            ("usenet", "job_nzo_abc123", json!({ "nzo": "job_nzo_abc123" })),
            ("nzb", "job_nzo_abc123", json!({ "nzo": "job_nzo_abc123" })),
            ("usenet", "1234567890", json!({})),
            ("http", hash, json!({})),
        ] {
            assert_eq!(json!(Download::shared_ids(protocol, id)), shared, "{protocol} {id}");
        }
    }

    #[test]
    fn a_download_is_for_the_media_type_it_names_else_the_category_it_was_filed_under() {
        let d = |media_type: Option<&str>, category: Option<&str>| Download {
            media_type: media_type.map(str::to_owned),
            category: category.map(str::to_owned),
            ..Default::default()
        };
        assert!(d(Some("film"), Some("tv")).is_for("film", "movies"), "the type it names");
        assert!(!d(Some("series"), Some("movies")).is_for("film", "movies"), "another type, whatever its category");
        assert!(d(None, Some("Movies")).is_for("film", "movies"), "naming no type, filed under its category");
        assert!(!d(None, Some("tv")).is_for("film", "movies"), "another's category");
        assert!(!d(None, None).is_for("film", "movies"), "saying neither, it's no one's");
    }

    #[test]
    fn a_queue_says_who_has_each_and_whether_it_can_go() {
        let q: DownloadQueue = serde_json::from_value(json!({ "items": [
            { "id": "1", "title": "Orbit Line", "status": "downloading", "progress": 42.5,
              "media_type": "film", "client": "a-client", "removable": true },
            { "id": "2", "title": "Lantern Hours", "status": "queued" }
        ] }))
        .unwrap();
        assert_eq!((q.items[0].client.as_deref(), q.items[0].removable), (Some("a-client"), true));
        assert!(!q.items[1].removable);
        let back = serde_json::to_value(&q.items[1]).unwrap();
        assert!(back.get("removable").is_none() && back.get("client").is_none(), "{back}");

        let all = QueueRequest::from_payload(serde_json::Value::Null).unwrap();
        let films = QueueRequest::from_payload(json!({ "media_type": "film" })).unwrap();
        assert!(all.wants(None) && all.wants(Some("book")));
        assert!(films.wants(Some("film")) && !films.wants(Some("book")) && !films.wants(None));
        assert!(QueueRequest { media_type: Some(" ".into()) }.wants(None));

        let held = q.for_queue("a-client", &films);
        assert_eq!(held.items.len(), 1);
        assert_eq!((held.items[0].client.as_deref(), held.items[0].removable), (Some("a-client"), true));
    }

    #[test]
    fn history_answers_the_kind_and_page_asked_for() {
        assert!(HistoryRequest::from_payload(json!({ "event_type": "renamed" })).is_err());
        let req = HistoryRequest::from_payload(json!({ "event_type": " Failed ", "limit": 1, "offset": 1 })).unwrap();
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().to_utc();
        let entry = |id: &str, kind: &str| HistoryEntry {
            id: id.into(),
            title: "Orbit Line".into(),
            media_type: None,
            event_type: kind.into(),
            at: at("2026-12-02T10:00:00+01:00"),
            quality: None,
            details: None,
            disagrees: vec![],
        };
        let page =
            req.answer([entry("1", "failed"), entry("2", "grabbed"), entry("3", "failed"), entry("4", "failed")]);
        assert_eq!(page.items.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["3"]);
        assert_eq!(serde_json::to_value(&page.items[0]).unwrap()["at"], "2026-12-02T09:00:00Z");
        assert_eq!(HistoryRequest::from_payload(serde_json::Value::Null).unwrap().page(), (0, 50));
        let films = HistoryRequest { media_type: Some("film".into()), ..Default::default() };
        assert!(films.wants_media(Some("film")) && !films.wants_media(Some("book")) && req.wants_media(None));
    }

    #[cfg(feature = "plugin")]
    #[tokio::test]
    async fn history_for_another_media_type_is_an_empty_page() {
        use crate::plugin::PluginError;
        // Paging fails here, to tell asking it from not.
        let asked = async |v| {
            HistoryRequest::paged(v, &["film", "short"], async |_| Err(PluginError::Upstream("paged".into()))).await
        };
        assert!(matches!(asked(json!({ "media_type": "short" })).await, Err(PluginError::Upstream(_))));
        assert!(matches!(asked(serde_json::Value::Null).await, Err(PluginError::Upstream(_))));
        assert_eq!(asked(json!({ "media_type": "book" })).await.unwrap(), json!(HistoryPage::default()));
        assert!(matches!(asked(json!({ "event_type": "renamed" })).await, Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn a_submission_names_the_download() {
        let req = DownloadSubmitRequest {
            url: "magnet:?xt=urn:btih:1".into(),
            name: Some("Some.Film.2001".into()),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&req).unwrap(),
            json!({ "url": "magnet:?xt=urn:btih:1", "name": "Some.Film.2001" })
        );
        let read: DownloadSubmitRequest =
            serde_json::from_value(json!({ "url": "https://x.example/f", "name": "Some.Film.2001" })).unwrap();
        assert_eq!(read.name.as_deref(), Some("Some.Film.2001"));
        assert!(!read.paused);
    }
}
