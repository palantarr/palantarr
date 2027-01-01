//! Sonarr's resources, as the plugin reads them.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_arr_client::{Image, Titled};
use palantarr_sdk::{ItemPart, RequestStatus};
use palantarr_titles::episode::{episode_item_part, season_item_part};
use serde::Deserialize;

/// The parts of Sonarr's series resource the plugin uses (from the library,
/// the calendar and lookups alike).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Series {
    /// Sonarr's own id: 0 or absent for a lookup result not in the library.
    #[serde(default)]
    pub(crate) id: i64,
    #[serde(default)]
    pub(crate) tvdb_id: i64,
    #[serde(default)]
    pub(crate) imdb_id: Option<String>,
    #[serde(default)]
    pub(crate) tmdb_id: Option<i64>,
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) alternate_titles: Vec<AltTitle>,
    pub(crate) year: Option<i32>,
    title_slug: Option<String>,
    pub(crate) overview: Option<String>,
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    pub(crate) genres: Vec<String>,
    pub(crate) ratings: Option<Rating>,
    pub(crate) status: Option<String>,
    pub(crate) network: Option<String>,
    pub(crate) certification: Option<String>,
    #[serde(default)]
    seasons: Vec<Season>,
    #[serde(default)]
    pub(crate) statistics: Statistics,
}

/// A series' ids elsewhere, by its TVDB, TMDB and IMDb ids.
pub(crate) fn series_ids(tvdb: i64, tmdb: Option<i64>, imdb: Option<&str>) -> BTreeMap<String, String> {
    use palantarr_titles::scheme::{IMDB, TMDB, TVDB};
    palantarr_arr_client::external_ids(&[(TVDB, Some(tvdb)), (TMDB, tmdb)], &[(IMDB, imdb)])
}

impl Titled for Series {
    fn arr_id(&self) -> i64 {
        self.id
    }

    fn external_ids(&self) -> BTreeMap<String, String> {
        series_ids(self.tvdb_id, self.tmdb_id, self.imdb_id.as_deref())
    }

    fn images(&self) -> &[Image] {
        &self.images
    }
}

impl Series {
    /// Its seasons as parts, specials (season 0) among them, each holding
    /// its `episodes` (none from the library, which has no episodes).
    pub(crate) fn parts(&self, episodes: &[Episode]) -> Vec<ItemPart> {
        let count = |n: i64| usize::try_from(n).unwrap_or(0);
        let mut seasons: BTreeMap<u32, ItemPart> = BTreeMap::new();
        for s in &self.seasons {
            let Ok(n) = u32::try_from(s.season_number) else { continue };
            let (have, total) =
                s.statistics.as_ref().map_or((0, 0), |st| (count(st.episode_file_count), count(st.episode_count)));
            seasons.insert(n, season_item_part(n, have, total, vec![]));
        }
        for e in episodes {
            let Some((season, number)) = e.numbers() else { continue };
            let part = episode_item_part(season, number, e.title.as_deref(), e.monitored, e.has_file, e.aired());
            seasons.entry(season).or_insert_with(|| season_item_part(season, 0, 0, vec![])).parts.push(part);
        }
        let mut parts: Vec<ItemPart> = seasons.into_values().collect();
        for s in &mut parts {
            s.parts.sort_by_key(|e| e.number);
        }
        parts
    }

    pub(crate) fn link(&self, public_url: Option<&str>) -> Option<String> {
        match (public_url, &self.title_slug) {
            (Some(base), Some(slug)) if self.id > 0 => Some(format!("{base}/series/{slug}")),
            _ => None,
        }
    }

    pub(crate) fn in_library(&self) -> bool {
        self.id > 0
    }

    /// On hand: some of its episodes are.
    pub(crate) fn available(&self) -> bool {
        self.statistics.episode_file_count > 0
    }

    /// Where a request for it stands: every aired episode on hand, partially
    /// on hand, on its way, or not in Sonarr.
    pub(crate) fn status(&self) -> RequestStatus {
        let s = &self.statistics;
        if self.in_library() {
            palantarr_arr_client::held_status(s.episode_file_count, s.episode_count)
        } else {
            RequestStatus::Requested
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AltTitle {
    #[serde(default)]
    pub(crate) title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Season {
    #[serde(default)]
    season_number: i64,
    #[serde(default)]
    statistics: Option<SeasonStats>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeasonStats {
    #[serde(default)]
    episode_file_count: i64,
    #[serde(default)]
    episode_count: i64,
}

#[derive(Deserialize)]
pub(crate) struct Rating {
    #[serde(default)]
    pub(crate) value: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Statistics {
    #[serde(default)]
    pub(crate) season_count: i64,
    #[serde(default)]
    pub(crate) episode_file_count: i64,
    #[serde(default)]
    pub(crate) episode_count: i64,
    #[serde(default)]
    pub(crate) size_on_disk: i64,
}

impl Statistics {
    /// Its seasons and episodes, as palantarr counts a series': those
    /// missing are those not on disk.
    pub(crate) fn counts(&self) -> palantarr_titles::episode::Counts {
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        palantarr_titles::episode::Counts {
            seasons: count(self.season_count),
            have: count(self.episode_file_count),
            total: count(self.episode_count),
            missing: count(self.episode_count - self.episode_file_count),
        }
    }
}

/// An episode, from Sonarr's calendar (with its series) or a series'
/// episodes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Episode {
    pub(crate) id: i64,
    #[serde(default)]
    pub(crate) season_number: i64,
    #[serde(default)]
    pub(crate) episode_number: i64,
    pub(crate) title: Option<String>,
    pub(crate) air_date_utc: Option<DateTime<Utc>>,
    #[serde(default)]
    pub(crate) has_file: bool,
    /// Its file's id, 0 without one.
    #[serde(default)]
    pub(crate) episode_file_id: i64,
    /// The day it aired where it aired (`YYYY-MM-DD`).
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    monitored: bool,
    pub(crate) series: Option<Series>,
}

impl Episode {
    /// Its season (0, the specials) and its number in it.
    pub(crate) fn numbers(&self) -> Option<(u32, u32)> {
        Some((u32::try_from(self.season_number).ok()?, u32::try_from(self.episode_number).ok()?))
    }

    /// The day it aired: where it aired, else in UTC.
    fn aired(&self) -> Option<String> {
        day(self.air_date.as_deref()).or_else(|| self.air_date_utc.map(|t| t.date_naive().to_string()))
    }
}

/// A date's day (`YYYY-MM-DD`), when it has one.
pub(crate) fn day(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim).and_then(|d| d.get(..10)).map(str::to_owned)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tests::{library_series, series};

    #[test]
    fn request_status_follows_sonarr() {
        let mut v = library_series();
        assert_eq!(series(v.clone()).status(), RequestStatus::PartiallyAvailable);
        v["statistics"]["episodeFileCount"] = json!(62);
        assert_eq!(series(v.clone()).status(), RequestStatus::Available);
        v["statistics"] = json!({});
        let empty = series(v);
        assert_eq!(empty.status(), RequestStatus::Approved);
        assert!(!empty.available());
    }
}
