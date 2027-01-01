//! Scanning the library: each video file kept as a film, a new one
//! identified (or held for a person), then the downloads imported.

use std::path::{Path, PathBuf};

use chrono::Utc;
use palantarr_manager::{Asking, Described, Downloads, Extras, Judge, Says, ScanSummary, Scanning, Scans};
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::{
    disc,
    film::{self, ParsedFilm},
};

use crate::record::matches_movie_record;
use crate::{ART, ID, MEDIA_TYPE, MovieRecord, Movies, MoviesConfig, film_id, identify};

impl Scans for Movies {
    const SCANNING: Scanning = Scanning { files: "video file(s)", matched: None, titles: "movie(s)" };

    /// Keeps a record of each video file under `lib_root`: a file it
    /// already has is left as it was named; the new ones are identified
    /// together, as an `identify` call is, and one it isn't sure of waits
    /// for a person.
    async fn scan_root(
        &self,
        cfg: &MoviesConfig,
        lib_root: &Path,
        asking: &mut Asking,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        let mut judge = Judge::new(MEDIA_TYPE);
        // Read once, and kept current as the scan writes.
        let mut existing_movies = self.movies.list().await?;
        let files = palantarr_manager::files_in(lib_root, 4, disc::is_library_video, &mut summary.failures).await;
        let extras = self.extras_among(lib_root, &files, &mut existing_movies).await?;
        summary.extras += extras.len();
        palantarr_manager::take_back(ID, &extras.files(lib_root).collect(), &mut summary.failures).await?;
        let mut found = vec![];
        for file_path in extras.without(lib_root, files) {
            let Ok(rel) = file_path.strip_prefix(lib_root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");

            // Its folders are read by `identify`.
            let parsed = film::parse(&rel_str);
            found.push((file_path, rel_str, parsed));
        }

        // Those kept without catalogue ids, identified again; the new ones,
        // identified together.
        let roots = cfg.roots();
        let again = palantarr_manager::identify_kept(
            MEDIA_TYPE,
            found.iter().filter_map(|(path, rel, _)| Some((path.clone(), known(&existing_movies, rel)?))),
            |m| m.about.named(),
            |item| identify::identify(item, &existing_movies, &roots),
            asking,
        )
        .await?;
        for m in again {
            self.movies.keep(&mut existing_movies, m).await?;
        }
        let asked: Vec<_> = found
            .iter()
            .map(|(path, rel, parsed)| {
                known(&existing_movies, rel).is_none().then(|| (path.clone(), parsed.external_ids.clone()))
            })
            .collect();
        let named = palantarr_manager::scan_files(
            ID,
            MEDIA_TYPE,
            &asked,
            &self.history,
            |item| identify::identify(item, &existing_movies, &roots),
            asking,
            &mut summary.failures,
        )
        .await?;

        for ((file_path, rel_str, mut parsed), c) in found.into_iter().zip(named) {
            summary.scanned_files += 1;
            if c == palantarr_manager::Scan::Held {
                summary.held += 1;
                continue;
            }
            if let palantarr_manager::Scan::New(Some(c)) = c {
                parsed.title = c.title;
                parsed.year = c.year.or(parsed.year);
                parsed.external_ids = c.external_ids;
            }
            let size_bytes = palantarr_manager::sized(&file_path).await;
            let existing = known(&existing_movies, &rel_str)
                .or_else(|| existing_movies.iter().find(|m| matches_movie_record(m, &parsed)));
            if let Some(m) = existing
                && let kept = m.file_path.as_deref().filter(|f| !extras.has(f))
                && let Some(why) = palantarr_manager::another_copy(lib_root, &rel_str, &m.about.title, kept).await?
            {
                summary.skipped.push(why);
                continue;
            }

            // What's recorded of the same file where its name says nothing,
            // then its own headers over both.
            let same = existing.filter(|m| m.file_path.as_deref() == Some(&*rel_str) && m.size_bytes == size_bytes);
            parsed.quality = parsed.quality.or_recorded(same.and_then(|m| m.quality.as_deref()));
            let seen = palantarr_manager::file_seen(&file_path, std::mem::take(&mut parsed.quality)).await;
            parsed.quality = seen.quality;
            let mut rec = scanned_record(existing, parsed, rel_str, size_bytes);
            rec.subtitles = seen.subtitles;
            rec.extras = extras.of(rec.file_path.as_deref().unwrap_or_default());
            (rec.about.art, rec.sidecars) = beside(&cfg.library_root, &rec).await?;
            if let Err(e) = judge.settle(&mut rec).await {
                summary.failures.push(format!("{}: {e}", rec.about.title));
            }
            self.movies.keep(&mut existing_movies, rec).await?;
        }
        Ok(())
    }

    fn cover_place(film: &MovieRecord) -> Option<(String, palantarr_manager::art::Wanted)> {
        ART.wanted(palantarr_sdk::ArtworkRole::Cover, film.file_path.as_deref()?)
    }

    /// Imports the files in `cfg.downloads_root` named for a wanted or
    /// downloading film, and upgrades of those below their cutoff.
    async fn import_downloads(&self, cfg: &MoviesConfig, summary: &mut ScanSummary) -> Result<(), PluginError> {
        let downloads = Downloads::under(&cfg.downloads_root, disc::is_library_video, &mut summary.failures).await;
        let read = |path: &Path| film::parse(&path.to_string_lossy());
        let names = |path: &Path| {
            let parsed = read(path);
            let says = Says { external_ids: parsed.external_ids.clone(), year: parsed.year, ..Default::default() };
            (says, move |m: &MovieRecord| matches_movie_record(m, &parsed))
        };
        let quality = |path: PathBuf| async move { palantarr_manager::file_quality(&path, read(&path).quality).await };
        let import = |path: PathBuf, film| async move { self.import_file(cfg, &path, film, true).await };
        self.movies.import_arrivals(self, downloads, names, quality, import, summary).await
    }
}

impl Movies {
    /// The extras among the library's `files`. One of the `kept` films whose
    /// file is one goes, where a scan made it of that; the film it's of,
    /// kept as its extra, is found its own file; any other a person has had
    /// a hand in, and its file stays its own.
    async fn extras_among(
        &self,
        lib_root: &Path,
        files: &[PathBuf],
        kept: &mut Vec<MovieRecord>,
    ) -> Result<Extras, PluginError> {
        let mut extras = Extras::among(lib_root, files).await;
        for m in kept.clone() {
            let Some(file) = m.file_path.as_deref().filter(|f| extras.has(f)) else { continue };
            let its = extras.titles_of(file);
            let unkept = its.iter().all(|of| known(kept, of).is_none());
            let of_it = its.iter().any(|of| matches_movie_record(&m, &film::parse(of)));
            if unkept && of_it && !m.grabs.picked {
                continue;
            }
            if m.is_a_scans() {
                tracing::info!(film = m.id, file, "no longer a film of its own: it's an extra of another");
                self.movies.delete(&m.id).await?;
                kept.retain(|k| k.id != m.id);
            } else {
                extras.leave(file);
            }
        }
        Ok(extras)
    }
}

/// The record among `kept` for the library file at `rel`.
fn known<'a>(kept: &'a [MovieRecord], rel: &str) -> Option<&'a MovieRecord> {
    kept.iter().find(|m| m.file_path.as_deref() == Some(rel))
}

/// The art and the subtitle files beside `rec`'s file in the library.
async fn beside(library_root: &str, rec: &MovieRecord) -> Result<(Option<String>, Vec<String>), PluginError> {
    use palantarr_manager::{art, subtitles};
    let Some(file) = rec.file_path.clone() else { return Ok(Default::default()) };
    let root = library_root.to_owned();
    palantarr_manager::off_runtime(move || (art::beside(&root, &file, &ART), subtitles::beside(&root, &file))).await
}

/// A scanned library file's record: what the file says, over what's kept
/// in `existing`.
fn scanned_record(
    existing: Option<&MovieRecord>,
    parsed: ParsedFilm,
    rel_str: String,
    size_bytes: Option<u64>,
) -> MovieRecord {
    let id =
        existing.map(|m| m.id.clone()).unwrap_or_else(|| film_id(&parsed.external_ids, &parsed.title, parsed.year));
    let kept = existing.cloned().unwrap_or_default();
    let mut external_ids = kept.about.external_ids.clone();
    external_ids.extend(parsed.external_ids);
    MovieRecord {
        id,
        about: Described {
            title: if existing.is_some() { kept.about.title } else { parsed.title },
            year: parsed.year.or(kept.about.year),
            external_ids,
            ..kept.about
        },
        status: "owned".into(),
        quality: parsed.quality.named().or(kept.quality),
        resolution: parsed.quality.resolution_label().or(kept.resolution),
        source: parsed.quality.source_label().or(kept.source),
        codec: parsed.quality.codec.clone().or(kept.codec),
        edition: parsed.edition.or(kept.edition),
        grabs: kept.grabs.held(kept.file_path.as_deref() == Some(rel_str.as_str())),
        file_path: Some(rel_str),
        size_bytes,
        updated_at: Utc::now().to_rfc3339(),
        ..kept
    }
}
