//! The files a download brought for one game: a disc's sheet with its data,
//! more of its discs, an update beside it ([`crate::sets`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use palantarr_manager::off_runtime;
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::sheet;

use crate::names::{Headed, all_headed, headed, is_game_file};
use crate::sets::{self, COPY, File, Member, Set};
use crate::together::{known_by, named};

/// How deep a download's folder is read.
const DEPTH: usize = 4;

/// A game's files where they were downloaded to: the first opens it.
#[derive(Clone, Debug)]
pub(crate) struct Brought {
    root: PathBuf,
    files: Vec<Member>,
    /// What it's known by ([`known_by`]).
    known: String,
}

impl Brought {
    /// Of the games in a finished download at `path`, the largest.
    pub async fn largest(path: &Path) -> Result<Option<Self>, PluginError> {
        let wanted = palantarr_manager::downloaded(path, may_open).await?;
        if wanted.is_empty() {
            return Ok(None);
        }
        let is_file = wanted == [path];
        let root = if is_file { path.parent().unwrap_or(path) } else { path };
        let (files, sizes) = if is_file { (wanted.clone(), HashMap::new()) } else { under(root, DEPTH).await? };
        let sets = games(root, &files).await?;
        let size = |edition: &[Member]| -> u64 { edition.iter().filter_map(|(path, _)| sizes.get(path)).sum() };
        // Samples aren't wanted.
        let kept: HashSet<String> = if is_file { HashSet::new() } else { relative(root, &wanted).collect() };
        let real = |path: &str| is_file || kept.contains(path);
        let copies = sets.iter().flat_map(|s| s.editions.iter().map(move |e| (s, e))).filter(|(_, e)| real(&e[0].0));
        let largest = copies.enumerate().max_by_key(|(i, (_, e))| (size(e), std::cmp::Reverse(*i)));
        Ok(largest.map(|(_, (set, edition))| Self::of(root, set, edition, &sizes)))
    }

    /// The game whose file is `file`, with what goes with it there.
    pub async fn holding(file: &Path) -> Result<Self, PluginError> {
        let folder = file.parent().unwrap_or(Path::new(""));
        // A disc's own folder: the others are beside it.
        let of_a_disc = folder.file_name().is_some_and(|n| sheet::disc(&n.to_string_lossy()).is_some());
        let root = folder.parent().filter(|_| of_a_disc).unwrap_or(folder);
        let (files, sizes) = under(root, 2).await?;
        let sets = games(root, &files).await?;
        let own = relative(root, &[file.to_path_buf()]).next().unwrap_or_default();
        let mut copies = sets.iter().flat_map(|s| s.editions.iter().map(move |e| (s, e)));
        Ok(match copies.find(|(_, e)| e[0].0 == own) {
            Some((set, edition)) => Self::of(root, set, edition, &sizes),
            None => Self { root: root.to_path_buf(), files: vec![(own.clone(), None)], known: own },
        })
    }

    fn of(root: &Path, set: &Set, edition: &[Member], sizes: &HashMap<String, u64>) -> Self {
        let known = known_by(edition, |path| sizes.get(path).copied()).to_owned();
        Self { root: root.to_path_buf(), files: edition.iter().chain(&set.extras).cloned().collect(), known }
    }

    /// The file that opens it.
    pub fn file(&self) -> PathBuf {
        self.root.join(&self.files[0].0)
    }

    /// The file whose bytes it's known by.
    pub fn known(&self) -> PathBuf {
        self.root.join(&self.known)
    }

    /// The others, and what each is beside it.
    pub fn others(&self) -> impl Iterator<Item = (PathBuf, &'static str)> {
        self.files.iter().skip(1).map(|(path, kind)| (self.root.join(path), kind.unwrap_or(COPY)))
    }
}

/// Those of `files`, waiting under `root`, that open a game each: the rest
/// come with one.
pub(crate) async fn openers(root: &Path, files: &[PathBuf]) -> Result<HashSet<PathBuf>, PluginError> {
    let sets = games(root, files).await?;
    Ok(sets.iter().flat_map(|s| &s.editions).map(|e| root.join(&e[0].0)).collect())
}

/// Whether a download is looked at for the file at `path`: a game's, by its
/// name or its header (so it may be read; one that can't be may be one), or a
/// disc's sheet.
pub(crate) fn may_open(path: &Path) -> bool {
    is_game_file(path) || sheet::rank(&path.to_string_lossy()).is_some() || headed(path).map_or(true, |on| on.is_some())
}

/// The games `files`, under `root`, are.
async fn games(root: &Path, files: &[PathBuf]) -> Result<Vec<Set>, PluginError> {
    let Headed { roms, unread } = all_headed(files).await?;
    for why in unread {
        palantarr_sdk::log::warn!("a file whose header can't be read isn't taken for a game's: {why}");
    }
    let headed: HashSet<String> =
        relative(root, files).zip(files).filter(|(_, f)| roms.contains_key(*f)).map(|(path, _)| path).collect();
    let files: Vec<String> = relative(root, files).collect();
    let names = named(root, files.iter().map(String::as_str)).await?;
    let file = |path: &String| {
        let mut file = File::at(path, "", None, &[]);
        file.platform = (is_game_file(Path::new(path)) || headed.contains(path)).then(String::new);
        file.names = names.get(path).cloned().unwrap_or_default();
        file
    };
    Ok(sets::of(&files.iter().map(file).collect::<Vec<_>>()))
}

/// The files under `root` (`depth` folders down), and their sizes by their
/// paths from it, read on a blocking thread.
async fn under(root: &Path, depth: usize) -> Result<(Vec<PathBuf>, HashMap<String, u64>), PluginError> {
    let root = root.to_path_buf();
    off_runtime(move || {
        let files = palantarr_file_ops::files_under(&root, depth);
        let size = |f: &PathBuf| std::fs::metadata(f).map_or(0, |m| m.len());
        let sizes = relative(&root, &files).zip(files.iter().map(size)).collect();
        (files, sizes)
    })
    .await
}

/// `files` by their paths from `root`, `/`-separated.
fn relative<'a>(root: &'a Path, files: &'a [PathBuf]) -> impl Iterator<Item = String> + 'a {
    files.iter().map(move |f| f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/"))
}
