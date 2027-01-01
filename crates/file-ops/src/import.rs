//! A file brought into a library, over what's there or not: no file of
//! the library's is replaced that isn't whole in the recycle folder first.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use crate::{
    error::{FileOpsError, Result, io_err},
    fs::{canonicalize, listed_under, same_entry, same_file},
    recycle::{canonical_dir, folders_beside, keep_copy, recycle_folder, remove_empty},
    transfer::{
        ImportMethod, Staging, atomic_move, copy_whole, ensure_source_file, hardlink_or_copy, place, rename,
        same_but_for_case,
    },
};

/// What [`import_into`] or [`import_folder`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub method: ImportMethod,
    /// Where the file or folder that was at the destination went.
    pub recycled: Option<PathBuf>,
}

/// Held while a file is replaced: of two imports to one place, the second
/// recycles what the first put there.
static REPLACING: Mutex<()> = Mutex::new(());

/// Brings `src` to `dest` in `library`: moved when it's one of the
/// library's own, else hardlinked or copied. The same file already (one
/// path, or a hardlink of it): nothing changes.
///
/// Another file at `dest` is replaced in this order, so that whatever
/// step fails or is the last one run, `dest` is the old file or the new
/// one, whole, and the old one is there or in `recycle_dir`:
///
/// 1. `src` is linked or copied to a staging file beside `dest`;
/// 2. the old file is linked or copied into `recycle_dir`, staying where
///    it is; when it can't be, nothing is replaced
///    ([`FileOpsError::NotRecycled`]);
/// 3. the staging file is renamed over the old one; when it can't be, what
///    step 2 put in `recycle_dir` is taken out again
///    ([`FileOpsError::NotReplaced`]);
/// 4. `src` is removed, if it was moved.
pub fn import_into(library: &Path, src: &Path, dest: &Path, recycle_dir: &Path) -> Result<Imported> {
    ensure_source_file(src)?;
    let own = is_own(library, src)?;
    if fs::symlink_metadata(dest).is_err() || same_entry(src, dest) {
        match if own { atomic_move(src, dest) } else { hardlink_or_copy(src, dest) } {
            // One appeared there meanwhile.
            Err(FileOpsError::AlreadyExists { .. }) => {}
            done => return done.map(|method| Imported { method, recycled: None }),
        }
    }
    replace(library, src, dest, recycle_dir, own)
}

/// Whether `src` is in `library` already.
fn is_own(library: &Path, src: &Path) -> Result<bool> {
    Ok(canonicalize(src).map_err(|e| io_err(src, e))?.starts_with(canonical_dir(library)?))
}

/// How something came: by a hardlink or a copy, and what it was brought
/// from gone or not.
fn brought(linked: bool, moved: bool) -> ImportMethod {
    match (linked, moved) {
        (true, true) => ImportMethod::Rename,
        (true, false) => ImportMethod::Hardlink,
        (false, true) => ImportMethod::CrossDeviceCopyAndRemove,
        (false, false) => ImportMethod::Copy,
    }
}

/// [`import_into`] over the file at `dest`.
fn replace(library: &Path, src: &Path, dest: &Path, recycle_dir: &Path, own: bool) -> Result<Imported> {
    // A symlink at `dest` is no file of its own: it's replaced.
    let in_place = || !dest.is_symlink() && same_file(src, dest);
    let unchanged = Imported { method: ImportMethod::InPlace, recycled: None };
    if in_place() {
        return Ok(unchanged);
    }
    let staged = Staging::for_copy(dest)?;
    let linked = fs::hard_link(src, staged.path()).is_ok();
    if !linked {
        copy_whole(src, staged.path())?;
    }

    let _turn = REPLACING.lock().unwrap_or_else(PoisonError::into_inner);
    if in_place() {
        return Ok(unchanged);
    }
    let kept = keep_copy(library, dest, recycle_dir)
        .map_err(|e| FileOpsError::NotRecycled { path: dest.to_path_buf(), source: Box::new(e) })?;
    if let Err(source) = place(staged.path(), dest, true) {
        // Still staged, it wasn't renamed: the old file is where it was.
        let recycled = if staged.path().exists() { kept.undo(dest) } else { Some(kept.at) };
        return Err(FileOpsError::NotReplaced { path: dest.to_path_buf(), recycled, source });
    }
    // One that can't be removed stays, a second copy: it's said as one. So
    // does one named as `dest` but for case: it may be `dest` itself, on a
    // filesystem that tells no file's identity.
    let moved = own && !same_but_for_case(src, dest) && fs::remove_file(src).is_ok();
    Ok(Imported { method: brought(linked, moved), recycled: Some(kept.at) })
}

/// A folder being filled beside where it goes, removed when this is dropped.
struct StagingFolder(Staging);

impl Drop for StagingFolder {
    fn drop(&mut self) {
        palantarr_sdk::disk::discard_folder(self.0.path());
    }
}

/// One folder of a thing brought whole: where it's from and goes, and its
/// files, by their paths in it.
struct Part {
    from: PathBuf,
    to: PathBuf,
    files: Vec<PathBuf>,
}

impl Part {
    fn read(from: &Path, to: PathBuf) -> Result<Self> {
        let listed = listed_under(from, usize::MAX);
        if let Some((unread, e)) = listed.unreadable.into_iter().next() {
            return Err(io_err(unread, e));
        }
        let files = listed.files.iter().filter_map(|f| f.strip_prefix(from).ok()).map(Path::to_owned).collect();
        Ok(Part { from: from.to_owned(), to, files })
    }

    /// Whether where it goes are these same files, and no other.
    fn in_place(&self) -> bool {
        listed_under(&self.to, usize::MAX).files.len() == self.files.len()
            && self.files.iter().all(|f| same_file(&self.from.join(f), &self.to.join(f)))
    }

    /// Links or copies its files into `at`, but `index`: whether each was
    /// linked.
    fn stage(&self, at: &Path, index: &Path) -> Result<bool> {
        fs::create_dir_all(at).map_err(|e| io_err(at, e))?;
        let mut linked = true;
        for file in self.files.iter().filter(|f| self.from.join(f) != index) {
            linked &= hardlink_or_copy(&self.from.join(file), &at.join(file))? == ImportMethod::Hardlink;
        }
        Ok(linked)
    }

    /// Removes it from where it was: whether nothing of it is left.
    fn gone(&self) -> bool {
        self.files.iter().all(|f| fs::remove_file(self.from.join(f)).is_ok()) && remove_empty(&self.from).is_ok()
    }
}

/// Brings the folder that holds the file `src`, whole, to where `dest`'s
/// folder is in `library`: a thing of many files, known by that one, its
/// index. Those of the folders `beside` it (by name, whatever its case)
/// that are there are of it too, and go beside it. Moved when it's one of
/// the library's own, else each file is hardlinked or copied. The same
/// files already: nothing changes.
///
/// All of it is brought beside its place first, then what's there goes to
/// `recycle_dir` ([`FileOpsError::NotRecycled`] when it can't, and stays),
/// and the new one is put there, its index last: a folder without its
/// index isn't whole yet.
pub fn import_folder(library: &Path, src: &Path, dest: &Path, beside: &[&str], recycle_dir: &Path) -> Result<Imported> {
    ensure_source_file(src)?;
    let (Some(from), Some(to)) = (src.parent(), dest.parent()) else {
        return Err(FileOpsError::InvalidSource { path: src.to_path_buf() });
    };
    let mut parts = vec![Part::read(from, to.to_owned())?];
    for at in folders_beside(from, beside)? {
        parts.push(Part::read(&at, to.with_file_name(at.file_name().unwrap_or_default()))?);
    }
    let own = is_own(library, src)?;

    let staged = StagingFolder(Staging::for_copy(to)?);
    let index = staged.0.path().join("index");
    let mut linked = hardlink_or_copy(src, &index)? == ImportMethod::Hardlink;
    let whole = |part: &Part| staged.0.path().join("whole").join(part.to.file_name().unwrap_or_default());
    for part in &parts {
        linked &= part.stage(&whole(part), src)?;
    }

    let _turn = REPLACING.lock().unwrap_or_else(PoisonError::into_inner);
    let others = folders_beside(to, beside)?;
    if same_file(src, dest) && others.len() + 1 == parts.len() && parts.iter().all(Part::in_place) {
        return Ok(Imported { method: ImportMethod::InPlace, recycled: None });
    }
    let mut recycled = None;
    for there in std::iter::once(to.to_owned()).chain(others).filter(|f| f.exists()) {
        let empty = listed_under(&there, usize::MAX).files.is_empty();
        let not = |e| FileOpsError::NotRecycled { path: there.clone(), source: Box::new(e) };
        let at = recycle_folder(library, &there, &[], recycle_dir).map_err(not)?;
        recycled = recycled.or((!empty).then_some(at));
    }
    let mut put = parts.iter().try_for_each(|part| rename(&whole(part), &part.to));
    put = put.and_then(|()| place(&index, dest, false));
    put.map_err(|source| FileOpsError::NotReplaced { path: to.to_path_buf(), recycled: recycled.clone(), source })?;
    // What can't be removed stays, a second copy: it's said as one.
    let moved = own && parts.iter().all(Part::gone);
    Ok(Imported { method: brought(linked, moved), recycled })
}
