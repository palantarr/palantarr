//! A long run's folders, on one disk or two, and what of them fails.

#[cfg(windows)]
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use palantarr_manager::testing::ledger::titles_files;
use palantarr_sdk::testing::TempDir;

use super::{beside::OFFERED, steps::Fault, unique};

/// A second disk, where there is one: `PALANTARR_TEST_OTHER_DISK`, or on
/// Linux its memory's filesystem.
fn other_disk() -> Option<PathBuf> {
    let named = std::env::var_os("PALANTARR_TEST_OTHER_DISK").map(PathBuf::from);
    named.or_else(|| cfg!(target_os = "linux").then(|| "/dev/shm".into())).filter(|d| d.is_dir())
}

/// A manager's folders, on one disk or two.
pub(super) struct Folders {
    /// The run's own folder.
    at: PathBuf,
    /// It too, where it's a temporary one.
    _tmp: Option<TempDir>,
    other: Option<PathBuf>,
}

impl Folders {
    /// In `root`, all on one disk; without one, in a temporary folder, the
    /// downloads on the other disk for an odd `seed`, where there's one.
    pub(super) fn new(root: Option<&Path>, seed: u64) -> Self {
        let name = format!("palantarr-long-run-{}-{}", std::process::id(), unique());
        let tmp = root.is_none().then(|| TempDir::new("long-run"));
        let other = other_disk().filter(|_| root.is_none() && seed % 2 == 1).map(|d| d.join(&name));
        let at = tmp.as_ref().map(|t| t.path().to_path_buf());
        let at = at.or_else(|| root.map(|r| r.join(&name))).expect("one or the other");
        let folders = Folders { at, _tmp: tmp, other };
        for at in [folders.library(), folders.downloads(), folders.recycle(), folders.offered()] {
            std::fs::create_dir_all(&at).unwrap();
            // A container's user writes there too.
            #[cfg(unix)]
            set_mode(&at, 0o777);
        }
        folders
    }

    pub(super) fn at(&self) -> &Path {
        &self.at
    }

    /// Where its downloads are offered from, with a real client.
    pub(super) fn offered(&self) -> PathBuf {
        self.at.join(OFFERED)
    }

    pub(super) fn library(&self) -> PathBuf {
        self.at.join("library")
    }

    pub(super) fn downloads(&self) -> PathBuf {
        self.other.clone().unwrap_or_else(|| self.at.clone()).join("downloads")
    }

    pub(super) fn recycle(&self) -> PathBuf {
        self.at.join("recycle")
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        if let Some(other) = &self.other {
            let _ = std::fs::remove_dir_all(other);
        }
        let _ = std::fs::remove_dir_all(&self.at);
    }
}

/// Part of the disk, failing until this is dropped.
pub(super) struct Broken {
    recycle: Option<PathBuf>,
    #[cfg(windows)]
    _held: Vec<palantarr_file_ops::testing::Unreadable>,
    #[cfg(unix)]
    read_only: Vec<PathBuf>,
}

/// Every folder of `root`, it too.
#[cfg(unix)]
fn folders_of(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    let mut n = 0;
    while let Some(at) = found.get(n).cloned() {
        found.extend(std::fs::read_dir(at).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        n += 1;
    }
    found
}

#[cfg(unix)]
fn set_mode(folder: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode));
}

impl Broken {
    pub(super) fn new(fault: Fault, folders: &Folders) -> Self {
        let library = fault == Fault::Library;
        let recycle = (!library).then(|| folders.recycle());
        if let Some(at) = &recycle {
            std::fs::rename(at, at.with_extension("aside")).unwrap();
            std::fs::write(at, "a file, not a folder").unwrap();
        }
        #[cfg(windows)]
        let _held = {
            let mut files = if library { titles_files(&folders.library()) } else { vec![] };
            // Two links to one file: held by either.
            let mut seen = BTreeSet::new();
            files.retain(|f| seen.insert(std::fs::read(f).unwrap()));
            files.iter().map(|f| palantarr_file_ops::testing::Unreadable::file(f)).collect()
        };
        #[cfg(unix)]
        let read_only = {
            let all = if library { folders_of(&folders.library()) } else { vec![] };
            all.iter().for_each(|d| set_mode(d, 0o555));
            all
        };
        Broken {
            recycle,
            #[cfg(windows)]
            _held,
            #[cfg(unix)]
            read_only,
        }
    }
}

impl Drop for Broken {
    fn drop(&mut self) {
        if let Some(at) = &self.recycle {
            std::fs::remove_file(at).unwrap();
            std::fs::rename(at.with_extension("aside"), at).unwrap();
        }
        #[cfg(unix)]
        self.read_only.iter().for_each(|d| set_mode(d, 0o755));
    }
}
