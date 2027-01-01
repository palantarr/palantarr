//! What a library manager does with its titles: saying which parts of one
//! may be asked for (`request.parts`), removing them
//! (`media.remove`), discovering new ones (`discover`), progress
//! (`progress`) and sidecars (`sidecar.write`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::asks_for;

/// The lists `discover` knows: their ids, and their labels.
pub const DISCOVER_LISTS: [(&str, &str); 5] = [
    ("trending", "Trending"),
    ("popular", "Popular"),
    ("upcoming", "Upcoming"),
    ("recommended", "Recommended"),
    ("recent", "Recently added"),
];

/// `request.parts`: a title's parts, as they may be asked for by their ids
/// (`ItemRef`'s `parts`). None: it's asked for whole.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RequestParts {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<crate::ItemPart>,
}

/// `media.remove`: take a title, or a part of it, out of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaRemoveRequest {
    pub media_type: String,
    /// The title's id, as its provider gave it.
    pub item_id: String,
    /// Only this part of it (a season, ...), for a provider with parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Its files too (recycled, where the provider keeps a bin); kept if
    /// not asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delete_files: bool,
    /// Only this plugin is to act on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The removal request it carries out (not the title: that's
    /// `item_id`), who asked for it and who approved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requester: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_by: Option<String>,
}

super::about_title!(MediaRemoveRequest, crate::service::MEDIA_REMOVE);

#[cfg(any(feature = "plugin", feature = "wasm"))]
impl MediaRemoveRequest {
    /// Read from a call's payload for the plugin declared `plugin`, which
    /// keeps `media_types`: unreadable is a bad request, and one for another
    /// plugin or media type is unsupported.
    pub fn for_me(
        payload: serde_json::Value,
        plugin: &str,
        media_types: &[&str],
    ) -> Result<Self, crate::plugin::PluginError> {
        use crate::{AboutTitle, plugin::PluginError};
        let req = Self::from_payload(payload).map_err(PluginError::BadRequest)?;
        if !req.is_for(&crate::plugin::instance_id(plugin)) || !media_types.contains(&req.media_type.as_str()) {
            return Err(PluginError::Unsupported);
        }
        Ok(req)
    }
}

/// What a plugin took out for a [`MediaRemoveRequest`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TitleRemoved {
    pub item_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Its files went too.
    #[serde(default)]
    pub deleted_files: bool,
    /// Where they went, if the provider recycled them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recycled: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// `discover`: lists of titles to find something new in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DiscoverRequest {
    /// Only this list (one of [`DISCOVER_LISTS`]); all a provider has if
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// Only this media type's; all if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// At most this many in a list; the provider's default if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

impl DiscoverRequest {
    /// Read from a call's payload: none is everything. An unknown `list`
    /// is an error.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        let mut req: Self = if payload.is_null() {
            Self::default()
        } else {
            serde_json::from_value(payload).map_err(|e| format!("bad discover payload: {e}"))?
        };
        req.list = req.list.map(|l| l.trim().to_ascii_lowercase()).filter(|l| !l.is_empty());
        if let Some(l) = &req.list
            && !DISCOVER_LISTS.iter().any(|(id, _)| id == l)
        {
            let ids: Vec<&str> = DISCOVER_LISTS.iter().map(|(id, _)| *id).collect();
            return Err(format!("unsupported discover list {l:?}; expected one of {}", ids.join(", ")));
        }
        Ok(req)
    }

    /// Whether `media_type` is asked for (a blank ask is all).
    pub fn wants_media(&self, media_type: &str) -> bool {
        asks_for(self.media_type.as_deref(), Some(media_type))
    }

    /// Whether list `id` is asked for.
    pub fn wants_list(&self, id: &str) -> bool {
        self.list.as_deref().is_none_or(|l| l == id)
    }

    /// Those of a provider's `lists` asked for, when it has one of the
    /// `media_types` asked for; otherwise none.
    pub fn lists<'a>(&self, lists: &[&'a str], media_types: &[&str]) -> Vec<&'a str> {
        if !media_types.iter().any(|mt| self.wants_media(mt)) {
            return vec![];
        }
        lists.iter().copied().filter(|l| self.wants_list(l)).collect()
    }

    /// How many a list holds: as asked, else `default`; from 1 to `max`.
    pub fn limit_or(&self, default: usize, max: usize) -> usize {
        self.limit.unwrap_or(default).clamp(1, max)
    }
}

/// The answer to `discover`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Discovered {
    #[serde(default)]
    pub lists: Vec<DiscoverList>,
    /// What it answers without: a list its upstream didn't give, as its
    /// error, shown beside the lists it did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<String>,
}

impl Discovered {
    /// The lists `reads` (each by its name) gave, and each that failed as
    /// `"{name}: {error}"` beside them; the first error when none was read.
    pub fn read<E: std::fmt::Display>(
        reads: impl IntoIterator<Item = (impl std::fmt::Display, Result<DiscoverList, E>)>,
    ) -> Result<Self, E> {
        let (mut found, mut failed) = (Discovered::default(), None);
        for (name, read) in reads {
            match read {
                Ok(list) => found.lists.push(list),
                Err(e) => {
                    found.failures.push(format!("{name}: {e}"));
                    failed = failed.or(Some(e));
                }
            }
        }
        match failed {
            Some(e) if found.lists.is_empty() => Err(e),
            _ => Ok(found),
        }
    }
}

/// One of `discover`'s lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DiscoverList {
    /// One of [`DISCOVER_LISTS`]: lists of the same id merge.
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub items: Vec<DiscoverItem>,
}

/// A title in a `discover` list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DiscoverItem {
    pub id: String,
    pub media_type: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// What it's known as elsewhere: titles sharing one merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub in_library: bool,
    /// The youngest age it suits, where its plugin says: what the policies
    /// go by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<crate::ContentRating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl From<crate::Item> for DiscoverItem {
    /// An item as a list shows it: its `year` field as its year, and in the
    /// library if it's available.
    fn from(item: crate::Item) -> Self {
        DiscoverItem {
            year: item.year(),
            id: item.id,
            media_type: item.media_type,
            title: item.title,
            subtitle: item.subtitle,
            overview: item.overview,
            image: item.image,
            external_ids: item.external_ids,
            in_library: item.available,
            content_rating: item.content_rating,
            link: item.link,
        }
    }
}

/// Longest a [`ProgressUpdate::cursor`] may be, in bytes.
const CURSOR_MAX_BYTES: usize = 1024;
/// The ids a place says its item has at most, and the bytes of each part.
const PLACE_IDS_MAX: usize = 32;
const PLACE_ID_MAX_BYTES: usize = 256;

/// What's wrong with a place someone got to, if anything: a `position`
/// outside `0.0..=1.0`, or a `cursor` too long or with a control character.
pub(crate) fn place_problems(position: Option<f64>, cursor: Option<&str>) -> Option<&'static str> {
    if position.is_some_and(|p| !p.is_finite() || !(0.0..=1.0).contains(&p)) {
        return Some("position must be a finite number between 0.0 and 1.0");
    }
    let cursor = cursor.unwrap_or_default();
    if cursor.len() > CURSOR_MAX_BYTES {
        return Some("cursor exceeds maximum length (1024 bytes)");
    }
    if cursor.chars().any(char::is_control) {
        return Some("cursor must not contain control characters");
    }
    None
}

/// `progress`: the titles to answer about, of a media type; everything a
/// provider has if none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProgressQuery {
    /// Only this media type's; all if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Only these titles, by `item_id`; all if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<String>>,
    /// Only titles taken up: finished, partway through, or ever begun. A
    /// provider reads only those, where what it asks can tell them apart.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taken_up: bool,
}

impl ProgressQuery {
    /// One title of `media_type`.
    pub fn one(media_type: &str, item_id: &str) -> Self {
        ProgressQuery {
            media_type: Some(media_type.to_owned()),
            items: Some(vec![item_id.to_owned()]),
            taken_up: false,
        }
    }

    /// Every title taken up.
    pub fn taken_up() -> Self {
        ProgressQuery { taken_up: true, ..Default::default() }
    }

    /// Read from a call's payload: an object, or nothing for everything.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        match payload {
            serde_json::Value::Null => Ok(Self::default()),
            serde_json::Value::Object(_) => {
                serde_json::from_value(payload).map_err(|e| format!("bad progress payload: {e}"))
            }
            _ => Err("progress payload must be an object or null".into()),
        }
    }

    /// The titles asked for, if only some are.
    pub fn items(&self) -> Option<&[String]> {
        self.items.as_deref()
    }

    /// Whether `item` is one asked for.
    pub fn wants(&self, item: &ProgressItem) -> bool {
        asks_for(self.media_type.as_deref(), Some(&item.media_type))
            && self.items().is_none_or(|ids| ids.contains(&item.item_id))
            && (!self.taken_up || item.taken_up())
    }
}

/// The answer to `progress`: how far people got with titles, watched,
/// read or listened to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Progress {
    #[serde(default)]
    pub items: Vec<ProgressItem>,
}

impl Progress {
    /// Only what `query` asks for.
    pub fn only(mut self, query: &ProgressQuery) -> Self {
        self.items.retain(|i| query.wants(i));
        self
    }

    /// Each plugin's answer to `query`, what it asked for alone, as one
    /// list: the latest taken up first, then by plugin.
    pub fn merged(
        answers: impl IntoIterator<Item = (String, Progress)>,
        query: &ProgressQuery,
    ) -> Vec<crate::FromPlugin<ProgressItem>> {
        let mut items: Vec<_> = answers
            .into_iter()
            .flat_map(|(plugin, p)| {
                p.only(query).items.into_iter().map(move |item| crate::FromPlugin { plugin: plugin.clone(), item })
            })
            .collect();
        items.sort_by(|a, b| b.item.last_at.cmp(&a.item.last_at).then_with(|| a.plugin.cmp(&b.plugin)));
        items
    }
}

/// A title, how far it got and when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProgressItem {
    pub item_id: String,
    pub media_type: String,
    pub title: String,
    /// Got to the end.
    #[serde(default)]
    pub finished: bool,
    /// How far, from 0 to 1, into one started and not finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// Opaque viewer-defined position token (e.g. page number, CFI, seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Times taken up.
    #[serde(default)]
    pub count: u64,
    /// Last taken up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

impl ProgressItem {
    /// Whether anything says it was ever begun, wherever that left it.
    pub fn taken_up(&self) -> bool {
        let begun = self.cursor.is_some() || self.count > 0 || self.last_at.is_some();
        begun || self.finished || self.position.is_some()
    }

    /// Taken up and not finished: past its start, or with no position said,
    /// taken up at all.
    pub fn in_progress(&self) -> bool {
        !self.finished && self.position.map_or_else(|| self.taken_up(), |p| p > 0.0)
    }
}

/// Payload for `progress.write`: record a user's playback or reading position.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProgressUpdate {
    /// The server says which item it is, to a plugin, from the address the
    /// place was saved at: a viewer needn't.
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub media_type: String,
    /// Got to the end.
    #[serde(default)]
    pub finished: bool,
    /// Fraction in `0.0..=1.0`, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// Opaque viewer-defined position token (e.g. page number, CFI, seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// When they got there: before now for a place reached offline and sent
    /// on. Now, if none; the server always says it to a plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl ProgressUpdate {
    /// What's wrong with it, if anything: a `position` outside `0.0..=1.0`,
    /// a `cursor` too long or with a control character, or more or longer
    /// `external_ids` than a title has.
    pub fn problems(&self) -> Option<&'static str> {
        let long = |id: &String| id.len() > PLACE_ID_MAX_BYTES;
        if self.external_ids.len() > PLACE_IDS_MAX || self.external_ids.iter().any(|(s, v)| long(s) || long(v)) {
            return Some("external_ids exceeds its maximum (32 of them, 256 bytes each)");
        }
        place_problems(self.position, self.cursor.as_deref())
    }
}

impl ProgressItem {
    /// `done` of `of` as a [`ProgressItem::position`]: only for one
    /// started and not finished.
    pub fn partly(done: f64, of: f64) -> Option<f64> {
        (of > 0.0 && done > 0.0 && done < of).then(|| done / of)
    }
}

/// `sidecar.write`: the files beside a title, in its folder: its details
/// (written when it has a title) and its artwork.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SidecarWriteRequest {
    /// The title's folder, under the shared media root.
    pub dir: String,
    /// The details file's name; the kind's usual one if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// What it is (`movie`, `tvshow`, `book`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork: Vec<Artwork>,
    /// Replace files already there; the writer's setting if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
}

/// A title's image: its role (`poster`, `backdrop`, ...) and where to
/// fetch it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Artwork {
    pub role: String,
    pub url: String,
}

/// The answer to `sidecar.write`: each file written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SidecarsWritten {
    pub files: Vec<SidecarFile>,
}

/// A file `sidecar.write` wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SidecarFile {
    pub path: String,
    pub filename: String,
    pub bytes: usize,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::AboutTitle;

    #[test]
    fn discover_answers_the_lists_read_and_says_which_failed() {
        let list = |id: &str| DiscoverList { id: id.into(), label: id.into(), items: vec![] };
        let read =
            Discovered::read([("trending", Ok(list("trending"))), ("popular", Err("503")), ("upcoming", Err("500"))]);
        assert_eq!(
            read,
            Ok(Discovered {
                lists: vec![list("trending")],
                failures: vec!["popular: 503".into(), "upcoming: 500".into()]
            })
        );
        // None read: the first failure is the answer's.
        assert_eq!(
            Discovered::read([("trending", Err("503")), ("popular", Err::<DiscoverList, _>("500"))]),
            Err("503")
        );
        // None asked: nothing, and nothing failed.
        assert_eq!(Discovered::read(Vec::<(&str, Result<DiscoverList, &str>)>::new()), Ok(Discovered::default()));
    }

    #[test]
    fn how_far_is_a_fraction_of_one_started_and_not_finished() {
        assert_eq!(ProgressItem::partly(3.0, 12.0), Some(0.25));
        assert_eq!(ProgressItem::partly(0.0, 12.0), None, "not started");
        assert_eq!(ProgressItem::partly(12.0, 12.0), None, "finished");
        assert_eq!(ProgressItem::partly(13.0, 12.0), None);
        assert_eq!(ProgressItem::partly(1.0, 0.0), None, "no length known");
    }

    fn progressed(id: &str, media_type: &str, hour: Option<u32>) -> ProgressItem {
        use chrono::TimeZone;
        ProgressItem {
            item_id: id.into(),
            media_type: media_type.into(),
            title: id.into(),
            last_at: hour.map(|h| chrono::Utc.with_ymd_and_hms(2026, 12, 9, h, 0, 0).unwrap()),
            ..Default::default()
        }
    }

    #[test]
    fn a_progress_query_asks_for_these_titles_of_this_type_or_everything() {
        let all = ProgressQuery::from_payload(serde_json::Value::Null).unwrap();
        assert_eq!(all, ProgressQuery::default());
        assert!(all.wants(&progressed("b1", "book", None)) && all.items().is_none());
        assert_eq!(ProgressQuery::from_payload(json!({})).unwrap(), all);
        assert!(ProgressQuery::from_payload(json!([])).is_err(), "an object or nothing");

        let one = ProgressQuery::from_payload(json!({ "media_type": "book", "items": ["b1"] })).unwrap();
        assert_eq!(one.items(), Some(&["b1".to_owned()][..]));
        assert!(one.wants(&progressed("b1", "book", None)));
        assert!(!one.wants(&progressed("b2", "book", None)), "another title");
        assert!(!one.wants(&progressed("b1", "film", None)), "another media type");
        assert!(!ProgressQuery::one("book", "b1").wants(&progressed("b2", "book", None)));
        assert_eq!(serde_json::to_value(ProgressQuery::default()).unwrap(), json!({}));

        // Taken up: whatever says so. One opened at its start is, though not in progress.
        assert_eq!(serde_json::to_value(ProgressQuery::taken_up()).unwrap(), json!({ "taken_up": true }));
        let untouched = progressed("b1", "book", None);
        assert!(!ProgressQuery::taken_up().wants(&untouched));
        for begun in [
            ProgressItem { finished: true, ..untouched.clone() },
            ProgressItem { position: Some(0.0), ..untouched.clone() },
            ProgressItem { cursor: Some("p-3".into()), ..untouched.clone() },
            ProgressItem { count: 1, ..untouched },
            progressed("b1", "book", Some(9)),
        ] {
            assert!(ProgressQuery::taken_up().wants(&begun), "{begun:?}");
        }

        let answer = Progress { items: vec![progressed("b1", "book", None), progressed("b2", "book", None)] };
        assert_eq!(answer.clone().only(&one).items, [progressed("b1", "book", None)]);
        assert_eq!(answer.clone().only(&all), answer);
    }

    #[test]
    fn merged_progress_is_what_was_asked_latest_first_then_by_plugin() {
        let asked = ProgressQuery::one("book", "b1");
        let answers = vec![
            (
                "b".to_owned(),
                Progress { items: vec![progressed("b1", "book", Some(9)), progressed("b2", "book", Some(23))] },
            ),
            ("a".to_owned(), Progress { items: vec![progressed("b1", "book", Some(9))] }),
            (
                "c".to_owned(),
                Progress { items: vec![progressed("b1", "book", Some(12)), progressed("b1", "book", None)] },
            ),
        ];
        let merged = Progress::merged(answers, &asked);
        let order: Vec<(&str, Option<u32>)> =
            merged.iter().map(|m| (m.plugin.as_str(), m.item.last_at.map(|at| chrono::Timelike::hour(&at)))).collect();
        assert_eq!(order, [("c", Some(12)), ("a", Some(9)), ("b", Some(9)), ("c", None)]);
    }

    #[test]
    fn a_progress_update_is_a_fraction_a_short_printable_cursor_and_a_titles_ids() {
        let at = |position: Option<f64>, cursor: Option<&str>| ProgressUpdate {
            position,
            cursor: cursor.map(str::to_owned),
            ..Default::default()
        };
        assert_eq!(at(Some(0.5), Some("chapter-11")).problems(), None);
        assert_eq!(at(None, None).problems(), None);
        assert_eq!(at(Some(0.0), None).problems(), None);
        assert_eq!(at(Some(1.0), None).problems(), None);
        for bad in [1.5, -0.1, f64::NAN, f64::INFINITY] {
            assert!(at(Some(bad), None).problems().is_some(), "{bad}");
        }
        assert!(at(None, Some(&"x".repeat(1025))).problems().is_some(), "too long");
        assert_eq!(at(None, Some(&"x".repeat(1024))).problems(), None);
        assert!(at(None, Some("line1\nline2")).problems().is_some(), "a control character");
        let ids = |many: usize, long: usize| ProgressUpdate {
            external_ids: (0..many).map(|n| (n.to_string(), "x".repeat(long))).collect(),
            ..Default::default()
        };
        assert_eq!(ids(32, 256).problems(), None);
        assert!(ids(33, 1).problems().is_some() && ids(1, 257).problems().is_some(), "more than a title has");
    }

    #[test]
    fn a_removal_names_its_title_by_item_id_not_its_own_id() {
        let req = MediaRemoveRequest::from_payload(json!({
            "id": "rm-1", "media_type": "film", "item_id": " 4031 ", "plugin": "", "part": " "
        }))
        .unwrap();
        assert_eq!((req.item_id.as_str(), req.id.as_deref()), ("4031", Some("rm-1")));
        assert_eq!((req.part.as_deref(), req.delete_files), (None, false));
        assert!(req.is_for("anyone"));
        let only = MediaRemoveRequest { plugin: Some("films-a".into()), ..req };
        assert!(only.is_for("films-a") && !only.is_for("films-b"));
        assert!(MediaRemoveRequest::from_payload(json!({ "media_type": "film", "item_id": " " })).is_err());
        assert!(MediaRemoveRequest::from_payload(json!({ "media_type": "film" })).is_err());
    }

    #[cfg(feature = "plugin")]
    #[test]
    fn a_removal_for_me_names_me_or_no_one_and_a_media_type_i_keep() {
        use crate::plugin::PluginError;
        let asked = |v| MediaRemoveRequest::for_me(v, "films-a", &["film", "short"]);
        assert_eq!(asked(json!({ "media_type": "short", "item_id": "1" })).unwrap().item_id, "1");
        assert!(asked(json!({ "media_type": "film", "item_id": "1", "plugin": "films-a" })).is_ok());
        let unsupported = |r: Result<_, _>| matches!(r, Err(PluginError::Unsupported));
        assert!(unsupported(asked(json!({ "media_type": "book", "item_id": "1" }))));
        assert!(unsupported(asked(json!({ "media_type": "film", "item_id": "1", "plugin": "films-b" }))));
        assert!(matches!(asked(json!({ "media_type": "film" })), Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn discover_takes_the_lists_it_knows_and_a_providers_limit() {
        assert!(DiscoverRequest::from_payload(json!({ "list": "lately" })).is_err());
        let req =
            DiscoverRequest::from_payload(json!({ "list": " Trending ", "media_type": "film", "limit": 99 })).unwrap();
        assert!(req.wants_list("trending") && !req.wants_list("recent"));
        assert!(req.wants_media("film") && !req.wants_media("book"));
        assert_eq!(req.limit_or(20, 50), 50);
        let all = DiscoverRequest::from_payload(serde_json::Value::Null).unwrap();
        assert!(all.wants_list("recent") && all.wants_media("book"));
        assert_eq!(all.limit_or(12, 30), 12);
        assert_eq!(all.lists(&["recent", "trending"], &["book"]), ["recent", "trending"]);
        assert_eq!(req.lists(&["recent", "trending"], &["film"]), ["trending"]);
        assert!(req.lists(&["recent", "trending"], &["book"]).is_empty());

        let mut item = crate::Item {
            id: "4031".into(),
            media_type: "film".into(),
            title: "Orbit Line".into(),
            ..Default::default()
        };
        item.fields.insert("year".into(), json!(2001));
        item.content_rating = crate::ContentRating::of(None, Some(16));
        let shown = DiscoverItem::from(item);
        assert_eq!(shown.content_rating.as_ref().and_then(|r| r.min_age), Some(16), "for the policies");
        assert_eq!((shown.id.as_str(), shown.year, shown.in_library), ("4031", Some(2001), false));
    }
}
