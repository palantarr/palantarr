//! Scanning the library: each series folder and its episode files, a new
//! series identified (or held for a person), then the downloads imported.

use std::path::{Path, PathBuf};

use chrono::Utc;
use palantarr_manager::{Described, Extras, ScanSummary, Scanning, Scans};
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::{
    disc,
    episode::{self, EpisodeMatch},
};

use crate::record::{series_of_folder, upsert_episode_file};
use crate::{EpisodeRecord, ID, MEDIA_TYPE, SeriesRecord, Tv, TvConfig, identify, series_id};

impl Scans for Tv {
    const SCANNING: Scanning = Scanning { files: "file(s)", matched: Some("episode match(es)"), titles: "series" };

    /// Keeps a record of each series folder under `lib_root` with its
    /// episode files. A series it doesn't have yet is identified by an
    /// episode of it (its tvshow.nfo, the catalogue), all of them together,
    /// as an `identify` call is; one it isn't sure of waits for a person.
    async fn scan_root(
        &self,
        cfg: &TvConfig,
        lib_root: &Path,
        asking: &mut palantarr_manager::Asking,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        // Read once, and kept current as the folders add series.
        let mut had = self.series.list().await?;
        let found = series_folders(lib_root, &had, &mut summary.failures).await;
        let extras = found.iter().flat_map(|f| f.extras.files(lib_root)).collect();
        palantarr_manager::take_back(ID, &extras, &mut summary.failures).await?;
        let asked: Vec<_> = found
            .iter()
            .map(|SeriesFolder { name, folder, videos, .. }| {
                let new = series_of_folder(&had, name, folder).is_none();
                new.then(|| (videos[0].clone(), folder.external_ids.clone()))
            })
            .collect();
        let roots = cfg.roots();
        // Series kept without catalogue ids, identified again by an episode
        // of each; the new ones, identified together.
        let kept: Vec<_> = found
            .iter()
            .filter_map(|SeriesFolder { name, folder, videos, .. }| {
                let s = series_of_folder(&had, name, folder)?;
                s.about.external_ids.is_empty().then(|| (videos[0].clone(), s))
            })
            .collect();
        let read = asked.iter().flatten().map(|(p, _)| p).chain(kept.iter().map(|(p, _)| p));
        let own = identify::own_titles(read.map(|p| p.to_string_lossy().into_owned()).collect()).await;
        let again = palantarr_manager::identify_kept(
            MEDIA_TYPE,
            kept,
            |s| s.about.named(),
            |item| identify::identify(item, &had, &roots, &own),
            asking,
        )
        .await?;
        for s in again {
            self.series.keep(&mut had, s).await?;
        }
        let named = palantarr_manager::scan_files(
            ID,
            MEDIA_TYPE,
            &asked,
            &self.history,
            |item| identify::identify(item, &had, &roots, &own),
            asking,
            &mut summary.failures,
        )
        .await?;

        for (SeriesFolder { name: folder_name, folder: mut parsed_folder, videos, extras }, identified) in
            found.into_iter().zip(named)
        {
            summary.extras += extras.len();
            if identified == palantarr_manager::Scan::Held {
                summary.scanned_files += videos.len();
                summary.held += 1;
                continue;
            }
            let existing = series_of_folder(&had, &folder_name, &parsed_folder).cloned();
            // Ids that name the folder's series join the folder's own.
            if existing.is_none()
                && let palantarr_manager::Scan::New(Some(c)) = identified
                && palantarr_titles::same_title(&c.title, &parsed_folder.title)
            {
                for (k, v) in c.external_ids {
                    parsed_folder.external_ids.entry(k).or_insert(v);
                }
                parsed_folder.year = parsed_folder.year.or(c.year);
            }

            let mut rec = folder_series(existing, &parsed_folder, &folder_name);
            rec.lose_extras(&extras);
            rec.extras = extras.all();
            for file_path in videos {
                summary.scanned_files += 1;
                let Ok(rel) = file_path.strip_prefix(lib_root) else {
                    continue;
                };
                summary.matched += add_episode_file(&mut rec, lib_root, rel, &mut summary.skipped).await?;
            }
            self.series.keep(&mut had, rec.with_art(&cfg.library_root).await?).await?;
        }
        Ok(())
    }

    fn cover_place(series: &SeriesRecord) -> Option<(String, palantarr_manager::art::Wanted)> {
        let [poster, _] = crate::downloads::series_art();
        Some((series.folder_path.clone()?, poster))
    }

    async fn import_downloads(&self, cfg: &TvConfig, summary: &mut ScanSummary) -> Result<(), PluginError> {
        self.import_arrivals(cfg, summary).await
    }
}

/// A series' folder in the library.
struct SeriesFolder {
    name: String,
    folder: episode::ParsedSeriesFolder,
    /// Its video files but for its extras: never none.
    videos: Vec<PathBuf>,
    extras: Extras,
}

/// The series folders under `lib_root`, in order; a hidden or unnamed
/// folder, or one without videos, is left out. An extra one of the series
/// `had` keeps as an episode a person picked it for, or it was imported as,
/// is that.
async fn series_folders(lib_root: &Path, had: &[SeriesRecord], failures: &mut Vec<String>) -> Vec<SeriesFolder> {
    let mut found = vec![];
    for series_dir in folders_of(lib_root, failures).await {
        let Some(folder_name) = series_dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        if folder_name.is_empty() || folder_name.starts_with('.') {
            continue;
        }
        let parsed_folder = episode::parse_series_folder(&folder_name);
        if parsed_folder.title.is_empty() {
            continue;
        }

        let videos = palantarr_manager::files_in(&series_dir, 3, disc::is_library_video, failures).await;
        let mut extras = Extras::among(lib_root, &videos).await;
        for (_, _, e) in had.iter().flat_map(SeriesRecord::episodes).filter(|(_, _, e)| e.picked || e.came_as.is_some())
        {
            extras.leave(e.file_path.as_deref().unwrap_or_default());
        }
        let videos = extras.without(lib_root, videos);
        if videos.is_empty() {
            continue;
        }
        found.push(SeriesFolder { name: folder_name, folder: parsed_folder, videos, extras });
    }
    found
}

/// The record of the series in folder `folder_name`: `existing`, or a new
/// monitored one, with what the folder's name says that it doesn't.
fn folder_series(
    existing: Option<SeriesRecord>,
    parsed_folder: &episode::ParsedSeriesFolder,
    folder_name: &str,
) -> SeriesRecord {
    let mut rec = existing.unwrap_or_else(|| SeriesRecord {
        id: series_id(&parsed_folder.external_ids, &parsed_folder.title, parsed_folder.year),
        about: Described {
            title: parsed_folder.title.clone(),
            year: parsed_folder.year,
            external_ids: parsed_folder.external_ids.clone(),
            ..Default::default()
        },
        status: "continuing".into(),
        monitored: true,
        folder_path: Some(folder_name.to_owned()),
        updated_at: Utc::now().to_rfc3339(),
        ..Default::default()
    });

    if rec.about.year.is_none() {
        rec.about.year = parsed_folder.year;
    }
    for (k, v) in &parsed_folder.external_ids {
        rec.about.external_ids.entry(k.clone()).or_insert_with(|| v.clone());
    }
    if rec.folder_path.is_none() {
        rec.folder_path = Some(folder_name.to_owned());
    }
    rec
}

/// Those of `episodes` of `rec`'s `season` the file at `rel` in `lib_root`
/// is kept as: not one kept as another file still there. A file that's
/// none's is said in `skipped`.
async fn its_own(
    rec: &SeriesRecord,
    (season, episodes): (u32, Vec<u32>),
    lib_root: &Path,
    rel: &str,
    skipped: &mut Vec<String>,
) -> Result<Vec<u32>, PluginError> {
    let (mut why, mut own) = (None, vec![]);
    for e in episodes {
        let kept = rec.episode(season, e).and_then(|e| e.file_path.as_deref());
        let title = format!("{} S{season:02}E{e:02}", rec.about.title);
        match palantarr_manager::another_copy(lib_root, rel, &title, kept).await? {
            None => own.push(e),
            another => why = why.or(another),
        }
    }
    skipped.extend(why.filter(|_| own.is_empty()));
    Ok(own)
}

/// Records the file at `rel` in `lib_root` as the episodes of `rec` its
/// name says ([`its_own`]): how many it matched.
async fn add_episode_file(
    rec: &mut SeriesRecord,
    lib_root: &Path,
    rel: &Path,
    skipped: &mut Vec<String>,
) -> Result<usize, PluginError> {
    let file_path = &lib_root.join(rel);
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    let size_bytes = palantarr_manager::sized(file_path).await;
    let mut parsed = episode::parse(disc::named(&rel_str));
    // A library's name says little: what's recorded of the same file, then
    // its own headers over both.
    let same = |(_, _, e): &(u32, u32, &EpisodeRecord)| {
        e.file_path.as_deref() == Some(&*rel_str) && e.size_bytes == size_bytes
    };
    let recorded = rec.episodes().find(same).and_then(|(_, _, e)| e.quality.as_deref());
    parsed.quality = parsed.quality.or_recorded(recorded);
    parsed.quality = palantarr_manager::file_quality(file_path, std::mem::take(&mut parsed.quality)).await;

    for (k, v) in &parsed.external_ids {
        rec.about.external_ids.entry(k.clone()).or_insert_with(|| v.clone());
    }

    let quality_label = Some(parsed.quality.label()).filter(|q| q != "Unknown");
    let matched = match parsed.episode_match {
        Some(EpisodeMatch::Standard { season, episodes }) => {
            let episodes = its_own(rec, (season, episodes), lib_root, &rel_str, skipped).await?;
            let s_rec = rec.ensure_season_mut(season, rec.monitored);
            let matched = episodes.len();
            for ep_num in episodes {
                upsert_episode_file(
                    s_rec,
                    ep_num,
                    parsed.episode_title.clone(),
                    None,
                    rel_str.clone(),
                    quality_label.clone(),
                    size_bytes,
                );
            }
            matched
        }
        Some(EpisodeMatch::Daily { air_date }) => {
            let year_season = air_date.get(0..4).and_then(|y| y.parse::<u32>().ok()).unwrap_or(1);
            let s_rec = rec.ensure_season_mut(year_season, rec.monitored);
            let ep_num = s_rec
                .episodes
                .iter()
                .find(|e| e.air_date.as_deref() == Some(air_date.as_str()))
                .map(|e| e.episode_number)
                .unwrap_or_else(|| (s_rec.episodes.len() as u32) + 1);
            if its_own(rec, (year_season, vec![ep_num]), lib_root, &rel_str, skipped).await?.is_empty() {
                return Ok(0);
            }
            let s_rec = rec.ensure_season_mut(year_season, rec.monitored);
            upsert_episode_file(
                s_rec,
                ep_num,
                parsed.episode_title,
                Some(air_date),
                rel_str,
                quality_label,
                size_bytes,
            );
            1
        }
        _ => 0,
    };
    Ok(matched)
}

/// What's in the folder `dir`, in order ([`listed`]).
pub(crate) async fn entries_of(dir: &Path, failures: &mut Vec<String>) -> Vec<PathBuf> {
    listed(dir, |_| true, failures).await
}

/// The folders in the folder `dir`, in order ([`listed`]).
async fn folders_of(dir: &Path, failures: &mut Vec<String>) -> Vec<PathBuf> {
    listed(dir, Path::is_dir, failures).await
}

/// What of the folder `dir` is `wanted`, in order, read on a blocking
/// thread; one that can't be read is one of a scan's `failures`.
async fn listed(dir: &Path, wanted: fn(&Path) -> bool, failures: &mut Vec<String>) -> Vec<PathBuf> {
    let at = dir.to_path_buf();
    let read = palantarr_sdk::runtime::blocking(move || {
        let mut entries: Vec<_> = std::fs::read_dir(at)?.flatten().map(|e| e.path()).filter(|p| wanted(p)).collect();
        entries.sort();
        Ok::<_, std::io::Error>(entries)
    })
    .await;
    match read.and_then(|r| r) {
        Ok(entries) => entries,
        Err(e) => {
            failures.push(format!("{}: {e}", dir.display()));
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_episode_files_headers_say_its_quality_over_its_name() {
        // Named 720p, but its headers are 1920x1080 H.264.
        let fixture = palantarr_probe::testing::real("h264.ts");
        let dir = std::env::temp_dir().join(format!("tv-seen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = Path::new("Andor.S01E01.720p.HDTV.ts");
        let file = dir.join(name);
        std::fs::copy(fixture, &file).unwrap();

        let mut rec = SeriesRecord::default();
        let matched = add_episode_file(&mut rec, &dir, name, &mut vec![]).await;
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(matched.unwrap(), 1);
        assert_eq!(rec.seasons[0].episodes[0].quality.as_deref(), Some("HDTV 1080p"));
    }
}
