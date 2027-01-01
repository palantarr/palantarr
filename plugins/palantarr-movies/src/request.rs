//! Requesting a film.

use chrono::Utc;
use palantarr_manager::{GradedManager, Opened, Opening};
use palantarr_sdk::{ItemRef, RequestOutcome, runtime::PluginError};

use crate::{MEDIA_TYPE, MovieRecord, Movies, film_id};

impl Movies {
    /// Accepts an approved movie request into `wanted` + `monitored` state and
    /// searches for it ([`GradedManager::requested`]).
    pub async fn request_movie(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        let opening = self.movies.open_request(MEDIA_TYPE, item, MovieRecord::is_owned).await?;
        let coined = |o: &mut Opened<MovieRecord>| {
            if let Some(tmdb) = o.asked.strip_prefix("tmdb-")
                && tmdb.bytes().all(|b| b.is_ascii_digit())
            {
                o.about.external_ids.entry(palantarr_titles::scheme::TMDB.into()).or_insert_with(|| tmdb.to_owned());
            }
            film_id(&o.about.external_ids, &o.about.title, o.about.year)
        };
        let opened = match self.movies.coin(&self.history, opening, MovieRecord::is_owned, coined).await? {
            Opening::Done(outcome) => return Ok(outcome),
            Opening::Open(opened) => *opened,
        };
        let (id, asked_as) = (opened.id(), opened.asked_as());
        let kept = opened.kept.unwrap_or_default();
        let wanted = format!("{} added as wanted and monitored.", opened.about.title);
        let rec = MovieRecord {
            id,
            asked_as,
            about: opened.about,
            status: "wanted".into(),
            monitored: true,
            quality_profile: palantarr_manager::profile_asked(item, Some(&kept.quality_profile)),
            updated_at: Utc::now().to_rfc3339(),
            ..kept
        };
        self.requested(rec, wanted).await
    }
}
