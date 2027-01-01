//! Requesting a comic.

use chrono::Utc;
use palantarr_manager::{Described, GradedManager, Opened, Opening};
use palantarr_sdk::{ItemRef, RequestOutcome, runtime::PluginError};
use palantarr_titles::comic;

use crate::{ComicRecord, Comics, MEDIA_TYPE, comic_id, title_of};

impl Comics {
    /// Requests a comic: what the catalogue says of it if one's installed,
    /// kept as `wanted` and monitored, then searched for
    /// ([`GradedManager::requested`]).
    pub async fn request_comic(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        let opening = self.comics.open_request(MEDIA_TYPE, item, ComicRecord::is_owned).await?;
        let coined = |o: &mut Opened<ComicRecord>| {
            let (series, volume, number) = named(&o.about.title);
            comic_id(&series, volume, number.as_deref(), o.about.year)
        };
        let opened = match self.comics.coin(&self.history, opening, ComicRecord::is_owned, coined).await? {
            Opening::Done(outcome) => return Ok(outcome),
            Opening::Open(opened) => *opened,
        };
        let (series, volume, number) = named(&opened.about.title);
        let (id, asked_as) = (opened.id(), opened.asked_as());
        let kept = opened.kept.unwrap_or_default();
        let title = title_of(&series, volume, number.as_deref());
        let rec = ComicRecord {
            id,
            asked_as,
            about: Described { title: title.clone(), ..opened.about },
            series,
            volume,
            number,
            status: "wanted".into(),
            monitored: true,
            quality_profile: palantarr_manager::profile_asked(item, Some(&kept.quality_profile)),
            updated_at: Utc::now().to_rfc3339(),
            ..kept
        };
        self.requested(rec, format!("{title} added as wanted.")).await
    }
}

/// The series `title` names (itself, when it names none), and the volume
/// and number.
fn named(title: &str) -> (String, Option<u32>, Option<String>) {
    let parsed = comic::parse(title);
    let series = if parsed.series.is_empty() { title.to_owned() } else { parsed.series };
    (series, parsed.volume, parsed.number)
}
