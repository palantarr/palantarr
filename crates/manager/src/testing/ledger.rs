//! Every byte a library ever had, by its digest: each is still in the
//! library or the recycle folder, unless a person deleted it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::hash::hash_file;

/// A library and its recycle folder, and the files seen in them.
pub struct Ledger {
    library: PathBuf,
    recycle: PathBuf,
    /// Each file the library had, by its SHA-1: where it was first seen.
    had: BTreeMap<String, String>,
    /// What each path of the library last held, whatever its case.
    at: BTreeMap<String, String>,
    /// The library, and the recycle folder's files, at the last look.
    last: (BTreeMap<PathBuf, String>, BTreeSet<PathBuf>),
    /// Those a person deleted the last of.
    deleted: BTreeSet<String>,
    /// Those a person deleted a copy of.
    ever_deleted: BTreeSet<String>,
}

/// A file recycled since the look before.
#[derive(Debug)]
pub struct Recycled {
    /// Where it is now.
    pub at: PathBuf,
    pub sha1: String,
    /// Where in the library it no longer is.
    pub from: Vec<PathBuf>,
}

/// A manager's own list of a folder's titles, rewritten as they change: no
/// title's file.
fn is_list(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == "gamelist.xml")
}

/// `path` as a system that ignores case has it.
fn uncased(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// The files under `root`, its lists left out, in order.
pub fn titles_files(root: &Path) -> Vec<PathBuf> {
    let mut files = palantarr_file_ops::files_under(root, 12);
    files.retain(|f| !is_list(f));
    files.sort();
    files
}

/// The files under `root`, each by its digest.
async fn digests(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut held = BTreeMap::new();
    for file in titles_files(root) {
        let hashed = hash_file(file.clone()).await.expect("a file the test can read");
        held.insert(file, hashed.sha1);
    }
    held
}

impl Ledger {
    pub fn new(library: &Path, recycle: &Path) -> Self {
        Self {
            library: library.into(),
            recycle: recycle.into(),
            had: BTreeMap::new(),
            at: BTreeMap::new(),
            last: Default::default(),
            deleted: BTreeSet::new(),
            ever_deleted: BTreeSet::new(),
        }
    }

    /// A person deletes `file` from the library.
    pub async fn delete(&mut self, file: &Path) {
        let hashed = hash_file(file.to_path_buf()).await.expect("a file the test can read");
        self.ever_deleted.insert(hashed.sha1.clone());
        self.deleted.insert(hashed.sha1);
        std::fs::remove_file(file).expect("deleted");
    }

    /// Whether a person deleted what `path` last held, or a copy of it.
    pub fn deleted_from(&self, path: &Path) -> bool {
        self.at.get(&uncased(path)).is_some_and(|d| self.ever_deleted.contains(d))
    }

    /// Looks at both folders: what the library has now is had from now on.
    /// What was recycled since the look before; an error when something it
    /// had is in neither, or when something hidden or half written is left.
    pub async fn check(&mut self) -> Result<Vec<Recycled>, String> {
        let (library, recycle) = (digests(&self.library).await, digests(&self.recycle).await);
        for file in library.keys().chain(recycle.keys()) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') || name.contains("palantarr-tmp") {
                return Err(format!("left behind: {}", file.display()));
            }
        }
        for (file, digest) in &library {
            // There again, or another copy of it: had, as any other.
            self.deleted.remove(digest);
            self.at.insert(uncased(file), digest.clone());
            self.had.entry(digest.clone()).or_insert_with(|| file.display().to_string());
        }
        let now: BTreeSet<&String> = library.values().chain(recycle.values()).collect();
        let lost = self.had.iter().filter(|(d, _)| !now.contains(d) && !self.deleted.contains(*d));
        let lost: Vec<&str> = lost.map(|(_, at)| at.as_str()).collect();
        match lost.as_slice() {
            [] => Ok(self.looked(library, &recycle)),
            lost => Err(format!("in neither the library nor the recycle folder: {}", lost.join(", "))),
        }
    }

    /// What of `recycle` is new since the last look, this one now the last.
    fn looked(&mut self, library: BTreeMap<PathBuf, String>, recycle: &BTreeMap<PathBuf, String>) -> Vec<Recycled> {
        let new = recycle.iter().filter(|(at, _)| !self.last.1.contains(*at));
        let left = |sha1: &String| {
            let had = self.last.0.iter().filter(|(at, held)| *held == sha1 && library.get(*at) != Some(sha1));
            had.map(|(at, _)| at.clone()).collect()
        };
        let new = new.map(|(at, sha1)| Recycled { at: at.clone(), sha1: sha1.clone(), from: left(sha1) }).collect();
        self.last = (library, recycle.keys().cloned().collect());
        new
    }

    /// The library's files at the last look, each by its digest.
    pub fn library(&self) -> &BTreeMap<PathBuf, String> {
        &self.last.0
    }

    /// The files of both folders, each by its digest: to compare.
    pub async fn now(&self) -> BTreeMap<PathBuf, String> {
        let mut all = digests(&self.library).await;
        all.extend(digests(&self.recycle).await);
        all
    }
}
