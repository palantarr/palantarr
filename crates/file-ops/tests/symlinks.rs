//! A symlink in a download is never followed: not listed as a file or a
//! folder, and never imported, so what it points at (anywhere on the
//! machine) can't be copied into the library.
#![cfg(unix)]
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::{fs, os::unix::fs::symlink};

use palantarr_file_ops::{FileOpsError, atomic_move, hardlink_or_copy, listed_under};
use palantarr_sdk::testing::TempDir;

#[test]
fn a_link_in_a_download_is_neither_a_file_nor_a_folder_there() {
    let ws = TempDir::new("links-listed");
    let outside = ws.path().join("outside");
    let download = ws.path().join("download");
    fs::create_dir_all(outside.join("folder")).unwrap();
    fs::create_dir_all(&download).unwrap();
    fs::write(outside.join("secret"), "not the download's").unwrap();
    fs::write(outside.join("folder").join("deep.mkv"), "nor this").unwrap();
    fs::write(download.join("film.mkv"), "the download").unwrap();
    symlink(outside.join("secret"), download.join("extra.mkv")).unwrap();
    symlink(outside.join("folder"), download.join("extras")).unwrap();

    let listed = listed_under(&download, 4);
    assert_eq!(listed.files, [download.join("film.mkv")]);
    assert!(listed.unreadable.is_empty());
}

#[test]
fn a_link_is_never_imported_nor_what_it_points_at_copied() {
    let ws = TempDir::new("links-imported");
    let secret = ws.path().join("secret");
    let link = ws.path().join("download.mkv");
    let library = ws.path().join("library");
    fs::write(&secret, "not the download's").unwrap();
    symlink(&secret, &link).unwrap();

    for import in [hardlink_or_copy, atomic_move] {
        let dest = library.join("film.mkv");
        let err = import(&link, &dest).unwrap_err();
        assert!(matches!(err, FileOpsError::InvalidSource { .. }), "{err:?}");
        assert!(fs::symlink_metadata(&dest).is_err(), "nothing placed in the library");
    }
    assert_eq!(fs::read_to_string(&secret).unwrap(), "not the download's");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link stays where it was");
}
