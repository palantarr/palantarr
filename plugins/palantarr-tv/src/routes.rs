//! TV's plugin surface: what every manager serves
//! ([`palantarr_manager::serves!`]), with its manifest, and its episodes'
//! calendar.

use async_trait::async_trait;
use palantarr_ratings::min_age as certification_min_age;
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Manifest,
    runtime::{Plugin, PluginError},
};

use crate::{MEDIA_TYPE, SeriesRecord, Tv};

#[async_trait]
impl Plugin for Tv {
    fn manifest(&self) -> Manifest {
        Self::manifest_for()
    }

    palantarr_manager::serves!("tv.js");

    palantarr_sdk::guides!();
}

impl Tv {
    /// Its monitored series' episodes airing in `query`'s days, and those
    /// on hand.
    pub(crate) async fn episodes_airing(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let mut entries = Vec::new();
        for s in self.series.query(&SeriesRecord::monitored()).await? {
            let cert = s.certification.as_deref().filter(|c| !c.trim().is_empty());
            for season in &s.seasons {
                for ep in &season.episodes {
                    if !ep.monitored && !ep.has_file {
                        continue;
                    }
                    let Some(day) = ep.air_date.as_deref().and_then(|d| query.day(d)) else {
                        continue;
                    };
                    let code = format!("S{:02}E{:02}", ep.season_number, ep.episode_number);
                    let subtitle = match ep.title.as_deref().filter(|t| !t.is_empty()) {
                        Some(t) => format!("{code} · {t}"),
                        None => code,
                    };
                    let label = match (ep.season_number, ep.episode_number) {
                        (1, 1) => "Series premiere",
                        (_, 1) => "Season premiere",
                        _ => "Airs",
                    };
                    entries.push(CalendarEntry {
                        id: format!("{}-s{}e{}", s.id, ep.season_number, ep.episode_number),
                        media_type: MEDIA_TYPE.into(),
                        title: s.about.title.clone(),
                        subtitle: Some(subtitle),
                        label: label.into(),
                        available: ep.has_file,
                        image: s.about.image(),
                        link: s.about.link.clone(),
                        content_rating: palantarr_sdk::ContentRating::of(
                            cert.map(str::to_owned),
                            cert.and_then(certification_min_age),
                        ),
                        external_ids: s.about.external_ids.clone(),
                        ..CalendarEntry::all_day(day)
                    });
                }
            }
        }
        entries.sort_by_key(|e| e.at);
        Ok(entries)
    }
}
