//! The server's answers, as the client reads them, and what an item says:
//! its ids, poster, media type and watch link.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_media_server::video::Title;
use palantarr_sdk::image_ref;
use palantarr_titles::media_type::{MOVIE, SERIES};
use serde::Deserialize;

use crate::Server;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SystemInfo {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) server_name: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ItemCounts {
    #[serde(default)]
    pub(crate) movie_count: i64,
    #[serde(default)]
    pub(crate) series_count: i64,
    #[serde(default)]
    pub(crate) episode_count: i64,
    #[serde(default)]
    pub(crate) box_set_count: i64,
    #[serde(default)]
    pub(crate) album_count: i64,
    #[serde(default)]
    pub(crate) song_count: i64,
    #[serde(default)]
    pub(crate) book_count: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ItemsResponse {
    #[serde(default)]
    pub(crate) items: Vec<ServerItem>,
}

/// One of the server's film recommendation categories (`/Movies/Recommendations`):
/// "Because you watched...", "Directed by...".
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Recommendation {
    #[serde(default)]
    pub(crate) items: Vec<ServerItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ServerItem {
    pub(crate) id: String,
    /// The server's own id.
    #[serde(default)]
    server_id: String,
    pub(crate) name: String,
    #[serde(rename = "Type")]
    pub(crate) kind: String,
    pub(crate) production_year: Option<i32>,
    pub(crate) overview: Option<String>,
    pub(crate) date_created: Option<DateTime<Utc>>,
    pub(crate) community_rating: Option<f64>,
    pub(crate) official_rating: Option<String>,
    pub(crate) run_time_ticks: Option<i64>,
    #[serde(default)]
    pub(crate) genres: Vec<String>,
    #[serde(default)]
    pub(crate) studios: Vec<Named>,
    #[serde(default)]
    pub(crate) image_tags: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) backdrop_image_tags: Vec<String>,
    #[serde(default)]
    provider_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) user_data: Option<ServerUserData>,
    #[serde(default)]
    pub(crate) media_sources: Vec<ServerMediaSource>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ServerUserData {
    #[serde(default)]
    pub(crate) played: bool,
    #[serde(default)]
    pub(crate) play_count: u64,
    #[serde(default)]
    pub(crate) last_played_date: Option<DateTime<Utc>>,
    /// How far into it, from 0 to 100.
    #[serde(default)]
    pub(crate) played_percentage: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ServerMediaSource {
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) path: Option<String>,
    #[serde(default)]
    pub(crate) container: Option<String>,
    #[serde(default)]
    pub(crate) size: Option<u64>,
    #[serde(default)]
    pub(crate) media_streams: Vec<ServerMediaStream>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ServerMediaStream {
    #[serde(rename = "Type", default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) index: i32,
    #[serde(default)]
    pub(crate) is_external: bool,
    #[serde(default)]
    pub(crate) language: Option<String>,
    #[serde(default)]
    pub(crate) codec: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Named {
    #[serde(default)]
    pub(crate) name: String,
}

pub(crate) fn media_type_of(kind: &str) -> Option<&'static str> {
    match kind {
        "Movie" => Some(MOVIE),
        "Series" => Some(SERIES),
        _ => None,
    }
}

pub(crate) fn external_ids_of(item: &ServerItem) -> BTreeMap<String, String> {
    item.provider_ids
        .iter()
        .filter_map(|(k, v)| {
            let scheme = k.trim().to_ascii_lowercase();
            let val = v.trim();
            (!scheme.is_empty() && !val.is_empty()).then(|| (scheme, val.to_owned()))
        })
        .collect()
}

/// What the server says of a film or series; `None` for anything else.
pub(crate) fn title<S: Server>(j: &ServerItem, public_url: Option<&str>) -> Option<Title> {
    Some(Title {
        id: j.id.clone(),
        media_type: media_type_of(&j.kind)?,
        title: j.name.clone(),
        year: j.production_year,
        overview: j.overview.clone(),
        image: poster_ref(j),
        link: watch_link::<S>(j, public_url),
        added: j.date_created,
        genres: j.genres.clone(),
        rating: j.community_rating,
        runtime: j.run_time_ticks.map(|t| t / 600_000_000),
        studios: j.studios.iter().map(|s| s.name.clone()).collect(),
        certification: j.official_rating.clone(),
        external_ids: external_ids_of(j),
        ..Default::default()
    })
}

fn poster_ref(item: &ServerItem) -> Option<String> {
    item.image_tags.contains_key("Primary").then(|| image_ref(format!("{}/Primary", item.id)))
}

fn watch_link<S: Server>(item: &ServerItem, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}{}", S::web_path(&item.id, &item.server_id)))
}
