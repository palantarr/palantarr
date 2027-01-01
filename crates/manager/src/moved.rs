//! Whose each file of a library is, for titles known by their files' bytes:
//! a file moved to where another title's was is still its own title's.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use palantarr_sdk::{DocFilter, DocQuery, runtime::PluginError};

use crate::{Collection, Graded, History, Judge, OWNED, off_runtime};

/// A library's file as a scan read it: its path there, and its bytes' hash.
#[derive(Clone, Copy, Debug)]
pub struct Read<'a> {
    pub path: &'a str,
    pub hash: &'a str,
}

/// What a scan finds of the files kept: whose moved, and whose were lost.
#[derive(Debug, Default, PartialEq)]
struct Moves<'a> {
    /// Each title whose file is at another's place now, and that place.
    moved: Vec<(String, &'a str)>,
    /// Each title whose file is gone, its place taken: by which title, and
    /// the place.
    lost: Vec<(String, String, &'a str)>,
}

/// The one of `kept` the file `at` in the library at `root` is of, among
/// those whose file `is_the_same`, byte for byte: one whose own is gone
/// (it's moved here), the nearest of several, else the first.
pub async fn of_these_bytes<'a, T: Graded>(
    kept: &'a [T],
    root: &Path,
    at: &str,
    is_the_same: impl Fn(&T) -> bool,
) -> Result<Option<&'a T>, PluginError> {
    let same: Vec<&T> = kept.iter().filter(|t| is_the_same(t)).collect();
    if same.is_empty() {
        return Ok(None);
    }
    let files: Vec<_> = same.iter().map(|t| t.file().map(|f| root.join(f))).collect();
    let gone = |f: Option<std::path::PathBuf>| f.is_none_or(|f| !f.is_file());
    let gone: Vec<bool> = off_runtime(move || files.into_iter().map(gone).collect()).await?;
    // The folders its place was in too, from the library's own.
    let near = |t: &T| {
        let folders = |f: &str| f.rsplit_once('/').map(|(dir, _)| dir.to_owned()).unwrap_or_default();
        let (was, is) = (folders(t.file().unwrap_or_default()), folders(at));
        was.split('/').zip(is.split('/')).take_while(|(a, b)| a == b).count()
    };
    let moved = same.iter().zip(gone).filter(|(_, gone)| *gone).map(|(t, _)| *t);
    Ok(moved.rev().max_by_key(|t| near(t)).or_else(|| same.first().copied()))
}

/// The files of `kept` not among those `read` that are in the library at
/// `root` still.
async fn there<T: Graded>(kept: &[T], root: &Path, read: &[Read<'_>]) -> Result<HashSet<String>, PluginError> {
    let known: HashSet<&str> = read.iter().map(|r| r.path).collect();
    let files = kept.iter().filter_map(|t| t.file()).filter(|f| !known.contains(f));
    let (files, root): (Vec<String>, _) = (files.map(str::to_owned).collect(), root.to_path_buf());
    off_runtime(move || files.into_iter().filter(|f| root.join(f).exists()).collect()).await
}

/// Whose each file `read` of a library is (`there`, those of its files not
/// read: [`there`]), of those at a place
/// one of `kept` is at: that one's while its bytes (`hash_of`) are what
/// they were, or are no other title's (changed where it is); else the title's
/// whose bytes they are, when its own place has them no longer.
fn moves<'r, T: Graded>(
    kept: &[T],
    there: &HashSet<String>,
    read: &[Read<'r>],
    hash_of: impl Fn(&T) -> Option<&str>,
) -> Moves<'r> {
    let now: HashMap<&str, &str> = read.iter().map(|r| (r.path, r.hash)).collect();
    let left = |t: &T| {
        t.file().is_none_or(|f| match now.get(f) {
            Some(hash) => hash_of(t) != Some(*hash),
            // One that's there and couldn't be read hasn't moved.
            None => !there.contains(f),
        })
    };
    let mut found = Moves::default();
    for r in read {
        let here: Vec<&T> = kept.iter().filter(|t| t.file() == Some(r.path)).collect();
        let unknown = here.iter().any(|t| hash_of(t).is_none());
        let is = |t: &&T| hash_of(t) == Some(r.hash);
        let own = here.iter().copied().find(is);
        let Some(whose) = own.or_else(|| {
            let mut others = kept.iter().filter(|_| !here.is_empty() && !unknown);
            others.find(|t| is(t) && left(t) && !found.moved.iter().any(|(id, _)| id == t.key()))
        }) else {
            continue;
        };
        if own.is_none() {
            found.moved.push((whose.key().to_owned(), r.path));
        }
        let others = here.into_iter().filter(|t| hash_of(t).is_some_and(|h| h != r.hash));
        found.lost.extend(others.map(|t| (t.key().to_owned(), whose.about().title.clone(), r.path)));
    }
    found.lost.retain(|(id, ..)| !found.moved.iter().any(|(moved, _)| moved == id));
    found
}

impl<T: Graded + PartialEq> Collection<T> {
    /// Keeps each of `kept` whose file was moved to another's place where
    /// it is now, among the files `read` of the library at `root` (at least
    /// those at a place one of `kept` is at); and one whose file is gone,
    /// its place taken, without one ([`Self::lost`]). `hash_of` is a
    /// title's file's hash, as it was last read.
    pub async fn follow_moves(
        &self,
        history: &History,
        kept: &mut Vec<T>,
        root: &Path,
        read: &[Read<'_>],
        hash_of: impl Fn(&T) -> Option<&str>,
    ) -> Result<(), PluginError> {
        let Moves { moved, lost } = moves(kept, &there(kept, root, read).await?, read, hash_of);
        let of = |kept: &[T], id: &str| kept.iter().find(|t| t.key() == id).cloned();
        // Moved first: stopped between, the next scan finds two at one place
        // and whose bytes are there.
        for (id, path) in moved {
            let Some(mut title) = of(kept, &id) else { continue };
            title.filed(path.to_owned(), None);
            if !OWNED.contains(&title.status()) {
                Judge::new(T::MEDIA_TYPE).settle(&mut title).await?;
            }
            self.keep(kept, title).await?;
        }
        for (id, whose, path) in lost {
            let Some(mut title) = of(kept, &id) else { continue };
            title.unfiled();
            history.file_lost(&title.about().title, path, &whose).await;
            self.keep(kept, title).await?;
        }
        Ok(())
    }
}

impl<T: Graded> Collection<T> {
    /// Every other title kept as the file at `path`, `whose` own now, is
    /// without one: its file was gone, or `whose` couldn't be put there.
    pub(crate) async fn lost(&self, history: &History, path: &str, whose: &T) -> Result<(), PluginError> {
        for mut title in self.query(&DocQuery::default().and(DocFilter::eq("file_path", path))).await? {
            if title.key() != whose.key() {
                title.unfiled();
                history.file_lost(&title.about().title, path, &whose.about().title).await;
                self.put(&title).await?;
            }
        }
        Ok(())
    }
}
