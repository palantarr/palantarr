//! Plex's answers, as the plugin reads them, and what a title's metadata
//! says: its ids, poster, media type and watch link.

use std::collections::BTreeMap;

use chrono::DateTime;
use palantarr_media_server::video::Title;
use palantarr_sdk::image_ref;
use palantarr_titles::media_type::{MOVIE, SERIES};
use serde::Deserialize;

/// A section's hubs that aren't recommendations: what's just added (the
/// `recent` list) and what's started or watched.
const NOT_RECOMMENDATIONS: [&str; 5] = ["recentlyadded", "inprogress", "ondeck", "continuewatching", "recentlyviewed"];

#[derive(Deserialize)]
pub(crate) struct Envelope<T> {
    #[serde(rename = "MediaContainer")]
    pub(crate) container: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerRoot {
    #[serde(default)]
    pub(crate) friendly_name: String,
    #[serde(default)]
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) machine_identifier: String,
}

#[derive(Deserialize)]
pub(crate) struct Sections {
    #[serde(rename = "Directory", default)]
    pub(crate) directories: Vec<SectionDir>,
}

#[derive(Deserialize)]
pub struct SectionDir {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    /// The folders it holds.
    #[serde(rename = "Location", default)]
    pub(crate) locations: Vec<SectionLocation>,
}

#[derive(Deserialize)]
pub struct SectionLocation {
    pub(crate) path: String,
}

#[derive(Deserialize)]
pub(crate) struct MetadataList {
    #[serde(rename = "totalSize")]
    pub(crate) total_size: Option<i64>,
    #[serde(default)]
    pub(crate) size: Option<i64>,
    #[serde(rename = "Metadata", default)]
    pub(crate) metadata: Vec<PlexMeta>,
}

#[derive(Deserialize)]
pub(crate) struct HubList {
    #[serde(rename = "Hub", default)]
    pub(crate) hubs: Vec<Hub>,
}

#[derive(Deserialize)]
pub(crate) struct Hub {
    /// What it is (`movie.recentlyadded.1`, `tv.ondeck.2`, `movie.recentlyreleased.1`).
    #[serde(rename = "hubIdentifier", default)]
    identifier: String,
    #[serde(rename = "Metadata", default)]
    pub(crate) metadata: Vec<PlexMeta>,
}

impl Hub {
    pub(crate) fn recommends(&self) -> bool {
        let id = self.identifier.to_ascii_lowercase();
        !NOT_RECOMMENDATIONS.iter().any(|n| id.contains(n))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlexMeta {
    pub(crate) rating_key: String,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) title: String,
    pub(crate) year: Option<i32>,
    pub(crate) summary: Option<String>,
    pub(crate) content_rating: Option<String>,
    pub(crate) rating: Option<f64>,
    pub(crate) audience_rating: Option<f64>,
    pub(crate) duration: Option<i64>,
    pub(crate) studio: Option<String>,
    pub(crate) added_at: Option<i64>,
    pub(crate) thumb: Option<String>,
    pub(crate) art: Option<String>,
    #[serde(rename = "Genre", default)]
    pub(crate) genres: Vec<Tag>,
    #[serde(rename = "Director", default)]
    directors: Vec<Tag>,
    #[serde(rename = "Writer", default)]
    writers: Vec<Tag>,
    /// Its cast: the listing names its top-billed few.
    #[serde(rename = "Role", default)]
    roles: Vec<Tag>,
    #[serde(rename = "Collection", default)]
    collections: Vec<Tag>,
    #[serde(rename = "Guid", default)]
    guids: Vec<PlexGuid>,
    #[serde(default)]
    pub(crate) view_count: Option<u64>,
    #[serde(default)]
    pub(crate) viewed_leaf_count: Option<u64>,
    #[serde(default)]
    pub(crate) leaf_count: Option<u64>,
    #[serde(default)]
    pub(crate) last_viewed_at: Option<i64>,
    /// How far into it, in milliseconds.
    #[serde(default)]
    pub(crate) view_offset: Option<i64>,
    #[serde(rename = "Media", default)]
    pub(crate) media: Vec<PlexMedia>,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlexMedia {
    #[serde(rename = "Part", default)]
    pub(crate) parts: Vec<PlexPart>,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlexPart {
    #[serde(default)]
    pub(crate) key: Option<String>,
    #[serde(default)]
    pub(crate) file: Option<String>,
    #[serde(default)]
    pub(crate) container: Option<String>,
    #[serde(default)]
    pub(crate) size: Option<u64>,
    #[serde(rename = "Stream", default)]
    pub(crate) streams: Vec<PlexStream>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlexStream {
    #[serde(default)]
    pub(crate) stream_type: Option<i32>,
    #[serde(default)]
    pub(crate) key: Option<String>,
    #[serde(default)]
    pub(crate) language_code: Option<String>,
    #[serde(default)]
    pub(crate) codec: Option<String>,
}

#[derive(Deserialize)]
struct PlexGuid {
    id: String,
}

#[derive(Deserialize)]
pub(crate) struct Tag {
    pub(crate) tag: String,
}

pub(crate) fn external_ids_of(m: &PlexMeta) -> BTreeMap<String, String> {
    let mut ids = BTreeMap::new();
    for g in &m.guids {
        if let Some((scheme, val)) = g.id.split_once("://") {
            let s = scheme.trim().to_ascii_lowercase();
            let v = val.trim();
            if !s.is_empty() && !v.is_empty() {
                ids.insert(s, v.to_owned());
            }
        }
    }
    ids
}

/// What Plex says of a film or series; `None` for anything else.
pub(crate) fn title(m: &PlexMeta, public_url: Option<&str>, machine_id: Option<&str>) -> Option<Title> {
    Some(Title {
        id: m.rating_key.clone(),
        media_type: media_type_of(&m.kind)?,
        title: m.title.clone(),
        year: m.year,
        overview: m.summary.clone(),
        image: poster_ref(m),
        link: watch_link(m, public_url, machine_id),
        added: m.added_at.and_then(|ts| DateTime::from_timestamp(ts, 0)),
        genres: m.genres.iter().map(|g| g.tag.clone()).collect(),
        rating: m.audience_rating.or(m.rating),
        runtime: m.duration.map(|d| d / 60_000),
        studios: m.studio.iter().cloned().collect(),
        tags: [("director", &m.directors), ("author", &m.writers), ("cast", &m.roles), ("collection", &m.collections)]
            .into_iter()
            .map(|(prefix, tags)| (prefix, tags.iter().map(|t| t.tag.clone()).collect()))
            .collect(),
        certification: m.content_rating.clone(),
        external_ids: external_ids_of(m),
    })
}

fn poster_ref(m: &PlexMeta) -> Option<String> {
    m.thumb.as_deref().filter(|t| !t.is_empty()).map(|_| image_ref(format!("{}/thumb", m.rating_key)))
}

/// Whether `key` could be a Plex rating key: digits.
pub(crate) fn is_rating_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|ch| ch.is_ascii_digit())
}

pub(crate) fn media_type_of(kind: &str) -> Option<&'static str> {
    match kind {
        "movie" => Some(MOVIE),
        "show" => Some(SERIES),
        _ => None,
    }
}

pub(crate) fn watch_link(meta: &PlexMeta, public_url: Option<&str>, machine_id: Option<&str>) -> Option<String> {
    let base = public_url?;
    match machine_id.filter(|m| !m.is_empty()) {
        Some(mid) => Some(format!(
            "{base}/web/index.html#!/server/{mid}/details?key=%2Flibrary%2Fmetadata%2F{}",
            meta.rating_key
        )),
        None => Some(format!("{base}/web/index.html#!/details?key=%2Flibrary%2Fmetadata%2F{}", meta.rating_key)),
    }
}
