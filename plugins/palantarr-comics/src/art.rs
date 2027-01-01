//! A comic's art: its own cover, read from its archive; and its series'
//! cover in the series' folder, written from the first issue imported
//! there (as comic servers read it), and standing for an issue whose own
//! can't be read.

use std::path::Path;

use palantarr_manager::art;
use palantarr_sdk::runtime::PluginError;

use crate::{Comics, ComicsConfig};

/// A series' cover in its folder, as comic servers name it; written as the first.
const SERIES: &[&str] = &["cover", "folder", "poster"];

/// What [`of`] found.
struct Found {
    /// The comic's art, relative to the library.
    art: Option<String>,
    /// What went wrong on the way, for its history.
    problem: Option<String>,
}

/// The art of the comic at library file `rel` (under `library_root`): the
/// file itself when its own cover can be read from it, else its series
/// folder's cover. With `series`, that cover is written from its own when
/// the folder has none.
async fn of(library_root: &str, rel: &str, series: bool) -> Found {
    let (root, rel) = (library_root.to_owned(), rel.to_owned());
    palantarr_sdk::runtime::blocking(move || art_at(&root, &rel, series))
        .await
        .unwrap_or_else(|e| Found { art: None, problem: Some(format!("Couldn't read its cover: {e}")) })
}

impl Comics {
    /// The art of `title` at library file `rel` ([`of`]), what
    /// went wrong in its history.
    pub(crate) async fn art_of(&self, cfg: &ComicsConfig, title: &str, rel: &str, series: bool) -> Option<String> {
        let Found { art, problem } = of(&cfg.library_root, rel, series).await;
        if let Some(problem) = problem {
            self.history.record_failure(title, problem).await;
        }
        art
    }
}

/// Why a series' cover wasn't written, when it wasn't.
fn unwritten(put: Result<art::Put, PluginError>) -> Option<String> {
    put.err().map(|e| format!("Couldn't write its series' cover: {e}"))
}

fn art_at(library_root: &str, rel: &str, series: bool) -> Found {
    let lib = palantarr_sdk::local_path(library_root);
    let file = match palantarr_file_ops::safe_join(&lib, Path::new(rel)) {
        Ok(file) => file,
        Err(e) => return Found { art: None, problem: Some(format!("Couldn't read its cover: {e}")) },
    };
    let cover = palantarr_probe::cover(&file).ok().flatten().filter(|c| art::image_type(c).is_some());
    let dir = rel.rsplit_once('/').map(|(dir, _)| dir).filter(|d| !d.is_empty());
    let problem = match (&cover, file.parent().filter(|_| series && dir.is_some())) {
        (Some(cover), Some(folder)) => unwritten(art::put(folder, SERIES[0], cover)),
        _ => None,
    };
    let art = match cover {
        Some(_) => Some(rel.to_owned()),
        None => dir.and_then(|dir| art::in_folder(library_root, dir, SERIES)),
    };
    Found { art, problem }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_cover_that_cant_be_written_says_so() {
        let refused = unwritten(Err(PluginError::Upstream("no space left".into()))).unwrap();
        assert!(
            refused.starts_with("Couldn't write its series' cover: ") && refused.contains("no space left"),
            "{refused}"
        );
        assert_eq!(unwritten(Ok(art::Put::Kept("cover.jpg".into()))), None);
    }

    #[tokio::test]
    async fn a_file_out_of_the_library_is_a_problem_said_not_silence() {
        let lib = palantarr_sdk::testing::TempDir::new("art-outside");
        let found = of(&lib.path().to_string_lossy(), "../elsewhere.cbz", true).await;
        assert!(found.art.is_none());
        assert!(found.problem.unwrap().starts_with("Couldn't read its cover: "));
    }
}
