//! The covers this manager keeps that a source took from a title's own
//! file, known by their bytes: each gives way to art made for the title, and
//! one a person changed or put there is theirs, never touched. Remembered
//! with a file ([`FileRecord::cover_asked`]), of the title or of its folder.

use std::path::{Path, PathBuf};

use palantarr_sdk::runtime::PluginError;
use palantarr_sdk::{DocFilter, DocQuery, FilterOp};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Collection;
use crate::art::{self, Put};
use crate::coverless::Asked;
use crate::file_tags::{self, FileRecord};

/// A picture taken from a title's file, as it was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    /// Where it was, relative to the library.
    pub path: String,
    /// Its bytes'.
    pub sha1: String,
}

impl Taken {
    /// The one just written `at`, of `bytes`, in library folder `dir`.
    pub(crate) fn written(dir: &str, at: &Path, bytes: &[u8]) -> Option<Self> {
        Some(Taken { path: art::in_dir(dir, at)?, sha1: crate::hash::hashes(bytes).ok()?.sha1 })
    }

    fn at(&self, library_root: &str) -> Result<PathBuf, PluginError> {
        art::library_folder(library_root, &self.path)
    }

    /// Whether what's there is it still, byte for byte.
    pub(crate) fn stands(&self, library_root: &str) -> bool {
        let Ok(at) = self.at(library_root) else { return false };
        match std::fs::File::open(&at).and_then(crate::hash::hashes) {
            Ok(now) => now.sha1 == self.sha1,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(cover = %at.display(), error = %e, "whether it's as it was taken isn't known: left");
                }
                false
            }
        }
    }

    /// Removes it, if it stands.
    pub(crate) fn give_way(&self, library_root: &str) {
        if self.stands(library_root)
            && let Ok(at) = self.at(library_root)
            && let Err(e) = std::fs::remove_file(&at)
        {
            tracing::warn!(cover = %at.display(), error = %e, "a cover taken from its title's file wasn't removed");
        }
    }

    /// [`art::put`] in its place, itself gone once that's written: someone's
    /// own of that name is kept over both, as is it when it doesn't stand.
    pub(crate) fn replaced(
        &self,
        library_root: &str,
        dir: &Path,
        name: &str,
        bytes: &[u8],
    ) -> Result<Put, PluginError> {
        let at = self.at(library_root)?;
        if !self.stands(library_root) {
            return Ok(Put::Kept(at));
        }
        let put = art::put_but(dir, name, bytes, Some(&at))?;
        if put.path() != at {
            self.give_way(library_root);
        }
        Ok(put)
    }
}

/// The one of `taken` that's the picture `there`, relative to the library.
pub(crate) fn of<'a>(taken: &'a [Taken], library_root: &str, there: &str) -> Option<&'a Taken> {
    taken.iter().find(|t| t.path == there && t.stands(library_root))
}

/// Every one kept with the library's files. When they can't be read, none,
/// which is logged: every picture is then left as it is.
pub(crate) async fn all() -> Vec<Taken> {
    let asked = DocQuery::default().and(DocFilter::new("cover_asked.taken", FilterOp::Ne, Value::Null));
    let kept = Collection::<FileRecord>::default().query(&asked).await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "which covers were taken from files isn't known: all are left");
        vec![]
    });
    kept.into_iter().filter_map(|r| r.cover_asked).flat_map(|a| a.taken).collect()
}

/// Keeps `left`, remembered with files that are gone, with one of `files`
/// under the folder each is in: its title's new file may be any of them.
pub(crate) async fn handed_on(left: Vec<Taken>, files: &[String]) -> Result<(), PluginError> {
    let records = Collection::<FileRecord>::default();
    for taken in left {
        let dir = taken.path.rsplit_once('/').map_or("", |(dir, _)| dir);
        let under = |f: &&String| dir.is_empty() || f.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'));
        let Some(file) = files.iter().find(under) else { continue };
        let _held = records.held(&crate::path::id(file)).await?;
        let Some(mut record) = file_tags::record(file).await? else { continue };
        let asked: &mut Asked = record.cover_asked.get_or_insert_default();
        if !asked.taken.contains(&taken) {
            asked.taken.push(taken);
            records.put(&record).await?;
        }
    }
    Ok(())
}
