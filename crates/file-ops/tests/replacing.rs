//! A file brought into a library over another: whatever fails, the old
//! file is where it was or in the recycle folder, whole.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    fs,
    path::{Path, PathBuf},
};

use palantarr_file_ops::{FileOpsError, ImportMethod, Imported, files_under, import_into, recycle_replaced};
use palantarr_sdk::testing::TempDir;

/// A library with `Kestrel/Kestrel.mkv` in it ("old"), and a download
/// ("new").
struct Shelf {
    tmp: TempDir,
    library: PathBuf,
    recycle: PathBuf,
    dest: PathBuf,
    src: PathBuf,
}

impl Shelf {
    fn new() -> Self {
        let tmp = TempDir::new("replacing");
        let (library, recycle) = (tmp.path().join("library"), tmp.path().join("recycle"));
        let (dest, src) = (library.join("Kestrel/Kestrel.mkv"), tmp.path().join("new.mkv"));
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, "old").unwrap();
        fs::write(&src, "new").unwrap();
        Self { tmp, library, recycle, dest, src }
    }

    fn import(&self, src: &Path) -> Result<Imported, FileOpsError> {
        import_into(&self.library, src, &self.dest, &self.recycle)
    }

    /// The library holds one file, `Kestrel.mkv`, of `bytes`: no staging
    /// file either.
    fn holds(&self, bytes: &str) {
        let files = files_under(&self.library, 4);
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(fs::read_to_string(&self.dest).unwrap(), bytes);
    }

    /// The bytes of the files recycled, sorted.
    fn recycled(&self) -> Vec<String> {
        let mut all: Vec<_> = files_under(&self.recycle, 4).iter().map(|f| fs::read_to_string(f).unwrap()).collect();
        all.sort();
        all
    }
}

#[test]
fn the_old_file_is_recycled_and_the_download_stays() {
    let s = Shelf::new();
    let done = s.import(&s.src).unwrap();
    assert_eq!(done.method, ImportMethod::Hardlink);
    assert_eq!(fs::read_to_string(done.recycled.unwrap()).unwrap(), "old");
    s.holds("new");
    assert!(s.src.exists());

    // And again, by another: both are kept.
    let newer = s.tmp.path().join("newer.mkv");
    fs::write(&newer, "newer").unwrap();
    s.import(&newer).unwrap();
    s.holds("newer");
    assert_eq!(s.recycled(), ["new", "old"]);
}

#[test]
fn the_librarys_own_file_is_moved_over_another() {
    let s = Shelf::new();
    let own = s.library.join("held.mkv");
    fs::write(&own, "own").unwrap();
    assert_eq!(s.import(&own).unwrap().method, ImportMethod::Rename);
    s.holds("own");
    assert_eq!(s.recycled(), ["old"]);

    // Nothing at its place: moved, nothing recycled.
    let loose = s.library.join("loose.mkv");
    let to = s.library.join("Heron/Heron.mkv");
    fs::write(&loose, "heron").unwrap();
    let done = import_into(&s.library, &loose, &to, &s.recycle).unwrap();
    assert_eq!(done, Imported { method: ImportMethod::Rename, recycled: None });
    assert!(!loose.exists() && to.exists());
}

/// On Linux a rename between two links of one file does nothing, and left
/// the staging link behind.
#[test]
fn a_file_there_already_is_left_with_nothing_beside_it() {
    let s = Shelf::new();
    s.import(&s.src).unwrap();
    for _ in 0..3 {
        assert_eq!(s.import(&s.src).unwrap(), Imported { method: ImportMethod::InPlace, recycled: None });
    }
    assert_eq!(s.import(&s.dest).unwrap().method, ImportMethod::InPlace, "onto itself");
    s.holds("new");
    assert_eq!(s.recycled(), ["old"]);
}

/// Two downloads that take turns at one place (both still seeding, say)
/// don't fill the recycle folder with the same two files.
#[test]
fn a_file_recycled_already_is_not_recycled_twice() {
    let s = Shelf::new();
    let other = s.tmp.path().join("other.mkv");
    fs::write(&other, "other").unwrap();
    for _ in 0..3 {
        s.import(&s.src).unwrap();
        s.import(&other).unwrap();
    }
    s.holds("other");
    assert_eq!(s.recycled(), ["new", "old", "other"]);
}

#[test]
fn without_a_recycle_folder_nothing_is_replaced() {
    let s = Shelf::new();
    let taken = s.tmp.path().join("a-file");
    fs::write(&taken, "").unwrap();
    for (recycle, why) in [(PathBuf::new(), "isn't set"), (taken, "recycle"), (s.library.clone(), "library itself")] {
        let refused = import_into(&s.library, &s.src, &s.dest, &recycle).unwrap_err();
        assert!(matches!(refused, FileOpsError::NotRecycled { .. }), "{refused:?}");
        assert!(refused.to_string().contains(why), "{refused}");
        s.holds("old");
    }
    assert!(s.src.exists());
}

/// What can't be read can't be brought: nothing recycled for it.
#[test]
fn a_file_that_cannot_be_brought_recycles_nothing() {
    let s = Shelf::new();
    let missing = s.import(&s.tmp.path().join("gone.mkv")).unwrap_err();
    assert!(matches!(missing, FileOpsError::InvalidSource { .. }), "{missing:?}");
    s.holds("old");
    assert!(s.recycled().is_empty());
}

/// Held open (a player, on Windows): the old file stays, and what was put
/// in the recycle folder for it is taken out again, or said.
#[cfg(windows)]
#[test]
fn a_file_that_cannot_be_replaced_is_left() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ_WRITE: u32 = 3;
    let s = Shelf::new();
    let playing = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ_WRITE).open(&s.dest).unwrap();
    for _ in 0..2 {
        let refused = s.import(&s.src).unwrap_err();
        let FileOpsError::NotReplaced { recycled, .. } = &refused else { panic!("{refused:?}") };
        if let Some(at) = recycled {
            assert!(refused.to_string().contains(&*at.to_string_lossy()), "{refused}");
        }
        s.holds("old");
        assert_eq!(s.recycled().len(), usize::from(recycled.is_some()));
    }
    drop(playing);
    s.import(&s.src).unwrap();
    s.holds("new");
    assert_eq!(s.recycled(), ["old"]);
}

#[test]
fn imports_to_one_place_at_once_lose_nothing() {
    let s = Shelf::new();
    let names: Vec<String> = (0..8).map(|n| format!("{n}.mkv")).collect();
    std::thread::scope(|threads| {
        for name in &names {
            let src = s.tmp.path().join(name);
            fs::write(&src, name).unwrap();
            let s = &s;
            threads.spawn(move || s.import(&src).unwrap());
        }
    });
    let mut all = s.recycled();
    all.push(fs::read_to_string(&s.dest).unwrap());
    all.sort();
    assert_eq!(all, [names, vec!["old".to_owned()]].concat());
}

/// One download, imported by its event and by a scan at once.
#[test]
fn one_file_imported_twice_at_once_is_replaced_once() {
    let s = Shelf::new();
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|threads| {
        for _ in 0..8 {
            threads.spawn(|| {
                start.wait();
                s.import(&s.src).unwrap()
            });
        }
    });
    s.holds("new");
    assert_eq!(s.recycled(), ["old"]);
}

/// Renamed only in case: on a filesystem that ignores it (Windows'), the
/// file is the same one, renamed; elsewhere, another name.
#[test]
fn a_rename_only_in_case_keeps_the_file() {
    let s = Shelf::new();
    let to = s.library.join("Kestrel/KESTREL.mkv");
    let done = import_into(&s.library, &s.dest, &to, &s.recycle).unwrap();
    assert_eq!(done, Imported { method: ImportMethod::Rename, recycled: None });
    assert_eq!(files_under(&s.library, 4), [to]);

    let gone = recycle_replaced(&s.library, "Kestrel/Kestrel.mkv", "Kestrel/KESTREL.mkv", &s.recycle).unwrap();
    assert_eq!(gone, None, "the file just renamed was recycled as the one it replaced");
    assert!(s.recycled().is_empty());
}

/// Another filesystem's recycle folder: the old file is copied there,
/// whole, before it's replaced. Linux has one in memory beside its disk.
#[cfg(target_os = "linux")]
#[test]
fn a_recycle_folder_on_another_filesystem_gets_a_copy() {
    let mut s = Shelf::new();
    let shm = PathBuf::from("/dev/shm").join(s.tmp.path().file_name().unwrap());
    fs::create_dir_all(&shm).unwrap();
    if palantarr_file_ops::same_filesystem(&shm, &s.library).unwrap() {
        eprintln!("skipped: /dev/shm is the temporary folder's filesystem");
        return;
    }
    s.recycle = shm.clone();
    let done = s.import(&s.src).unwrap();
    assert_eq!(fs::read_to_string(done.recycled.unwrap()).unwrap(), "old");
    s.holds("new");
    let copies = s.recycled();
    fs::remove_dir_all(shm).unwrap();
    assert_eq!(copies, ["old"], "one copy, no staging file");
}
