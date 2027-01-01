//! Files gone from a library: deleted, or moved away, by hand. Each title's
//! is said and shown missing, and isn't fetched again until it's asked for.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use palantarr_sdk::runtime::{PluginError, blocking};
use serde::{Deserialize, Serialize};

use crate::{Collection, History, Keyed, ScanSummary, off_runtime};

/// The status of a [`Graded`](crate::Graded) title whose file is gone from
/// its library: neither [`OWNED`](crate::OWNED) nor
/// [`COMING`](crate::COMING).
pub const MISSING: &str = "missing";

/// A title's file that's gone: where it was.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missing {
    /// Relative to the library.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// A title whose files are in a library.
pub trait Shelved: Keyed {
    /// Its files, relative to the library.
    fn files(&self) -> Vec<&str>;
    /// Every file of the library it holds: those, and any beside them.
    fn held(&self) -> Vec<String> {
        self.files().into_iter().map(str::to_owned).collect()
    }
    /// Its file at `from` is called `to` now.
    fn respelled(&mut self, from: &str, to: &str);
    /// Whether a file of its was imported from one called `name`.
    fn came_as(&self, name: &str) -> bool;
    /// Whether it's to come: wanted, or being fetched.
    fn coming(&self) -> bool;
    /// Its file at `path` is gone: without it, and missing. What was, as
    /// history names it (the title, or each part of it).
    fn file_gone(&mut self, path: &str) -> Vec<String>;
    /// The file it's missing, where it's kept to be given back.
    fn missing(&self) -> Option<&Missing> {
        None
    }
    /// The file it was [`missing`](Self::missing) is back.
    fn file_back(&mut self) {}
}

impl<T: Shelved> Collection<T> {
    /// Gives each title [`missing`](Shelved::missing) a file that's back in
    /// the library at `root` (its size what it was, and no other title's)
    /// that file. One that can't be looked for is still missing, and
    /// `summary` says why.
    pub(crate) async fn files_back(&self, root: &Path, summary: &mut ScanSummary) -> Result<(), PluginError> {
        let kept = self.list().await?;
        let held: HashSet<&str> = kept.iter().flat_map(Shelved::files).collect();
        let missed = kept.iter().filter_map(|t| Some((t, t.missing().filter(|m| !held.contains(m.path.as_str()))?)));
        let (titles, files): (Vec<_>, Vec<_>) = missed.map(|(t, m)| (t, (root.join(&m.path), m.size_bytes))).unzip();
        if files.is_empty() {
            return Ok(());
        }
        let back = |(file, size): (PathBuf, Option<u64>)| match std::fs::metadata(&file) {
            Ok(m) => Ok(m.is_file() && size.is_none_or(|size| size == m.len())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(format!("{}: whether it's back can't be told: {e}", file.display())),
        };
        let back: Vec<_> = off_runtime(move || files.into_iter().map(back).collect()).await?;
        for (title, back) in titles.into_iter().zip(back) {
            match back {
                Ok(true) => {}
                Ok(false) => continue,
                Err(why) => {
                    summary.failures.push(why);
                    continue;
                }
            }
            let mut title = title.clone();
            title.file_back();
            self.put(&title).await?;
        }
        Ok(())
    }

    /// Each title whose file is gone from the library at `root` is missing
    /// it ([`Shelved::file_gone`]), said in `history` and counted in
    /// `summary`. A file that can't be looked for isn't gone, nor is any
    /// while the library holds nothing at all: its disk isn't there.
    pub(crate) async fn files_gone(
        &self,
        history: &History,
        root: &Path,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        let kept = self.list().await?;
        let files: Vec<(String, String)> =
            kept.iter().flat_map(|t| t.files().into_iter().map(|f| (t.key().to_owned(), f.to_owned()))).collect();
        if files.is_empty() {
            return Ok(());
        }
        let (at, had) = (root.to_owned(), files.len());
        let looked = blocking(move || {
            let empty = std::fs::read_dir(&at)?.next().is_none();
            let gone = |f: &(String, String)| matches!(at.join(&f.1).try_exists(), Ok(false));
            Ok::<_, std::io::Error>((empty, files.into_iter().filter(gone).collect::<Vec<_>>()))
        });
        let (empty, mut gone) = match looked.await.and_then(|read| read) {
            Ok(looked) => looked,
            Err(e) => {
                summary.failures.push(format!("{}: {e}", root.display()));
                return Ok(());
            }
        };
        if empty {
            let why = "it's empty, though files are kept in it: is its disk there? None is taken as deleted";
            summary.failures.push(format!("{} ({had} file(s)): {why}", root.display()));
            return Ok(());
        }
        gone.dedup();
        for (key, path) in gone {
            let _held = self.held(&key).await?;
            // As it is now: an import may have changed it since.
            let Some(mut title) = self.get(&key).await?.filter(|t| t.files().contains(&path.as_str())) else {
                continue;
            };
            for what in title.file_gone(&path) {
                history.file_missing(&what, &path).await;
            }
            self.put(&title).await?;
            summary.missing += 1;
        }
        Ok(())
    }
}
