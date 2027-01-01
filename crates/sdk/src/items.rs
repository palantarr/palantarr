//! Items, and the core's services over them: the calendar, the library,
//! search and requests.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ArtworkLookup, ArtworkRole, ContentRating, payloads};
#[cfg(doc)]
use crate::{Field, MediaType};

/// A library's titles by media type and external id (its value's case
/// aside), built once per request so each [`ArtworkLookup`] is a map read.
/// The first title holding an id keeps it.
pub struct ByExternalId<'a, T> {
    titles: std::collections::HashMap<(String, String, String), &'a T>,
}

impl<'a, T> ByExternalId<'a, T> {
    /// Indexes each `(title, media type, its ids by scheme)`.
    pub fn new<M, I, K, V>(library: impl IntoIterator<Item = (&'a T, M, I)>) -> Self
    where
        M: AsRef<str>,
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let mut titles = std::collections::HashMap::new();
        for (title, media_type, ids) in library {
            for (scheme, value) in ids {
                let key = (media_type.as_ref().to_owned(), scheme.as_ref().to_owned(), value.as_ref().to_lowercase());
                titles.entry(key).or_insert(title);
            }
        }
        ByExternalId { titles }
    }

    /// The title of `lookup`'s media type holding any of its ids.
    pub fn find(&self, lookup: &ArtworkLookup) -> Option<&'a T> {
        lookup.external_ids.iter().find_map(|(scheme, value)| {
            self.titles.get(&(lookup.media_type.clone(), scheme.clone(), value.to_lowercase())).copied()
        })
    }
}

/// The date range a calendar is asked for, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CalendarQuery {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl CalendarQuery {
    /// All of `month` in `year`, if there is one.
    pub fn month(year: i32, month: u32) -> Option<Self> {
        let start = NaiveDate::from_ymd_opt(year, month, 1)?;
        Some(CalendarQuery { start, end: start.checked_add_months(chrono::Months::new(1))?.pred_opt()? })
    }

    /// `date` (`YYYY-MM-DD`), if it's one and in range.
    pub fn day(&self, date: &str) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok().filter(|d| (self.start..=self.end).contains(d))
    }
}

/// One dated event, in terms any media type can fill in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CalendarEntry {
    /// Unique within the plugin, stable across calls.
    pub id: String,
    /// One of the plugin's [`MediaType`] ids.
    pub media_type: String,
    /// e.g. the film's title, or the series' for an episode.
    pub title: String,
    /// e.g. `S02E05 · The Episode`, or a year.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// What happens on the date, e.g. `In cinemas`, `Digital release`.
    pub label: String,
    /// When. Midnight UTC, with `all_day`, for events that have only a date.
    pub at: DateTime<Utc>,
    #[serde(default)]
    pub all_day: bool,
    /// Whether it's already in the library.
    #[serde(default)]
    pub available: bool,
    /// A poster or cover, as a URL a browser can load or a `plugin-image:` ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Where to see it in the upstream app, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Who it suits, for the policies. None: unrated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<ContentRating>,
    /// Provider-qualified cross-plugin identifiers (e.g. `filmref`, `showref`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

impl CalendarEntry {
    /// An all-day entry on `day`; the rest to fill in.
    pub fn all_day(day: NaiveDate) -> Self {
        CalendarEntry { at: day.and_time(chrono::NaiveTime::MIN).and_utc(), all_day: true, ..Default::default() }
    }
}

/// Which part of the library: one media type, or (without) all of the
/// plugin's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

impl LibraryQuery {
    /// Only `media_type`.
    pub fn of(media_type: &str) -> Self {
        LibraryQuery { media_type: Some(media_type.into()) }
    }

    /// Whether `media_type` is asked for (a blank ask is all).
    pub fn wants_media(&self, media_type: &str) -> bool {
        payloads::asks_for(self.media_type.as_deref(), Some(media_type))
    }
}

/// An alternate or localised title on an [`Item`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TitleAlias {
    pub title: String,
    /// Optional BCP-47 language tag (e.g. `ja`, `fr`, `en-GB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

impl TitleAlias {
    pub fn new(title: impl Into<String>) -> Self {
        TitleAlias { title: title.into(), lang: None }
    }
    pub fn lang(mut self, lang: impl Into<String>) -> Self {
        self.lang = Some(lang.into());
        self
    }
}

/// A hierarchical part of an [`Item`] (e.g. season → episode, volume → issue).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemPart {
    /// Stable id within the item, e.g. `s1`, `s1e3`, `vol-2`.
    pub id: String,
    /// Display label, e.g. `Season 1`, `Volume 2`.
    pub label: String,
    /// Optional plugin-defined kind (`season`, `episode`, `volume`, `issue`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Optional ordering number (season number, volume number, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// Its place among its siblings where `number` can't say it: an issue
    /// 1.5, a special between episodes. See [`ItemPart::numbered`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// Its number counted through the whole item, across its parents,
    /// where its source numbers it so (an episode's absolute number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absolute: Option<u32>,
    /// Whether this part is already on hand.
    #[serde(default)]
    pub available: bool,
    /// Optional release/air date (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    /// Its own picture (a season's poster, an episode's still): a
    /// `plugin-image:` ref, as an item's image is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Nested child parts (e.g. episodes inside a season).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ItemPart>,
}

impl ItemPart {
    /// With its number as its source writes it: a whole number is
    /// `number`, a fraction (`1.5`) is `position`; anything else neither.
    pub fn numbered(mut self, text: &str) -> Self {
        let text = text.trim();
        self.number = text.parse().ok();
        self.position = match self.number {
            Some(_) => None,
            None => text.parse::<f64>().ok().filter(|n| n.is_finite()),
        };
        self
    }
}

/// The [`ItemFile::kind`]s that mean the same whoever says them; any other is
/// its plugin's own word.
pub mod file_kind {
    /// Of another copy of the media itself, not the one opened.
    pub const COPY: &str = "copy";
}

/// A file an [`Item`] is in: the media itself, or what comes with it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemFile {
    /// Its name, or its path within the library.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// What it is beside the media itself, in the plugin's words: a
    /// `pack`, an `addon`, an `update`, an `extra`; or one of
    /// [`file_kind`]'s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The parts it holds, by [`ItemPart::id`]: a pack holds several.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    /// The variant it is, one of the item's `variants`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// The release it came from, when that's known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<FileRelease>,
}

impl ItemFile {
    /// The file `name`, of `size_bytes` where known.
    pub fn new(name: impl Into<String>, size_bytes: Option<u64>) -> Self {
        Self { name: name.into(), size_bytes, ..Default::default() }
    }
}

/// The release an [`ItemFile`] came from: its name, and what else is known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileRelease {
    /// Its name, as published.
    pub name: String,
    /// The indexer it was found on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexer: Option<String>,
    /// Its quality, as its name was read (`WEB-DL 1080p`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    /// The ids its indexer named it by.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// When it was handed to a download client (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grabbed_at: Option<String>,
    /// When its file was imported (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<String>,
}

impl FileRelease {
    /// The release `name`, nothing else known.
    pub fn named(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Default::default() }
    }
}

/// Another plugin that also offers the same [`Item`] (matched by `external_ids`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemSource {
    pub plugin: String,
    pub item_id: String,
    #[serde(default)]
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// This copy's [`Item::asset_types`]: which viewers can open it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_types: Vec<String>,
}

/// One of an [`Item`]'s `external_ids` as copies are linked by it (and a
/// user's tags kept against it): trimmed, the scheme lowercased, compared
/// as opaque text. None when either is empty.
pub fn external_id(scheme: &str, value: &str) -> Option<(String, String)> {
    let (scheme, value) = (scheme.trim().to_ascii_lowercase(), value.trim());
    (!scheme.is_empty() && !value.is_empty()).then(|| (scheme, value.to_owned()))
}

/// Whether two of one media type are the same title by their
/// `external_ids`: they share one, compared as copies are linked
/// ([`external_id`]).
pub fn share_an_id(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> bool {
    let ids = |of: &BTreeMap<String, String>| -> Vec<_> { of.iter().filter_map(|(s, v)| external_id(s, v)).collect() };
    let of_b = ids(b);
    ids(a).iter().any(|id| of_b.contains(id))
}

/// A film, a book, a series: one thing, in terms any media type can fill in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Item {
    /// Unique within the plugin and media type, stable across calls, and the
    /// same in the library, search and requests: what an [`ItemRef`] names.
    pub id: String,
    /// One of the plugin's [`MediaType`] ids.
    pub media_type: String,
    pub title: String,
    /// e.g. a year, an author, a volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// A sentence or a paragraph about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    /// A poster or cover, as a URL a browser can load or a `plugin-image:` ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Where to see it in the upstream app, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Whether the media itself is on hand, not just wanted.
    #[serde(default)]
    pub available: bool,
    /// When it came into the library, or the newest of its files did, where
    /// the plugin knows: see [`Item::arrived`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<DateTime<Utc>>,
    /// Values for the media type's [`Field`]s, by field id. A field may be
    /// missing; a value of the wrong kind is ignored.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, Value>,
    /// Who it suits, for the policies. None: unrated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<ContentRating>,
    /// Provider-qualified cross-plugin identifiers (`{"filmref": "4031", "titleref": "t0040310"}`).
    /// A scheme is opaque here: each is named by the catalogue plugin that
    /// owns it, and the core only compares equal pairs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// Alternate and localised titles, searched alongside `title`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<TitleAlias>,
    /// Named variant ids present or selectable on this item (e.g. `["hd", "4k"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    /// Which of `variants` are on hand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_variants: Vec<String>,
    /// The files it's in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ItemFile>,
    /// Hierarchical sub-items (seasons/episodes, volumes/issues).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ItemPart>,
    /// Resolved artwork URLs by semantic role (`cover`, `backdrop`, `logo`, `thumbnail`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artwork: BTreeMap<ArtworkRole, String>,
    /// Populated by the server when multiple plugins offer this same item (matched via `external_ids`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<ItemSource>,
    /// Content types of this item's primary/playable assets (opaque strings such as
    /// `application/epub+zip` or `video/mp4`), used to match contributed [`crate::Viewer`]s
    /// without per-row applicability calls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_types: Vec<String>,
}

impl Item {
    /// When it came in: as its plugin says (`added_at`), else when the
    /// newest of its files was imported, where that's known.
    pub fn arrived(&self) -> Option<DateTime<Utc>> {
        let imported = |f: &ItemFile| {
            let at = f.release.as_ref()?.imported_at.as_deref()?;
            DateTime::parse_from_rfc3339(at).ok().map(|at| at.to_utc())
        };
        self.added_at.or_else(|| self.files.iter().filter_map(imported).max())
    }

    /// The year its `year` field says.
    pub fn year(&self) -> Option<i32> {
        self.fields.get("year")?.as_i64().and_then(|y| i32::try_from(y).ok())
    }
}

/// What to search for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SearchQuery {
    /// What the user typed.
    pub q: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

impl SearchQuery {
    /// For `q`, in any media type.
    pub fn new(q: impl Into<String>) -> Self {
        SearchQuery { q: q.into(), media_type: None }
    }

    /// Whether `media_type` is asked for (a blank ask is all).
    pub fn wants_media(&self, media_type: &str) -> bool {
        payloads::asks_for(self.media_type.as_deref(), Some(media_type))
    }

    /// What was typed, trimmed, if it asks for `media_type` and typed
    /// anything.
    pub fn typed_for(&self, media_type: &str) -> Option<&str> {
        Some(self.q.trim()).filter(|q| !q.is_empty() && self.wants_media(media_type))
    }

    /// Whether any of `texts` holds what was typed, in any ASCII case: for
    /// a plugin searching what it has itself.
    pub fn matches(&self, texts: &[Option<&str>]) -> bool {
        let needle = self.q.to_ascii_lowercase();
        texts.iter().flatten().any(|t| t.to_ascii_lowercase().contains(&needle))
    }
}

/// Something search found, that could be requested.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SearchResult {
    #[serde(flatten)]
    pub item: Item,
    /// Already in the library (so there's nothing to request).
    #[serde(default)]
    pub in_library: bool,
}

/// One item, by the plugin's own id for it, with optional variant and part selection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemRef {
    pub media_type: String,
    pub item_id: String,
    /// Optional named variant requested (e.g. `4k`, `ebook`, `audiobook`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Optional specific part ids requested (empty = whole item), e.g. `["s1", "s2"]` or `["future"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
}

impl ItemRef {
    pub fn new(media_type: impl Into<String>, item_id: impl Into<String>) -> Self {
        ItemRef { media_type: media_type.into(), item_id: item_id.into(), variant: None, parts: vec![] }
    }
}

/// Where a requested item stands, as the plugin sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RequestStatus {
    /// Asked for; nothing done yet (or no longer: removed upstream).
    #[default]
    Requested,
    /// Taken on: added upstream and on its way.
    Approved,
    /// Actively downloading (optionally with `ItemStatus::progress` 0..=100).
    Downloading,
    /// Some requested parts are on hand while others are still missing.
    PartiallyAvailable,
    /// Refused upstream: the outcome's message says why.
    Declined,
    /// Failed during acquisition or import.
    Failed,
    /// On hand.
    Available,
    /// A status from a newer contract.
    #[serde(other)]
    Unknown,
}

/// What a plugin asks of the plugin taking an item's requests, through the
/// server (`POST /api/v1/plugins/{plugin}/requests`, `.../allowed`): the
/// item, for the user whose grant it shows, or, on its own account (no
/// grant), for the user it names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RequestFor {
    #[serde(flatten)]
    pub item: ItemRef,
    /// On its own account (a job's), the user (their id) it's for: one it
    /// keeps something for (any, acting with `manage_users`), who may
    /// request, by their policies. Needs `request` approved for the item's
    /// media type. Not with a grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_user: Option<String>,
}

/// What a request came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RequestOutcome {
    pub status: RequestStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One item's request status, answering `POST /v1/requests/status`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemStatus {
    #[serde(flatten)]
    pub item: ItemRef,
    pub status: RequestStatus,
    /// Download/import completion percentage (`0.0..=100.0`) when `Downloading`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f32>,
    /// Optional status detail (e.g. failure reason or active download summary).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Its plugin says itself when its files arrive (`media.available`): no
    /// one else says it for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub announces: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{image_ref, parse_image_ref};

    use super::*;

    #[test]
    fn titles_share_an_id_however_each_wrote_it() {
        let ids = |of: &[(&str, &str)]| of.iter().map(|&(s, v)| (s.to_owned(), v.to_owned())).collect();
        let one = ids(&[("ref", "a1"), ("other", "7")]);
        assert!(share_an_id(&one, &ids(&[("REF ", " a1")])));
        for not in [ids(&[]), ids(&[("ref", "A1")]), ids(&[("else", "a1")]), ids(&[("ref", "a2")])] {
            assert!(!share_an_id(&one, &not), "{not:?}");
        }
        assert!(!share_an_id(&ids(&[("ref", " ")]), &ids(&[("ref", "")])), "nothing isn't an id");
    }

    #[test]
    fn a_search_matches_any_text_holding_what_was_typed_in_any_case() {
        let q = SearchQuery::new("Moon");
        assert!(q.matches(&[Some("The Blue Moonstone"), None]));
        assert!(q.matches(&[None, Some("half moon bay")]));
        assert!(!q.matches(&[Some("Sunrise"), None]));
        assert!(SearchQuery { q: String::new(), media_type: None }.matches(&[Some("anything")]));
    }

    #[test]
    fn a_month_is_its_first_day_to_its_last() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let range = |q: CalendarQuery| (q.start, q.end);
        assert_eq!(CalendarQuery::month(2028, 2).map(range), Some((d(2028, 2, 1), d(2028, 2, 29))));
        assert_eq!(CalendarQuery::month(2026, 12).map(range), Some((d(2026, 12, 1), d(2026, 12, 31))));
        assert_eq!(CalendarQuery::month(2026, 13), None);
    }

    #[test]
    fn calendar_entry_optional_fields() {
        let e: CalendarEntry = serde_json::from_str(
            r#"{"id":"1","media_type":"movie","title":"T","label":"L","at":"2026-12-01T00:00:00Z"}"#,
        )
        .unwrap();
        assert!(!e.all_day && !e.available && e.image.is_none());
    }

    #[test]
    fn a_search_result_is_an_item_with_a_flag() {
        let r: SearchResult = serde_json::from_value(json!({
            "id": "4031", "media_type": "movie", "title": "T", "in_library": true,
            "fields": {"year": 1999, "genre": ["Action"]}
        }))
        .unwrap();
        assert!(r.in_library && !r.item.available);
        assert_eq!(r.item.fields["year"], 1999);
    }

    #[test]
    fn unknown_request_statuses_are_tolerated() {
        let s: ItemStatus =
            serde_json::from_value(json!({"media_type": "book", "item_id": "1", "status": "teleported"})).unwrap();
        assert_eq!(s.status, RequestStatus::Unknown);
    }

    #[test]
    fn a_part_may_carry_its_number_counted_through_the_whole() {
        let p: ItemPart = serde_json::from_value(json!({
            "id": "s2e1", "label": "E01", "kind": "episode", "number": 1, "absolute": 13
        }))
        .unwrap();
        assert_eq!((p.number, p.absolute), (Some(1), Some(13)));
        let bare = serde_json::to_value(ItemPart { absolute: None, ..p }).unwrap();
        assert!(bare.get("absolute").is_none(), "none is left out: {bare}");
    }

    #[test]
    fn a_part_may_carry_its_own_image() {
        let p: ItemPart = serde_json::from_value(json!({
            "id": "s1", "label": "Season 1", "image": "plugin-image:art/Show/season01-poster.jpg"
        }))
        .unwrap();
        assert_eq!(p.image.as_deref(), Some("plugin-image:art/Show/season01-poster.jpg"));
        let bare = serde_json::to_value(ItemPart { image: None, ..p }).unwrap();
        assert!(bare.get("image").is_none(), "none is left out: {bare}");
    }

    #[test]
    fn item_58_and_23_fields_are_additive_and_round_trip() {
        let bare: Item = serde_json::from_value(json!({
            "id": "4031", "media_type": "movie", "title": "Orbit Line"
        }))
        .unwrap();
        assert!(bare.external_ids.is_empty() && bare.aliases.is_empty() && bare.parts.is_empty());
        assert_eq!(
            serde_json::to_value(&bare).unwrap(),
            json!({"id": "4031", "media_type": "movie", "title": "Orbit Line", "available": false})
        );

        let rich = Item {
            id: "4031".into(),
            media_type: "movie".into(),
            title: "Orbit Line".into(),
            external_ids: BTreeMap::from([("filmref".into(), "4031".into()), ("titleref".into(), "t0040310".into())]),
            aliases: vec![TitleAlias::new("オービットライン").lang("ja")],
            variants: vec!["hd".into(), "4k".into()],
            parts: vec![ItemPart {
                id: "s1".into(),
                label: "Season 1".into(),
                kind: Some("season".into()),
                number: Some(1),
                available: true,
                released: Some("1999-03-31".into()),
                parts: vec![],
                ..Default::default()
            }],
            artwork: BTreeMap::from([(ArtworkRole::Cover, "/api/v1/plugins/jf/images/1".into())]),
            sources: vec![ItemSource {
                plugin: "media-server".into(),
                item_id: "abc".into(),
                available: true,
                link: Some("http://jf/item/abc".into()),
                asset_types: vec!["video/*".into()],
            }],
            ..Default::default()
        };
        let back: Item = serde_json::from_value(serde_json::to_value(&rich).unwrap()).unwrap();
        assert_eq!(back, rich);

        // Files, the variants on hand, and parts numbered as written.
        let packed: Item = serde_json::from_value(json!({
            "id": "s", "media_type": "series", "title": "Lantern Hours", "available": true,
            "variants": ["hd", "4k"], "available_variants": ["hd"],
            "files": [{ "name": "Lantern.Hours.S01.1080p", "size_bytes": 9, "kind": "pack", "parts": ["s1e1", "s1e2"], "variant": "hd" }],
        }))
        .unwrap();
        assert_eq!(packed.available_variants, ["hd"]);
        assert_eq!(packed.files[0].parts, ["s1e1", "s1e2"]);
        assert_eq!(packed.files[0].kind.as_deref(), Some("pack"));
        let part = |text: &str| {
            let p = ItemPart::default().numbered(text);
            (p.number, p.position)
        };
        assert_eq!(part("3"), (Some(3), None));
        assert_eq!(part(" 1.5 "), (None, Some(1.5)));
        assert_eq!(part("Annual"), (None, None));
        assert_eq!(part("NaN"), (None, None));
        assert!(serde_json::to_value(Item::default()).unwrap().get("files").is_none(), "empty is left out");

        let st: ItemStatus = serde_json::from_value(json!({
            "media_type": "movie", "item_id": "4031", "variant": "4k", "parts": ["s1"],
            "status": "downloading", "progress": 42.5, "message": "2.1 GB left"
        }))
        .unwrap();
        assert_eq!(st.status, RequestStatus::Downloading);
        assert_eq!(st.item.variant.as_deref(), Some("4k"));
        assert_eq!(st.item.parts, vec!["s1"]);
        assert_eq!(st.progress, Some(42.5));

        assert_eq!(image_ref("/42/poster"), "plugin-image:42/poster");
        assert_eq!(parse_image_ref("plugin-image:42/poster"), Some("42/poster"));
        assert_eq!(parse_image_ref("https://example.com/a.jpg"), None);
    }
}
