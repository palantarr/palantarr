#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! How much of its files a scan of Comics' library reads.

use std::path::Path;
use std::time::Duration;

use palantarr_manager::{Reading, Scans};
use palantarr_plugin_palantarr_comics::{Comics, ComicsConfig};
use palantarr_probe::testing::{In, zip};
use palantarr_sdk::testing::TempDir;

/// A library of `files`, each with as many pages as it says, scanned as
/// `own` says.
fn library(tmp: &TempDir, files: &[(&str, usize)], own: Reading) -> ComicsConfig {
    let folder = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
    for (name, pages) in files {
        let file = tmp.path().join("library").join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let pages: Vec<String> = (1..=*pages).map(|n| format!("{n:02}.jpg")).collect();
        let entries: Vec<_> = pages.iter().map(|p| In(p, b"page", false)).collect();
        std::fs::write(file, zip(&entries)).unwrap();
    }
    ComicsConfig {
        library_root: folder("library"),
        downloads_root: folder("downloads"),
        recycle_dir: folder("recycle"),
        own,
        ..ComicsConfig::default()
    }
}

/// A library whose files take longer to read than one scan's given: what's
/// read is listed and the next scans read on, past a file no comic is kept
/// for (another copy), which isn't read again.
#[tokio::test]
async fn a_scan_out_of_time_keeps_what_it_read_and_the_next_reads_on() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("reading-in-parts");
        let files = [("A/Saga 013 (2013).cbz", 2), ("B/Saga 013 (2013).cbz", 3), ("C/Orbit 001 (2015).cbz", 4)];
        let cfg = library(&tmp, &files, Reading { reading_for: Duration::ZERO, ..Reading::default() });
        let plugin = Comics::default();
        for (total, unread, skipped) in [(1, 2, 0), (1, 1, 1), (2, 0, 1), (2, 0, 1)] {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(
                (summary.scanned_files, summary.total, summary.unread, summary.skipped.len()),
                (3, total, unread, skipped),
                "{summary:?}"
            );
        }
    })
    .await;
}

/// With only names, headers and archives' lists read, a comic is kept
/// without its hashes, is still the same comic when its file moves, and is
/// hashed once files are read whole.
#[tokio::test]
async fn a_scan_reading_no_file_whole_keeps_each_comic_and_follows_one_moved() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("reading-names");
        let quick = Reading { whole_files: false, ..Reading::default() };
        let cfg = library(&tmp, &[("Saga/Saga 013 (2013).cbz", 2)], quick);
        let lib = Path::new(&cfg.library_root);
        let plugin = Comics::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let first = plugin.comics.list().await.unwrap().remove(0);
        assert_eq!((first.about.title.as_str(), first.pages, &first.sha1), ("Saga #13", Some(2), &None));
        assert!(first.size_bytes.is_some());

        std::fs::rename(lib.join("Saga/Saga 013 (2013).cbz"), lib.join("Saga/s.cbz")).unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        let kept = plugin.comics.list().await.unwrap();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!((&kept[0].id, kept[0].file_path.as_deref()), (&first.id, Some("Saga/s.cbz")));

        let whole = ComicsConfig { own: Reading::default(), ..cfg };
        plugin.scan_library_with(&whole).await.unwrap();
        let kept = plugin.comics.list().await.unwrap();
        assert_eq!((kept.len(), kept[0].sha1.is_some()), (1, true));
    })
    .await;
}
