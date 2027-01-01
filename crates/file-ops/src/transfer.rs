//! Crash-safe file transfers: `hardlink_or_copy`, `atomic_move`, and
//! `atomic_write`.
//!
//! Every write or fallback copy streams into a unique hidden staging file in
//! the destination directory, flushes with `sync_all`, and renames into place
//! so downstream watchers never observe a half-written file.

use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use palantarr_sdk::disk::{discard, sync_folder};

use crate::{
    error::{FileOpsError, Result, io_err},
    fs::{listed_as_named, same_entry},
};

/// How an import operation materialized the destination file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportMethod {
    /// Created a zero-copy hardlink to the source file.
    Hardlink,
    /// Copied via a staging file in the destination directory and renamed into place.
    Copy,
    /// Atomically renamed on the same filesystem without copying bytes.
    Rename,
    /// Cross-device fallback: staged copy into destination dir, renamed, then removed source.
    CrossDeviceCopyAndRemove,
    /// Nothing done: the source is the destination already.
    InPlace,
}

/// A staging file's path, and the file removed when this is dropped, if
/// it's there: renamed into place, it isn't, except over a hardlink of
/// itself, when a rename does nothing (POSIX).
pub(crate) struct Staging(PathBuf);

/// The copies being staged by this process.
static COPYING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

impl Staging {
    /// One to write beside `dest`, its folder made.
    fn beside(dest: &Path) -> Result<Self> {
        staging_for(dest).map(Self)
    }

    /// The same, for a copy, which can be large and take long: what earlier
    /// ones to `dest` left, cut off as their process ended, goes first.
    pub(crate) fn for_copy(dest: &Path) -> Result<Self> {
        let staged = Self::beside(dest)?;
        let mut copying = COPYING.lock().unwrap_or_else(PoisonError::into_inner);
        copying.insert(staged.0.clone());
        for left in staged_for(dest).filter(|p| !copying.contains(p)) {
            let removed = if left.is_dir() { fs::remove_dir_all(&left) } else { fs::remove_file(&left) };
            if let Err(e) = removed {
                tracing::warn!(path = %left.display(), error = %e, "a copy cut off earlier wasn't cleared: tried again with the next");
            }
        }
        Ok(staged)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        discard(&self.0);
        COPYING.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
    }
}

/// What the name of each staging path for `dest` starts with.
fn staging_prefix(dest: &Path) -> String {
    format!(".{}.palantarr-tmp-", dest.file_name().and_then(|n| n.to_str()).unwrap_or("file"))
}

fn staging_path_for(dest: &Path) -> Result<PathBuf> {
    let parent = dest.parent().ok_or_else(|| FileOpsError::InvalidDirectory { path: dest.to_path_buf() })?;
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| io_err(dest, io::Error::other(e.to_string())))?;
    Ok(parent.join(format!("{}{}", staging_prefix(dest), hex::encode(bytes))))
}

/// The staging paths for `dest` that are there.
fn staged_for(dest: &Path) -> impl Iterator<Item = PathBuf> {
    let prefix = staging_prefix(dest);
    let beside = dest.parent().and_then(|dir| fs::read_dir(dir).ok()); // told: by the write into it, which fails too
    let beside = beside.into_iter().flatten().flatten();
    beside.filter(move |e| e.file_name().to_str().is_some_and(|n| n.starts_with(&prefix))).map(|e| e.path())
}

fn ensure_parent(dest: &Path) -> Result<()> {
    match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => ensure_dir(parent),
        _ => Ok(()),
    }
}

/// Makes `dir`, and those above it that aren't there, durably
/// ([`sync_parent`]).
pub(crate) fn ensure_dir(dir: &Path) -> Result<()> {
    let made: Vec<&Path> = dir.ancestors().take_while(|d| !d.as_os_str().is_empty() && !d.exists()).collect();
    fs::create_dir_all(dir).map_err(|e| io_err(dir, e))?;
    made.into_iter().for_each(sync_parent);
    Ok(())
}

/// `src` is a regular file itself: a symlink is refused, never followed to
/// whatever it points at.
pub(crate) fn ensure_source_file(src: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(src).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            FileOpsError::InvalidSource { path: src.to_path_buf() }
        } else {
            io_err(src, e)
        }
    })?;
    if !meta.is_file() {
        return Err(FileOpsError::InvalidSource { path: src.to_path_buf() });
    }
    Ok(())
}

/// Writes `bytes` atomically to `dest` via a sibling staging file + `sync_all`
/// + `rename`. Useful for sidecar `.nfo` metadata and downloaded artwork.
pub fn atomic_write(dest: &Path, bytes: &[u8], overwrite: bool) -> Result<()> {
    if !overwrite && dest.exists() {
        return Err(FileOpsError::AlreadyExists { path: dest.to_path_buf() });
    }
    let staged = Staging::beside(dest)?;
    let tmp = staged.path();
    {
        let mut f = OpenOptions::new().write(true).create_new(true).open(tmp).map_err(|e| io_err(tmp, e))?;
        f.write_all(bytes).map_err(|e| io_err(tmp, e))?;
        f.sync_all().map_err(|e| io_err(tmp, e))?;
    }
    placed(place(tmp, dest, overwrite), dest)
}

/// Whether files can be written in `dir`: a probe written there and taken
/// away again. It's named at random: a component has no process id.
pub fn probe_writable(dir: &Path) -> Result<()> {
    let probe = staging_path_for(&dir.join(".palantarr-write-probe"))?;
    atomic_write(&probe, b"ok", true)?;
    discard(&probe);
    Ok(())
}

/// Copies `src` to a new file `to`, whole and synced: one cut short is an
/// error.
pub(crate) fn copy_whole(src: &Path, to: &Path) -> Result<()> {
    let mut reader = File::open(src).map_err(|e| io_err(src, e))?;
    let size = reader.metadata().map_err(|e| io_err(src, e))?.len();
    let mut writer = OpenOptions::new().write(true).create_new(true).open(to).map_err(|e| io_err(to, e))?;
    let copied = io::copy(&mut reader, &mut writer).map_err(|e| io_err(to, e))?;
    if copied < size {
        return Err(io_err(src, io::Error::other(format!("only {copied} of its {size} bytes could be read"))));
    }
    writer.sync_all().map_err(|e| io_err(to, e))
}

/// Copies `src` to `dest`, staged beside it; never over a file there.
fn staged_copy(src: &Path, dest: &Path) -> Result<()> {
    let staged = Staging::for_copy(dest)?;
    copy_whole(src, staged.path())?;
    placed(place(staged.path(), dest, false), dest)
}

/// Imports `src` to `dest` by attempting a hardlink first and falling back to
/// an atomic staged copy when hardlinking is not possible (e.g. across mounts
/// or on filesystems without hardlink support). Never over a file there
/// ([`FileOpsError::AlreadyExists`]): [`import_into`](crate::import_into)
/// replaces one.
pub fn hardlink_or_copy(src: &Path, dest: &Path) -> Result<ImportMethod> {
    ensure_source_file(src)?;
    if same_entry(src, dest) {
        return Ok(ImportMethod::InPlace);
    }
    if dest.exists() {
        return Err(FileOpsError::AlreadyExists { path: dest.to_path_buf() });
    }
    ensure_parent(dest)?;
    match fs::hard_link(src, dest) {
        Ok(()) => {
            sync_parent(dest);
            Ok(ImportMethod::Hardlink)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => placed(Err(e), dest).map(|()| ImportMethod::Hardlink),
        Err(_) => staged_copy(src, dest).map(|()| ImportMethod::Copy),
    }
}

/// Moves `src` to `dest` atomically: tries `rename` first (instant on the same
/// filesystem), and on cross-device failure copies into a sibling staging file
/// in `dest`'s directory, renames it into place, and only then removes `src`.
/// Never over a file there ([`FileOpsError::AlreadyExists`]); one named the
/// same but for case, on a filesystem that ignores it, is renamed.
pub fn atomic_move(src: &Path, dest: &Path) -> Result<ImportMethod> {
    ensure_source_file(src)?;
    if same_entry(src, dest) {
        if src.file_name() == dest.file_name() {
            return Ok(ImportMethod::InPlace);
        }
        return rename_in_case(src, dest).map(|()| ImportMethod::Rename).map_err(|e| io_err(dest, e));
    }
    if dest.exists() {
        return Err(FileOpsError::AlreadyExists { path: dest.to_path_buf() });
    }
    ensure_parent(dest)?;

    match place(src, dest, false) {
        Ok(()) => Ok(ImportMethod::Rename),
        Err(e) if is_cross_device(&e) => cross_device_move(src, dest),
        Err(e) => placed(Err(e), dest).map(|()| ImportMethod::Rename),
    }
}

/// Performs the staged cross-device move sequence: copy to temp file in `dest`'s
/// directory -> `sync_all` -> `rename` -> delete `src`.
fn cross_device_move(src: &Path, dest: &Path) -> Result<ImportMethod> {
    staged_copy(src, dest)?;
    fs::remove_file(src).map_err(|e| io_err(src, e))?;
    Ok(ImportMethod::CrossDeviceCopyAndRemove)
}

fn is_cross_device(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::CrossesDevices {
        return true;
    }
    // This platform's code only: 17 is EEXIST on Unix, 18 ERROR_NO_MORE_FILES
    // on Windows.
    let code = if cfg!(windows) { 17 } else { 18 }; // ERROR_NOT_SAME_DEVICE, EXDEV
    err.raw_os_error() == Some(code)
}

/// Puts `from` at `to`. Without `overwrite`, never replaces a file that's
/// there, even one that appeared a moment ago: a hard link fails if `to`
/// exists, atomically, and only then is `from` removed. A filesystem that
/// can't link falls back to checking first.
pub(crate) fn place(from: &Path, to: &Path, overwrite: bool) -> io::Result<()> {
    place_by(rename, from, to, overwrite)
}

/// [`place`], its files renamed by `rename`.
fn place_by(
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
    from: &Path,
    to: &Path,
    overwrite: bool,
) -> io::Result<()> {
    if overwrite {
        match rename(from, to) {
            // Linux takes the file at `to` away first on a network share, and
            // may fail then: nothing's there to replace any more.
            Err(e) if fs::symlink_metadata(to).is_err() => {
                fs::hard_link(from, to).map_err(|_| e)?;
                fs::remove_file(from)?;
            }
            done => done?,
        }
    } else {
        match fs::hard_link(from, to) {
            Ok(()) => fs::remove_file(from)?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) if to.exists() => return Err(io::ErrorKind::AlreadyExists.into()),
            Err(_) => rename(from, to)?,
        }
    }
    sync_parent(to);
    Ok(())
}

/// How a rename fails while something still holds a file it's of: on
/// Windows whatever has it open without sharing delete (a scanner or an
/// indexer reading a fresh file); elsewhere the system itself, which keeps a
/// file of a network share open for about a second after it's closed.
const HELD: io::ErrorKind = if cfg!(windows) { io::ErrorKind::PermissionDenied } else { io::ErrorKind::WouldBlock };

/// Renames `from` to `to`, over a file there, once neither is held.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    once_let_go(|| fs::rename(from, to))
}

/// Renames `from` to `to`, the same name but for case on a filesystem that
/// ignores it. Linux takes the two for one file on a network share, and a
/// rename there does nothing, so then it goes by another name between.
fn rename_in_case(from: &Path, to: &Path) -> io::Result<()> {
    rename_in_case_by(rename, from, to)
}

/// [`rename_in_case`], its files renamed by `rename`.
fn rename_in_case_by(rename: impl Fn(&Path, &Path) -> io::Result<()>, from: &Path, to: &Path) -> io::Result<()> {
    rename(from, to)?;
    if listed_as_named(to) {
        return Ok(());
    }
    let between = staging_path_for(to).map_err(io::Error::other)?;
    rename(from, &between)?;
    rename(&between, to).inspect_err(|_| {
        let _ = rename(&between, from);
    })
}

/// Whether `a` and `b` are the same path but for case, or altogether.
pub(crate) fn same_but_for_case(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Does `act`, again for about two seconds while it fails as [`HELD`].
fn once_let_go(mut act: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for wait in [10u64, 20, 40, 80, 160, 320, 640, 640] {
        match act() {
            Err(e) if e.kind() == HELD => std::thread::sleep(std::time::Duration::from_millis(wait)),
            r => return r,
        }
    }
    act()
}

/// Makes a rename into `path`'s directory durable: without it, a crash can
/// lose the new name though the file's bytes were synced.
fn sync_parent(path: &Path) {
    path.parent().into_iter().for_each(sync_folder);
}

/// A staging path beside `dest` (its directory made), to write a file into
/// before [`finish_staged`] puts it in place: on the same filesystem, so
/// that's a rename, and nothing half-written ever has `dest`'s name.
pub fn staging_for(dest: &Path) -> Result<PathBuf> {
    ensure_parent(dest)?;
    staging_path_for(dest)
}

/// Puts a complete staged file at `dest`, never over a file already there.
/// Refused or failed, the staged file is removed.
pub fn finish_staged(staged: &Path, dest: &Path) -> Result<()> {
    let staged = Staging(staged.to_path_buf());
    placed(place(staged.path(), dest, false), dest)
}

/// `place`'s refusal as this crate's error.
fn placed(r: io::Result<()>, dest: &Path) -> Result<()> {
    r.map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => FileOpsError::AlreadyExists { path: dest.to_path_buf() },
        _ => io_err(dest, e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use palantarr_sdk::testing::TempDir;

    #[test]
    fn a_file_still_held_is_tried_again_and_another_failure_isnt() {
        let failing = |kind: io::ErrorKind, times: usize| {
            let mut tries = 0;
            let r = once_let_go(|| {
                tries += 1;
                if tries <= times { Err(kind.into()) } else { Ok(()) }
            });
            (r.is_ok(), tries)
        };
        assert_eq!(failing(HELD, 2), (true, 3));
        assert_eq!(failing(io::ErrorKind::NotFound, 2), (false, 1));
        let (ended, tries) = failing(HELD, usize::MAX);
        assert!(!ended && tries > 1, "given up on, not tried for ever");
    }

    /// Linux's rename over a file of a network share removes that one, and
    /// may then fail.
    #[test]
    fn a_rename_that_only_took_the_old_file_away_still_puts_the_new_one_there() {
        let dir = TempDir::new("taken");
        let (new, old) = (dir.path().join("new"), dir.path().join("old"));
        fs::write(&new, "new").unwrap();
        fs::write(&old, "old").unwrap();
        let taking = |_: &Path, to: &Path| fs::remove_file(to).and(Err(io::ErrorKind::PermissionDenied.into()));
        place_by(taking, &new, &old, true).unwrap();
        assert_eq!(fs::read(&old).unwrap(), b"new");
        assert!(!new.exists());

        fs::write(&new, "newer").unwrap();
        let refused = |_: &Path, _: &Path| Err(io::ErrorKind::PermissionDenied.into());
        assert!(place_by(refused, &new, &old, true).is_err());
        assert_eq!((fs::read(&new).unwrap(), fs::read(&old).unwrap()), (b"newer".to_vec(), b"new".to_vec()));
    }

    /// Linux's rename of a file of a network share to its own name in
    /// another case does nothing, and says it did.
    #[test]
    fn a_rename_only_in_case_that_did_nothing_goes_by_another_name() {
        let names = |dir: &TempDir| -> Vec<_> {
            fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
        };
        let doing_nothing =
            |from: &Path, to: &Path| if same_but_for_case(from, to) { Ok(()) } else { fs::rename(from, to) };
        let dir = TempDir::new("in-case");
        let (from, to) = (dir.path().join("Kestrel.mkv"), dir.path().join("kestrel.mkv"));
        fs::write(&from, "one").unwrap();
        rename_in_case_by(doing_nothing, &from, &to).unwrap();
        assert_eq!((names(&dir), fs::read(&to).unwrap()), (vec!["kestrel.mkv".to_owned()], b"one".to_vec()));

        // One that then can't be put there keeps its name.
        let refused = |a: &Path, b: &Path| {
            if b == from { Err(io::ErrorKind::PermissionDenied.into()) } else { doing_nothing(a, b) }
        };
        assert!(rename_in_case_by(refused, &to, &from).is_err());
        assert_eq!((names(&dir), fs::read(&to).unwrap()), (vec!["kestrel.mkv".to_owned()], b"one".to_vec()));
    }

    /// The staging files left in `dir`.
    fn staged_in(dir: &Path) -> Vec<std::fs::DirEntry> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("palantarr-tmp"))
            .collect()
    }

    #[test]
    fn a_staged_file_goes_in_place_or_is_cleaned_up() {
        let dir = TempDir::new("staged");
        let dest = dir.path().join("books").join("a.epub");
        let staged = staging_for(&dest).unwrap();
        assert_eq!(staged.parent(), dest.parent());
        fs::write(&staged, b"ours").unwrap();
        finish_staged(&staged, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"ours");
        assert!(!staged.exists());

        let again = staging_for(&dest).unwrap();
        fs::write(&again, b"newer").unwrap();
        assert!(matches!(finish_staged(&again, &dest), Err(FileOpsError::AlreadyExists { .. })));
        assert_eq!(fs::read(&dest).unwrap(), b"ours");
        assert!(!again.exists(), "a refused file isn't left in staging");
    }

    /// A process ended midway leaves its copy half made: the next to the
    /// same place clears it, and touches no other's, nor one still going.
    #[test]
    fn what_a_copy_cut_off_left_goes_with_the_next_to_its_place() {
        let dir = TempDir::new("cut-off");
        let (src, dest) = (dir.path().join("src.mkv"), dir.path().join("library").join("film.mkv"));
        fs::write(&src, b"whole").unwrap();
        let (left, others) = (staging_for(&dest).unwrap(), staging_for(&dest.with_file_name("other.mkv")).unwrap());
        let going = Staging::for_copy(&dest).unwrap();
        for at in [&left, &others, &going.path().to_owned()] {
            fs::write(at, b"ha").unwrap();
        }
        staged_copy(&src, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"whole");
        assert_eq!((left.exists(), others.exists(), going.path().exists()), (false, true, true));
    }

    #[test]
    fn only_this_platforms_cross_device_error_is_one() {
        // 17 is ERROR_NOT_SAME_DEVICE on Windows, but EEXIST on Linux: an
        // "already exists" taken for a cross-device move copies and deletes.
        assert_eq!(is_cross_device(&io::Error::from_raw_os_error(17)), cfg!(windows));
        assert_eq!(is_cross_device(&io::Error::from_raw_os_error(18)), cfg!(unix));
    }

    #[test]
    fn without_overwrite_an_existing_file_is_never_replaced() {
        let dir = TempDir::new("noreplace");
        let dest = dir.path().join("a.nfo");
        fs::write(&dest, b"theirs").unwrap();
        assert!(matches!(atomic_write(&dest, b"ours", false), Err(FileOpsError::AlreadyExists { .. })));
        let src = dir.path().join("b.nfo");
        fs::write(&src, b"ours").unwrap();
        assert!(matches!(atomic_move(&src, &dest), Err(FileOpsError::AlreadyExists { .. })));
        assert_eq!(fs::read(&dest).unwrap(), b"theirs");
        assert!(src.exists(), "the source stays when the move is refused");
        // Nothing left behind in staging.
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
    }

    #[test]
    fn hardlink_or_copy_links_on_same_fs_and_never_overwrites() {
        let dir = TempDir::new("hardlink");
        let src = dir.path().join("downloads").join("film.mkv");
        let dest = dir.path().join("library").join("Film (2024)").join("Film (2024).mkv");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(&src, b"movie-bytes").unwrap();

        let method = hardlink_or_copy(&src, &dest).unwrap();
        assert_eq!(method, ImportMethod::Hardlink);
        assert_eq!(fs::read(&dest).unwrap(), b"movie-bytes");

        let err = hardlink_or_copy(&src, &dest).unwrap_err();
        assert!(matches!(err, FileOpsError::AlreadyExists { .. }), "got {err:?}");

        // No stray staging files left in destination directory.
        let leftovers = staged_in(dest.parent().unwrap());
        assert!(leftovers.is_empty(), "leftover staging files: {leftovers:?}");
    }

    #[test]
    fn atomic_move_renames_on_same_fs_and_handles_missing_source() {
        let dir = TempDir::new("move");
        let src = dir.path().join("in.bin");
        let dest = dir.path().join("nested").join("out.bin");
        fs::write(&src, b"payload").unwrap();

        let method = atomic_move(&src, &dest).unwrap();
        assert_eq!(method, ImportMethod::Rename);
        assert!(!src.exists());
        assert_eq!(fs::read(&dest).unwrap(), b"payload");

        // Missing source fails with InvalidSource.
        let err = atomic_move(&src, &dest).unwrap_err();
        assert!(matches!(err, FileOpsError::InvalidSource { .. }), "got {err:?}");
    }

    #[test]
    fn cross_device_move_fallback_stages_commits_and_removes_source() {
        let dir = TempDir::new("xdev");
        let src = dir.path().join("src.mkv");
        let dest = dir.path().join("dest").join("final.mkv");
        fs::write(&src, b"cross-device-payload").unwrap();

        let method = cross_device_move(&src, &dest).unwrap();
        assert_eq!(method, ImportMethod::CrossDeviceCopyAndRemove);
        assert!(!src.exists(), "source must be removed after commit");
        assert_eq!(fs::read(&dest).unwrap(), b"cross-device-payload");

        // No stray staging files.
        let leftovers = staged_in(dest.parent().unwrap());
        assert!(leftovers.is_empty());
    }

    #[test]
    fn a_writable_directory_is_probed_and_left_as_it_was() {
        let dir = TempDir::new("probe");
        probe_writable(dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn atomic_write_creates_and_optionally_replaces_without_partial_files() {
        let dir = TempDir::new("write");
        let sidecar = dir.path().join("Show").join("poster.jpg");
        atomic_write(&sidecar, b"jpeg-v1", false).unwrap();
        assert_eq!(fs::read(&sidecar).unwrap(), b"jpeg-v1");

        assert!(matches!(atomic_write(&sidecar, b"jpeg-v2", false), Err(FileOpsError::AlreadyExists { .. })));
        atomic_write(&sidecar, b"jpeg-v2", true).unwrap();
        assert_eq!(fs::read(&sidecar).unwrap(), b"jpeg-v2");
    }

    /// A scanner or indexer opening the fresh file (without sharing delete)
    /// denies the replace on Windows for a moment: it waits that out.
    #[cfg(windows)]
    #[test]
    fn replacing_waits_out_a_brief_hold_on_the_target() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = TempDir::new("held");
        let sidecar = dir.path().join("poster.jpg");
        fs::write(&sidecar, b"jpeg-v1").unwrap();
        let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&sidecar).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(held);
        });
        atomic_write(&sidecar, b"jpeg-v2", true).unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(&sidecar).unwrap(), b"jpeg-v2");
    }

    #[test]
    fn importing_a_file_onto_itself_is_a_safe_noop() {
        let dir = TempDir::new("self");
        let file = dir.path().join("same.mkv");
        fs::write(&file, b"keep-me").unwrap();

        assert_eq!(hardlink_or_copy(&file, &file).unwrap(), ImportMethod::InPlace);
        assert_eq!(atomic_move(&file, &file).unwrap(), ImportMethod::InPlace);
        assert_eq!(fs::read(&file).unwrap(), b"keep-me");
    }
}
