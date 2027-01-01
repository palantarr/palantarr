//! Radarr's resources, as the plugin reads them.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_arr_client::{Image, Titled};
use palantarr_sdk::{RequestStatus, TitleAlias};
use serde::Deserialize;

/// The parts of Radarr's movie resource the plugin uses (from the library,
/// the calendar and lookups alike).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Movie {
    /// Radarr's own id: 0 or absent for a lookup result not in the library.
    #[serde(default)]
    pub(crate) id: i64,
    #[serde(default)]
    pub(crate) tmdb_id: i64,
    #[serde(default)]
    pub(crate) imdb_id: Option<String>,
    pub(crate) title: String,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    alternate_titles: Vec<AltTitle>,
    pub(crate) year: Option<i32>,
    title_slug: Option<String>,
    pub(crate) overview: Option<String>,
    #[serde(default)]
    pub(crate) has_file: bool,
    #[serde(default)]
    pub(crate) size_on_disk: i64,
    pub(crate) in_cinemas: Option<DateTime<Utc>>,
    pub(crate) digital_release: Option<DateTime<Utc>>,
    pub(crate) physical_release: Option<DateTime<Utc>>,
    #[serde(default)]
    pub(crate) images: Vec<Image>,
    #[serde(default)]
    pub(crate) genres: Vec<String>,
    #[serde(default)]
    pub(crate) ratings: Ratings,
    #[serde(default)]
    pub(crate) runtime: i64,
    pub(crate) status: Option<String>,
    pub(crate) studio: Option<String>,
    /// The collection (a film series) it belongs to.
    #[serde(default)]
    pub(crate) collection: Option<MovieCollection>,
    pub(crate) certification: Option<String>,
    #[serde(default)]
    pub(crate) monitored: bool,
    #[serde(default)]
    pub(crate) quality_profile_id: i64,
    #[serde(default)]
    pub(crate) tags: Vec<i64>,
    #[serde(default)]
    pub(crate) movie_file: Option<MovieFile>,
}

impl Titled for Movie {
    fn arr_id(&self) -> i64 {
        self.id
    }

    fn external_ids(&self) -> BTreeMap<String, String> {
        use palantarr_titles::scheme::{IMDB, TMDB};
        palantarr_arr_client::external_ids(&[(TMDB, Some(self.tmdb_id))], &[(IMDB, self.imdb_id.as_deref())])
    }

    fn images(&self) -> &[Image] {
        &self.images
    }
}

impl Movie {
    pub(crate) fn aliases(&self) -> Vec<TitleAlias> {
        let mut out: Vec<TitleAlias> = vec![];
        let mut push = |t: &str| {
            let trimmed = t.trim();
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case(&self.title)
                && !out.iter().any(|a| a.title.eq_ignore_ascii_case(trimmed))
            {
                out.push(TitleAlias::new(trimmed));
            }
        };
        if let Some(orig) = &self.original_title {
            push(orig);
        }
        for alt in &self.alternate_titles {
            push(&alt.title);
        }
        out
    }

    pub(crate) fn link(&self, public_url: Option<&str>) -> Option<String> {
        match (public_url, &self.title_slug) {
            (Some(base), Some(slug)) if self.id > 0 => Some(format!("{base}/movie/{slug}")),
            _ => None,
        }
    }

    pub(crate) fn in_library(&self) -> bool {
        self.id > 0
    }

    /// Where a request for it stands: on hand, on its way, or not in Radarr.
    pub(crate) fn status(&self) -> RequestStatus {
        match (self.in_library(), self.has_file) {
            (true, true) => RequestStatus::Available,
            (true, false) => RequestStatus::Approved,
            _ => RequestStatus::Requested,
        }
    }
}

/// A film's file: an *arr's, and the edition Radarr names.
#[derive(Deserialize)]
pub(crate) struct MovieFile {
    #[serde(flatten)]
    pub(crate) file: palantarr_arr_client::files::ArrFile,
    #[serde(default)]
    pub(crate) edition: Option<String>,
}

/// A film's collection: Radarr 5's `title`, 4's `name`.
#[derive(Deserialize)]
pub(crate) struct MovieCollection {
    #[serde(default, alias = "name")]
    pub(crate) title: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AltTitle {
    #[serde(default)]
    title: String,
}

#[derive(Default, Deserialize)]
pub(crate) struct Ratings {
    pub(crate) tmdb: Option<Rating>,
    pub(crate) imdb: Option<Rating>,
}

#[derive(Deserialize)]
pub(crate) struct Rating {
    pub(crate) value: f64,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tests::movie;

    #[test]
    fn request_status_follows_radarr() {
        let wanted = movie(json!({"id": 3, "tmdbId": 1, "title": "W", "hasFile": false}));
        let here = movie(json!({"id": 4, "tmdbId": 2, "title": "H", "hasFile": true}));
        assert_eq!(wanted.status(), RequestStatus::Approved);
        assert_eq!(here.status(), RequestStatus::Available);
    }
}
