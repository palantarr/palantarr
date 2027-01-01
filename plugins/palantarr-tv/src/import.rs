//! Importing another manager's series: whatever plugin offers
//! `catalogue.export` for series answers with its library, seasons and
//! episodes included, and each series becomes (or updates) one here,
//! idempotently, with a dry run to preview it
//! ([`palantarr_manager::Keeper::import_on`]). TV never calls that manager
//! itself.

use palantarr_manager::Described;
use palantarr_sdk::{ExportedPart, ExportedTitle};

use crate::{EpisodeRecord, SeasonRecord, SeriesRecord, TvConfig};

impl palantarr_manager::Importable for SeriesRecord {
    type Context = TvConfig;
    const MEDIA_TYPE: &'static str = crate::MEDIA_TYPE;
    const WHAT: &'static str = "series";

    fn import_id(t: &ExportedTitle, _: &TvConfig) -> String {
        crate::series_id(&t.external_ids, &t.title, t.year)
    }

    fn imported(t: ExportedTitle, existing: Option<&Self>, id: String, _: &TvConfig) -> Self {
        let profile = existing.map(|e| e.quality_profile.clone()).unwrap_or_default();
        record(t, existing, id, profile)
    }

    fn profile(&self) -> &str {
        &self.quality_profile
    }

    fn judged(self, quality_profile: String, _: bool) -> Self {
        SeriesRecord { quality_profile, ..self }
    }

    fn parts(&self) -> (usize, usize) {
        let episodes = || self.seasons.iter().flat_map(|s| &s.episodes);
        (episodes().count(), episodes().filter(|e| e.has_file).count())
    }
}

/// A series as this plugin's record, keeping what an existing one has that
/// the export doesn't say.
fn record(t: ExportedTitle, existing: Option<&SeriesRecord>, id: String, profile: String) -> SeriesRecord {
    let mut seasons: Vec<SeasonRecord> = t
        .parts
        .iter()
        .filter_map(|s| {
            let n = s.number.filter(|n| *n > 0)?;
            let mut episodes: Vec<EpisodeRecord> = s.parts.iter().filter_map(|e| episode(n, e)).collect();
            episodes.sort_by_key(|e| e.episode_number);
            Some(SeasonRecord { season_number: n, monitored: s.monitored, episodes, art: None })
        })
        .collect();
    seasons.sort_by_key(|s| s.season_number);
    let mut tags = t.tags;
    tags.retain(|t| !t.trim().is_empty());
    tags.sort();
    tags.dedup();
    let mut external_ids = existing.map(|e| e.about.external_ids.clone()).unwrap_or_default();
    external_ids.extend(t.external_ids);
    let field = |name: &str| {
        t.fields.get(name).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
    };
    SeriesRecord {
        id,
        about: Described {
            title: t.title,
            year: t.year.filter(|y| *y > 0),
            overview: t.overview.filter(|s| !s.trim().is_empty()),
            art: existing.and_then(|e| e.about.art.clone()),
            link: existing.and_then(|e| e.about.link.clone()),
            genres: t.genres,
            rating: t.rating,
            external_ids,
            ..Default::default()
        },
        status: match t.status.as_deref() {
            Some("ended" | "deleted") => "ended",
            Some("upcoming") => "upcoming",
            _ => "continuing",
        }
        .into(),
        monitored: t.monitored,
        quality_profile: profile,
        network: field("network"),
        certification: field("certification"),
        tags,
        folder_path: t.folder.as_deref().and_then(folder_name).or_else(|| existing.and_then(|e| e.folder_path.clone())),
        seasons,
        ..existing.cloned().unwrap_or_default()
    }
}

/// The name of the other manager's folder for a series, as TV's folder for
/// it in its own library: that manager's path is its own machine's.
fn folder_name(folder: &str) -> Option<String> {
    let name = folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()?.trim();
    (!matches!(name, "" | "." | "..")).then(|| name.to_owned())
}

/// An exported episode of season `season`, if it's numbered.
fn episode(season: u32, e: &ExportedPart) -> Option<EpisodeRecord> {
    let file = e.file.as_ref();
    Some(EpisodeRecord {
        season_number: season,
        episode_number: e.number.filter(|n| *n > 0)?,
        title: e.title.clone(),
        air_date: e.released.as_deref().map(str::trim).filter(|d| d.len() >= 10).map(|d| d[..10].to_owned()),
        monitored: e.monitored,
        has_file: file.is_some(),
        file_path: file.map(|f| f.path.clone()),
        quality: file.and_then(|f| f.quality.clone()),
        size_bytes: file.and_then(|f| f.size_bytes),
        ..Default::default()
    })
}
