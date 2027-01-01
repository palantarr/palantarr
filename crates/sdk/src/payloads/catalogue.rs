//! A metadata catalogue: search, lookup, titles by tag and export
//! (`catalogue.search`, `catalogue.lookup`, `catalogue.tagged`,
//! `catalogue.export`), and
//! importing a library (`library.import`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::asks_for;

/// `$t`'s `wants_media` and `limit_or`, by its `media_type` and `limit`.
macro_rules! asks_media_and_limit {
    ($t:ty) => {
        impl $t {
            /// Whether it asks for `media_type` (it names none, or that one).
            pub fn wants_media(&self, media_type: &str) -> bool {
                asks_for(self.media_type.as_deref(), Some(media_type))
            }

            /// The limit asked for, or `default`; at most `max`.
            pub fn limit_or(&self, default: usize, max: usize) -> usize {
                self.limit.unwrap_or(default).clamp(1, max)
            }
        }
    };
}
asks_media_and_limit!(CatalogueSearchRequest);
asks_media_and_limit!(CatalogueTaggedRequest);

/// `catalogue.search`: titles a catalogue knows by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueSearchRequest {
    pub query: String,
    /// Only this media type; any if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

impl CatalogueSearchRequest {
    /// Read from a call's payload.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        serde_json::from_value(payload).map_err(|e| format!("bad catalogue.search payload: {e}"))
    }
}

/// The answer to `catalogue.search`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueResults {
    #[serde(default)]
    pub items: Vec<CatalogueTitle>,
}

/// `catalogue.lookup`: one title, by the catalogue's id or another's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueLookupRequest {
    /// The catalogue's own id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Other catalogues' ids, for one that can match by them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

impl CatalogueLookupRequest {
    /// Read from a call's payload; a blank id is none.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        let mut req: Self =
            serde_json::from_value(payload).map_err(|e| format!("bad catalogue.lookup payload: {e}"))?;
        req.id = req.id.map(|i| i.trim().to_owned()).filter(|i| !i.is_empty());
        Ok(req)
    }

    /// Whether it asks for `media_type` (it names none, or that one).
    pub fn wants_media(&self, media_type: &str) -> bool {
        asks_for(self.media_type.as_deref(), Some(media_type))
    }
}

/// `catalogue.tagged`: the titles a catalogue knows carrying a tag, a
/// prefix (a `tags` field's id, such as `director` or `studio`) and its
/// value, as its items carry them. Answered with [`CatalogueResults`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueTaggedRequest {
    pub prefix: String,
    pub value: String,
    /// Only this media type; any if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Only titles out on or after this date, or not dated yet; all if
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<chrono::NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

impl CatalogueTaggedRequest {
    /// Read from a call's payload: the prefix lower-cased, both trimmed,
    /// and each required.
    pub fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        let mut req: Self =
            serde_json::from_value(payload).map_err(|e| format!("bad catalogue.tagged payload: {e}"))?;
        req.prefix = req.prefix.trim().to_lowercase();
        req.value = req.value.trim().to_owned();
        if req.prefix.is_empty() || req.value.is_empty() {
            return Err("prefix and value are required".into());
        }
        Ok(req)
    }

    /// Whether a title released on `date` (a date, or a year) is one it
    /// keeps: not before [`Self::since`]. An undated one is still to come.
    pub fn keeps(&self, date: Option<&str>) -> bool {
        use chrono::Datelike;
        let (Some(since), Some(date)) = (self.since, date) else {
            return true;
        };
        match date.trim().get(..10).and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) {
            Some(day) => day >= since,
            None => crate::year_of(date).is_none_or(|y| y >= since.year()),
        }
    }
}

/// The answer to `catalogue.lookup`: none if it doesn't know the title.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueLookup {
    pub item: Option<CatalogueTitle>,
}

/// A title as a catalogue describes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueTitle {
    pub id: String,
    pub media_type: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// First released (a date).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// An `Item`'s `genre` field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    /// Out of 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    /// In minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The youngest age it suits, where the catalogue says: what the
    /// policies go by while no one holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<crate::ContentRating>,
    #[serde(default)]
    pub external_ids: BTreeMap<String, String>,
    /// Its other names (alternate, localised, as released), an `Item`'s
    /// `aliases`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<crate::TitleAlias>,
    /// Its parts, each one's `label` its own title: its place is its
    /// `number`, and whoever shows it or names its file puts the two
    /// together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<crate::ItemPart>,
    /// Anything else it says, by name, as an `Item`'s fields.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, serde_json::Value>,
}

impl From<CatalogueTitle> for crate::Item {
    fn from(t: CatalogueTitle) -> Self {
        let mut fields = t.fields;
        if !t.genres.is_empty() {
            fields.insert("genre".into(), serde_json::json!(t.genres));
        }
        let named = [
            ("year", t.year.map(|v| serde_json::json!(v))),
            ("rating", t.rating.map(|v| serde_json::json!(v))),
            ("release_date", t.release_date.map(|v| serde_json::json!(v))),
            ("runtime", t.runtime.map(|v| serde_json::json!(v))),
            ("status", t.status.map(|v| serde_json::json!(v))),
        ];
        for (name, value) in named {
            if let Some(v) = value {
                fields.insert(name.into(), v);
            }
        }
        crate::Item {
            id: t.id,
            media_type: t.media_type,
            title: t.title,
            subtitle: t.subtitle,
            overview: t.overview,
            image: t.image,
            link: t.link,
            fields,
            content_rating: t.content_rating,
            external_ids: t.external_ids,
            aliases: t.aliases,
            parts: t.parts,
            ..Default::default()
        }
    }
}

/// `catalogue.export`: everything a manager keeps of a media type, for
/// another to import (moving from one manager to another).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueExportRequest {
    /// The media type wanted; the provider's own if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

impl CatalogueExportRequest {
    /// Whether `media_type` is asked for (a blank ask is all).
    pub fn wants_media(&self, media_type: &str) -> bool {
        asks_for(self.media_type.as_deref(), Some(media_type))
    }
}

/// `library.import`: take on the library another manager exports
/// (`catalogue.export`) for the importer's media type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryImportRequest {
    /// The plugin to import from; needed only when several export the
    /// media type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Works out what would change without changing it.
    #[serde(default)]
    pub dry_run: bool,
    /// The other manager's profile names to the importer's profile ids;
    /// a name not here maps to the profile it names or its resolution
    /// suggests.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profile_map: BTreeMap<String, String>,
    /// The profile for a title whose own matches none; the importer's
    /// default if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
}

/// The answer to `library.import`: what it did, or (dry) would do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryImportReport {
    pub dry_run: bool,
    /// The plugin it came from.
    pub from: String,
    pub total: usize,
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Titles with no title, left out.
    pub skipped: usize,
    pub titles: Vec<ImportedTitle>,
}

/// One title in a [`LibraryImportReport`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ImportedTitle {
    /// Its id with the importer.
    pub id: String,
    pub title: String,
    pub action: ImportAction,
    /// The importer's profile it was given.
    pub profile: String,
    /// Its parts (a series' episodes), and of those, how many are on disk.
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub parts: usize,
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub parts_on_disk: usize,
}

/// What an import did with a title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ImportAction {
    Created,
    Updated,
    Unchanged,
}

/// The answer to `catalogue.export`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogueExport {
    #[serde(default)]
    pub titles: Vec<ExportedTitle>,
}

/// One title a manager keeps, as another can take it on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportedTitle {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    /// Out of 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    /// A poster a browser can load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// When it came out where it can be had (a date).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    /// Cross-plugin identifiers, as on an `Item`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// Whether it's being watched for releases.
    #[serde(default)]
    pub monitored: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The name of the quality profile it was kept under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Where it stands, such as `continuing` or `ended` for what's still
    /// coming out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The folder it's kept in, as the manager names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Anything else it says, by name, as an `Item`'s fields.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, serde_json::Value>,
    /// Its file, where it is one file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<ExportedFile>,
    /// Its parts, such as seasons and their episodes, each with its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ExportedPart>,
}

/// A part of an exported title: a season, an episode, a disc.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportedPart {
    /// What it is (`season`, `episode`), as an `ItemPart` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub monitored: bool,
    /// When it first came out (RFC 3339 or a date).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<ExportedFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ExportedPart>,
}

/// A file a title or part is kept as.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExportedFile {
    /// Its path, relative to its title's `folder` where it has one.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The quality's name, such as `Bluray-1080p`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    /// Such as `1080p`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_library_import_is_asked_and_answered_the_same_for_any_medium() {
        let asked: LibraryImportRequest = serde_json::from_value(json!({ "dry_run": true })).unwrap();
        assert_eq!((asked.from, asked.dry_run, asked.profile_map.len(), asked.default_profile), (None, true, 0, None));
        let report = LibraryImportReport {
            dry_run: false,
            from: "films-a".into(),
            total: 2,
            created: 1,
            skipped: 1,
            titles: vec![ImportedTitle {
                id: "4031".into(),
                title: "Orbit Line".into(),
                action: ImportAction::Created,
                profile: "hd".into(),
                parts: 0,
                parts_on_disk: 0,
            }],
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            json!({ "dry_run": false, "from": "films-a", "total": 2, "created": 1, "updated": 0, "unchanged": 0,
                    "skipped": 1, "titles": [{ "id": "4031", "title": "Orbit Line", "action": "created", "profile": "hd" }] })
        );
    }

    #[test]
    fn a_tagged_ask_names_a_prefix_and_a_value_and_keeps_what_is_since() {
        let asked = CatalogueTaggedRequest::from_payload(json!({
            "prefix": " Director ", "value": " Ada Vance ", "media_type": "film", "since": "2026-01-01"
        }))
        .unwrap();
        assert_eq!((asked.prefix.as_str(), asked.value.as_str()), ("director", "Ada Vance"));
        assert!(asked.wants_media("film") && !asked.wants_media("book"));
        assert_eq!(asked.limit_or(20, 50), 20);
        // Since a date: a title out on or after it, or not dated yet.
        assert!(asked.keeps(Some("2026-01-01")) && asked.keeps(Some("2027-05-02")) && asked.keeps(None));
        assert!(!asked.keeps(Some("2025-12-31")) && asked.keeps(Some("2026")), "a year alone isn't before it");
        let any = CatalogueTaggedRequest::from_payload(json!({ "prefix": "genre", "value": "Horror" })).unwrap();
        assert!(any.keeps(Some("1922-03-04")) && any.wants_media("book"));
        assert_eq!(serde_json::to_value(&any).unwrap(), json!({ "prefix": "genre", "value": "Horror" }));
        for bad in [json!({ "prefix": "genre", "value": " " }), json!({ "prefix": "", "value": "x" }), json!({})] {
            assert!(CatalogueTaggedRequest::from_payload(bad.clone()).is_err(), "{bad}");
        }
        let since = CatalogueTaggedRequest::from_payload(json!({ "prefix": "genre", "value": "x", "since": "soon" }));
        assert!(since.is_err(), "a since that isn't a date");
    }

    #[test]
    fn a_catalogue_title_becomes_an_item_with_its_figures_as_fields() {
        let title: CatalogueTitle = serde_json::from_value(json!({
            "id": "7", "media_type": "film", "title": "A", "year": 1999, "rating": 8.5,
            "genres": ["Drama"], "fields": { "edition": "cut" }
        }))
        .unwrap();
        let item = crate::Item::from(title);
        assert_eq!((item.id.as_str(), item.title.as_str(), item.available), ("7", "A", false));
        assert_eq!(
            serde_json::to_value(&item.fields).unwrap(),
            json!({ "year": 1999, "rating": 8.5, "genre": ["Drama"], "edition": "cut" })
        );
        let looked: CatalogueLookup = serde_json::from_value(json!({ "item": null })).unwrap();
        assert!(looked.item.is_none());
        let asked = CatalogueLookupRequest::from_payload(json!({ "id": " ", "media_type": "film" })).unwrap();
        assert_eq!(asked.id, None);
        assert!(asked.wants_media("film") && !asked.wants_media("book"));
    }

    #[test]
    fn a_catalogue_titles_other_names_are_its_items_aliases() {
        let title: CatalogueTitle = serde_json::from_value(json!({
            "id": "7", "media_type": "film", "title": "Orbit Line",
            "aliases": [{ "title": "Orbitlinie", "lang": "de" }, { "title": "Orbit-Line" }]
        }))
        .unwrap();
        let item = crate::Item::from(title.clone());
        assert_eq!(
            item.aliases,
            [crate::TitleAlias::new("Orbitlinie").lang("de"), crate::TitleAlias::new("Orbit-Line")]
        );
        let bare = serde_json::to_value(CatalogueTitle { aliases: vec![], ..title }).unwrap();
        assert!(bare.get("aliases").is_none(), "none is left out: {bare}");
    }

    #[test]
    fn an_export_reads_what_it_has_and_defaults_the_rest() {
        let e: CatalogueExport = serde_json::from_value(json!({ "titles": [
            { "title": "Orbit Line", "year": 2001, "external_ids": { "filmref": "4031" },
              "file": { "path": "Orbit Line (2001)/Orbit.Line.mkv", "quality": "Bluray-1080p" } },
            { "title": "Lantern Hours", "parts": [{ "kind": "season", "number": 1,
              "parts": [{ "kind": "episode", "number": 2, "file": { "path": "S01/E02.mkv" } }] }] }
        ] }))
        .unwrap();
        assert_eq!(e.titles[0].file.as_ref().unwrap().quality.as_deref(), Some("Bluray-1080p"));
        assert!(!e.titles[0].monitored && e.titles[0].parts.is_empty());
        assert_eq!(e.titles[1].parts[0].parts[0].file.as_ref().unwrap().path, "S01/E02.mkv");
        let back = serde_json::to_value(&e.titles[1]).unwrap();
        assert!(back.get("file").is_none() && back.get("tags").is_none(), "{back}");
    }
}
