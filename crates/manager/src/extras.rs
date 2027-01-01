//! A library's extras ([`palantarr_titles::extra`]): files of the titles
//! they're of, and no titles themselves.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use palantarr_sdk::ItemFile;
use palantarr_titles::{
    disc,
    extra::{self, ExtraKind},
};
use serde::{Deserialize, Serialize};

/// An extra kept with its title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    /// Relative to the library.
    pub path: String,
    pub kind: ExtraKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// The extras a scan found among a library's files.
#[derive(Clone, Debug, Default)]
pub struct Extras(BTreeMap<String, (Extra, Vec<String>)>);

impl Extras {
    /// Those among `files`, the videos of the library at `root`.
    pub async fn among(root: &Path, files: &[PathBuf]) -> Self {
        let named: Vec<String> = files.iter().filter_map(|f| relative(root, f)).collect();
        let mut found = BTreeMap::new();
        for (path, extra::Extra { kind, of }) in extra::extras(&named) {
            let size_bytes = crate::sized(&root.join(&path)).await;
            found.insert(path.clone(), (Extra { path, kind, size_bytes }, of));
        }
        Self(found)
    }

    /// `files` without them.
    pub fn without(&self, root: &Path, mut files: Vec<PathBuf>) -> Vec<PathBuf> {
        files.retain(|f| !relative(root, f).is_some_and(|f| self.has(&f)));
        files
    }

    pub fn has(&self, file: &str) -> bool {
        self.0.contains_key(file)
    }

    /// `file` is no extra: it's kept as a title a person had a hand in.
    pub fn leave(&mut self, file: &str) {
        self.0.remove(file);
    }

    /// The videos the extra `file` is of.
    pub fn titles_of(&self, file: &str) -> &[String] {
        self.0.get(file).map_or(&[], |(_, of)| of)
    }

    /// Those of the video `file`.
    pub fn of(&self, file: &str) -> Vec<Extra> {
        let its = self.0.values().filter(|(_, of)| of.iter().any(|t| t == file));
        its.map(|(extra, _)| extra.clone()).collect()
    }

    pub fn all(&self) -> Vec<Extra> {
        self.0.values().map(|(extra, _)| extra.clone()).collect()
    }

    /// Their files, in the library at `root`.
    pub fn files(&self, root: &Path) -> impl Iterator<Item = PathBuf> {
        self.0.keys().map(move |file| root.join(file))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A title's own `files`, then its `extras`, each of its kind; one with no
/// file of its own has none to come with.
pub fn with_extras(mut files: Vec<ItemFile>, extras: &[Extra]) -> Vec<ItemFile> {
    if !files.is_empty() {
        let kind = |e: &Extra| Some(e.kind.as_str().to_owned());
        files.extend(extras.iter().map(|e| ItemFile { kind: kind(e), ..ItemFile::new(&e.path, e.size_bytes) }));
    }
    files
}

/// Whether an item's `file` is an extra of it ([`with_extras`]).
pub(crate) fn is_extra(file: &ItemFile) -> bool {
    file.kind.as_deref().is_some_and(ExtraKind::is_one)
}

/// Those of `files`, brought by the download at `from`, that are extras of
/// the others.
pub fn extras_brought(from: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let titles = without_extras(from.parent().unwrap_or(from), files.to_vec(), |_| true);
    files.iter().filter(|f| !titles.contains(f)).cloned().collect()
}

/// `files`, brought by downloads each a file or a folder of `root`, without
/// the extras of the kinds `left_out`: what's called one, where its download
/// brought more.
pub(crate) fn without_extras(root: &Path, files: Vec<PathBuf>, left_out: impl Fn(ExtraKind) -> bool) -> Vec<PathBuf> {
    let named: Vec<_> = files.iter().map(|f| relative(root, f).filter(|_| disc::is_library_video(f))).collect();
    let beside = extra::extras(&named.iter().flatten().cloned().collect::<Vec<_>>());
    let is_title = |name: &str| !beside.contains_key(name) && extra::reads_as_extra(name).is_none();
    let brought_title: HashSet<&str> =
        named.iter().flatten().filter(|name| is_title(name)).map(|name| download_of(name)).collect();
    let is_extra = |name: &str| {
        let alike = || extra::reads_as_extra(name).filter(|_| brought_title.contains(download_of(name)));
        beside.get(name).map(|e| e.kind).or_else(alike).is_some_and(&left_out)
    };
    let kept = files.into_iter().zip(&named).filter(|(_, name)| !name.as_deref().is_some_and(is_extra));
    kept.map(|(file, _)| file).collect()
}

/// The file or folder of the downloads that brought `name`.
fn download_of(name: &str) -> &str {
    name.split('/').next().unwrap_or(name)
}

/// `file` of the library at `root`, relative to it and `/`-separated.
fn relative(root: &Path, file: &Path) -> Option<String> {
    Some(file.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}
