//! Importing finished downloads: each film's file placed in the library,
//! a doubted one held for a person.

use std::path::Path;

use chrono::Utc;
use palantarr_manager::art::Arrival;
use palantarr_manager::{Described, Imports, Says, Whose, ask_which, picked_among};
use palantarr_sdk::{Download, runtime::PluginError};
use palantarr_titles::film::{self, ParsedFilm};

use crate::record::matches_movie_record;
use crate::{ART, FANART, ID, MEDIA_TYPE, MovieRecord, Movies, MoviesConfig, film_id, identify};

impl Imports for Movies {
    type Imported = MovieRecord;

    /// A video file, or a disc.
    fn imports(file: &Path) -> bool {
        palantarr_titles::disc::is_library_video(file)
    }

    /// Imports finished download `d`'s file for the film it's for: the one
    /// its client names, or else the one its name matches (a person's to
    /// pick, of several), or else a new one. That film; none if it holds no
    /// film, or waits for a person.
    async fn import_finished(&self, cfg: &MoviesConfig, d: &Download) -> Result<Option<MovieRecord>, PluginError> {
        let Some(local) = palantarr_manager::download_path(d) else { return Ok(None) };
        let Some(file) = palantarr_manager::downloaded_one(&local, Self::imports).await? else {
            return Ok(None);
        };
        let src = file.as_path();
        let picked = palantarr_manager::blind::identified_as(d, MEDIA_TYPE);
        let parsed = match picked {
            Some(c) => ParsedFilm {
                title: c.title.clone(),
                year: c.year,
                external_ids: c.external_ids.clone(),
                ..Default::default()
            },
            None => {
                palantarr_manager::release_names(d).map(film::parse).find(|p| !p.title.is_empty()).unwrap_or_default()
            }
        };
        let own = match &d.item_id {
            Some(id) => self.movies.get(id).await?,
            None => None,
        };
        let mut rec = if let Some(own) = own {
            own
        } else {
            let kept = self.movies.list().await?;
            let is = |m: &MovieRecord| matches_movie_record(m, &parsed);
            let says = Says {
                external_ids: parsed.external_ids.clone(),
                year: parsed.year,
                releases: palantarr_manager::names_of(d, src),
            };
            let whose = match picked {
                Some(c) => picked_among(&kept, c, is).map_or(Whose::NoOne, Whose::One),
                None => says.whose(&kept, is),
            };
            match whose {
                Whose::One(film) => film.clone(),
                Whose::Several(films) => {
                    ask_which(self, src, &films).await;
                    return Ok(None);
                }
                Whose::NoOne => new_film(d.item_id.clone(), &parsed),
            }
        };
        // A person's pick is imported as it; otherwise a doubted file waits.
        let settled = picked.is_some();
        rec.grabs.picked = settled;
        self.import_file(cfg, src, rec, !settled).await
    }
}

impl Movies {
    /// Imports a completed download file into `cfg.library_root` using `palantarr-file-ops`,
    /// updates the store record, and emits `media.available`.
    pub async fn import_file_with(
        &self,
        cfg: &MoviesConfig,
        src_path: &Path,
        rec: MovieRecord,
    ) -> Result<MovieRecord, PluginError> {
        palantarr_manager::unheld(self.import_file(cfg, src_path, rec, false).await?)
    }

    /// [`Self::import_file_with`]; with `may_hold`, a file that doesn't
    /// read as the film surely enough waits for a person instead
    /// ([`palantarr_manager::held`]): none.
    pub(crate) async fn import_file(
        &self,
        cfg: &MoviesConfig,
        src_path: &Path,
        mut rec: MovieRecord,
        may_hold: bool,
    ) -> Result<Option<MovieRecord>, PluginError> {
        let roots = cfg.roots();
        let asked = rec.about.candidate(MEDIA_TYPE);
        let Some(doubts) =
            palantarr_manager::weigh_import(ID, &rec.about.title, asked, src_path, may_hold, &self.history, |item| {
                identify::identify(item, std::slice::from_ref(&rec), &roots)
            })
            .await
        else {
            return Ok(None);
        };

        let mut parsed = film::parse(&src_path.to_string_lossy());
        // The file's own headers over what its name says.
        let seen = palantarr_manager::file_seen(src_path, std::mem::take(&mut parsed.quality)).await;
        parsed.quality = seen.quality;
        rec.subtitles = seen.subtitles;
        let ext = src_path.extension().and_then(|e| e.to_str()).unwrap_or("mkv").to_ascii_lowercase();

        if rec.about.year.is_none() {
            rec.about.year = parsed.year;
        }
        let q = &parsed.quality;
        rec.quality = q.named().or(rec.quality);
        rec.resolution = q.resolution_label().or(rec.resolution);
        rec.source = q.source_label().or(rec.source);
        rec.codec = q.codec.clone().or(rec.codec);
        if parsed.edition.is_some() {
            rec.edition = parsed.edition.clone();
        }
        for (k, v) in parsed.external_ids {
            rec.about.external_ids.entry(k).or_insert(v);
        }

        let ctx = palantarr_file_ops::TemplateContext::new()
            .with("title", &rec.about.title)
            .with_opt("year", rec.about.year.map(|y| y.to_string()))
            .with("quality", rec.quality.as_deref().unwrap_or("Unknown"))
            .with_opt("resolution", rec.resolution.as_deref())
            .with_opt("edition", rec.edition.as_deref())
            .with("ext", &ext);

        let placed = self.movies.place(&self.history, cfg.placing(&ctx, src_path), &rec).await?;
        let arrival = Arrival {
            media_type: MEDIA_TYPE,
            external_ids: &rec.grabs.art_ids(&rec.about.external_ids),
            src: src_path,
            downloads_root: &cfg.downloads_root,
            library_root: &cfg.library_root,
            placed: &placed.path,
        };
        let settled = arrival.settled(&ART, &FANART).await;
        if let Some(problem) = settled.problem {
            self.history.record_failure(&rec.about.title, problem).await;
        }
        rec.about.art = settled.art;
        let (title, replaced) = (rec.about.title.clone(), rec.file_path.clone());
        rec.sidecars = palantarr_manager::subtitles::placed(
            &self.history,
            &title,
            cfg.shelves(),
            src_path,
            &placed,
            replaced.as_deref(),
        )
        .await;
        let rec = self.movies.file_placed(&self.history, cfg.shelves(), rec, &placed, &doubts).await?;
        tracing::info!(id = %rec.id, dest = %placed.path, method = ?placed.method, "imported movie file");

        rec.about
            .announce(&cfg.library_root, MEDIA_TYPE, &rec.id, &placed.path, rec.quality.clone(), placed.size_bytes)
            .await;

        Ok(Some(rec))
    }
}

/// A film not kept yet, as its download's name was `parsed`, kept as `id`
/// if its client names one.
fn new_film(id: Option<String>, parsed: &ParsedFilm) -> MovieRecord {
    MovieRecord {
        id: id.unwrap_or_else(|| film_id(&parsed.external_ids, &parsed.title, parsed.year)),
        about: Described {
            title: parsed.title.clone(),
            year: parsed.year,
            external_ids: parsed.external_ids.clone(),
            ..Default::default()
        },
        status: "downloading".into(),
        monitored: true,
        updated_at: Utc::now().to_rfc3339(),
        ..Default::default()
    }
}
