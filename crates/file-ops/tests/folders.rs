//! A folder brought into a library whole, over another or not.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    fs,
    path::{Path, PathBuf},
};

use palantarr_file_ops::{FileOpsError, ImportMethod, Imported, files_under, import_folder, recycle_folder};
use palantarr_sdk::testing::TempDir;

/// The files at `at`, by their paths in it, and what they hold.
fn held(at: &Path) -> Vec<(String, String)> {
    let named = |f: &PathBuf| f.strip_prefix(at).unwrap().to_string_lossy().replace('\\', "/");
    files_under(at, 9).iter().map(|f| (named(f), fs::read_to_string(f).unwrap())).collect()
}

fn put(at: &Path, files: &[(&str, &str)]) {
    for (name, bytes) in files {
        let file = at.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }
}

fn all(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files.iter().map(|(n, b)| ((*n).to_owned(), (*b).to_owned())).collect()
}

/// A library, and a download in it or not.
struct Shelf {
    tmp: TempDir,
}

impl Shelf {
    fn new() -> Self {
        let tmp = TempDir::new("folders");
        fs::create_dir_all(tmp.path().join("library")).unwrap();
        Shelf { tmp }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.tmp.path().join(path)
    }

    fn import(&self, from: &str) -> Result<Imported, FileOpsError> {
        let (library, recycle) = (self.at("library"), self.at("recycle"));
        import_folder(
            &library,
            &self.at(from).join("index"),
            &library.join("Kestrel/Set/index"),
            &["Keys", "Extra"],
            &recycle,
        )
    }
}

const NEW: &[(&str, &str)] = &[("index", "new"), ("parts/1", "one"), ("parts/2", "two")];
const OLD: &[(&str, &str)] = &[("index", "old"), ("parts/9", "nine")];

#[test]
fn a_folder_comes_whole_and_again_changes_nothing() {
    let s = Shelf::new();
    put(&s.at("download/Set"), NEW);
    let done = s.import("download/Set").unwrap();
    assert_eq!((done.method, done.recycled), (ImportMethod::Hardlink, None));
    assert_eq!(held(&s.at("library/Kestrel")), held(&s.at("download")), "nothing else is left there");
    assert_eq!(s.import("download/Set").unwrap().method, ImportMethod::InPlace);
    assert!(!s.at("recycle").exists());
}

#[test]
fn the_folder_there_is_recycled_whole_and_none_of_it_stays() {
    let s = Shelf::new();
    put(&s.at("library/Kestrel/Set"), OLD);
    put(&s.at("download/Set"), NEW);
    let done = s.import("download/Set").unwrap();
    assert_eq!(held(&s.at("library/Kestrel/Set")), all(NEW));
    assert_eq!(held(&done.recycled.unwrap()), all(OLD));
}

#[test]
fn one_that_cant_be_recycled_is_left_as_it_was() {
    let s = Shelf::new();
    put(&s.at("library/Kestrel/Set"), OLD);
    put(&s.at("download/Set"), NEW);
    fs::write(s.at("recycle"), "a file").unwrap();
    assert!(matches!(s.import("download/Set"), Err(FileOpsError::NotRecycled { .. })));
    assert_eq!(held(&s.at("library/Kestrel/Set")), all(OLD));
    assert_eq!(fs::read_dir(s.at("library/Kestrel")).unwrap().count(), 1, "nothing half-brought is left");
}

#[test]
fn one_of_the_librarys_own_is_moved() {
    let s = Shelf::new();
    put(&s.at("library/loose/Set"), NEW);
    assert_eq!(s.import("library/loose/Set").unwrap().method, ImportMethod::Rename);
    assert_eq!(held(&s.at("library/Kestrel/Set")), all(NEW));
    assert!(!s.at("library/loose/Set").exists());
}

/// What a set's root holds: the folders of it, and what isn't.
const ROOT: &[(&str, &str)] =
    &[("Set/index", "new"), ("Set/parts/1", "one"), ("KEYS/a/key", "k"), ("Sample/s", "s"), ("notes.nfo", "n")];

#[test]
fn the_folders_that_are_of_it_come_beside_it_and_nothing_else_does() {
    let s = Shelf::new();
    put(&s.at("download"), ROOT);
    fs::create_dir_all(s.at("download/Extra")).unwrap();
    assert_eq!(s.import("download/Set").unwrap().method, ImportMethod::Hardlink);
    let whole = all(&[("KEYS/a/key", "k"), ("Set/index", "new"), ("Set/parts/1", "one")]);
    assert_eq!(held(&s.at("library/Kestrel")), whole);
    assert!(s.at("library/Kestrel/Extra").is_dir(), "an empty one too");
    assert_eq!(held(&s.at("download")).len(), ROOT.len(), "all is where it was");
    assert_eq!(s.import("download/Set").unwrap().method, ImportMethod::InPlace);

    // Another without them leaves none of the first's.
    put(&s.at("again/Set"), NEW);
    let done = s.import("again/Set").unwrap();
    assert_eq!(
        held(&s.at("library")),
        held(&s.at("again")).into_iter().map(|(n, b)| (format!("Kestrel/{n}"), b)).collect::<Vec<_>>()
    );
    assert!(done.recycled.unwrap().ends_with("Kestrel/Set"));
    assert_eq!(held(&s.at("recycle/Kestrel")), whole);
}

#[test]
fn one_of_the_librarys_own_is_moved_with_what_is_beside_it() {
    let s = Shelf::new();
    put(&s.at("library/New"), ROOT);
    assert_eq!(s.import("library/New/Set").unwrap().method, ImportMethod::Rename);
    assert_eq!(held(&s.at("library/New")), all(&[("Sample/s", "s"), ("notes.nfo", "n")]));
    assert!(s.at("library/Kestrel/KEYS/a/key").is_file());
}

#[test]
fn a_folder_goes_to_the_recycle_folder_with_what_is_beside_it() {
    let s = Shelf::new();
    put(&s.at("library/Kestrel"), ROOT);
    let (library, recycle) = (s.at("library"), s.at("recycle"));
    let at = recycle_folder(&library, &library.join("Kestrel/Set"), &["Keys"], &recycle).unwrap();
    assert_eq!(held(&at), all(&[("index", "new"), ("parts/1", "one")]));
    assert_eq!(held(&library.join("Kestrel")), all(&[("Sample/s", "s"), ("notes.nfo", "n")]));
    assert!(s.at("recycle/Kestrel/KEYS/a/key").is_file());
}
