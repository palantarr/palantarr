//! `identify`: what a file or release is, if it's a film. From its name and
//! the folders above it, the type its history gives, catalogue ids already
//! known and the library.

use std::path::PathBuf;

use palantarr_manager::{Identifies, Named, Weighed, path};
use palantarr_sdk::{Candidate, Identified, IdentifyItem, runtime::PluginError};
use palantarr_titles::{episode, film, platform::SHARED_EXTENSIONS};

use crate::record::matches_movie_record;
use crate::{MEDIA_TYPE, MovieRecord, Movies, MoviesConfig};

impl Identifies for Movies {
    /// Each file, among the films kept.
    async fn identified_with(&self, cfg: &MoviesConfig, payload: serde_json::Value) -> Result<Identified, PluginError> {
        let library = self.movies.list().await?;
        let roots = cfg.roots();
        palantarr_manager::identify(payload, |item| identify(item, &library, &roots)).await
    }
}

/// What `item` may be, if a film; `library` is the films Movies keeps, and
/// `roots` its folders, which name no film.
pub fn identify(item: &IdentifyItem, library: &[MovieRecord], roots: &[PathBuf]) -> Option<Candidate> {
    let parsed = film::parse(&item.name);
    let above = path::above_item(item, roots);
    // An episode's name, or a season's folder above it. A number with no
    // season (`Episode 1`) may be a film's as well.
    let reads = matches!(episode::parse(&item.name).episode_match, None | Some(episode::EpisodeMatch::Numbered { .. }))
        && above.iter().all(|a| episode::season_folder(&a.name).is_none());
    let mut w = Weighed::start(item, MEDIA_TYPE, reads, "reads as an episode")?;
    let named = Named { title: parsed.title.clone(), year: parsed.year, external_ids: parsed.external_ids.clone() };
    let named = w.named(named, &above, |folder| {
        let f = film::parse(folder);
        Some(Named { title: f.title, year: f.year, external_ids: f.external_ids })
    })?;
    let shared = item.name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
    if let Some(ext) = shared.filter(|e| item.media_type.is_none() && SHARED_EXTENSIONS.contains(&e.as_str())) {
        w.holds_anything(&ext);
    }
    // `<name>.nfo` beside it, or its folder's `movie.nfo`.
    let sidecars = item
        .path
        .as_deref()
        .map(std::path::Path::new)
        .into_iter()
        .flat_map(|p| [p.with_extension("nfo"), p.with_file_name("movie.nfo")]);
    let sidecar = palantarr_manager::sidecar(sidecars);
    Some(w.candidate(item, MEDIA_TYPE, named, vec![], sidecar, |n| {
        let as_parsed =
            film::ParsedFilm { title: n.title.clone(), year: n.year, external_ids: n.external_ids.clone(), ..parsed };
        let rec = library.iter().find(|r| matches_movie_record(r, &as_parsed))?;
        Some(rec.about.named())
    }))
}
