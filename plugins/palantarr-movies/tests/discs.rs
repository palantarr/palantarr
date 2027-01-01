//! A film downloaded as a disc's folder.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::path::{Path, PathBuf};

use palantarr_manager::testing::{replacing::Shelf, with_quality};
use palantarr_manager::{Described, Imports, Scans, Title};
use palantarr_plugin_palantarr_movies::{MovieRecord, Movies, MoviesConfig};
use palantarr_probe::testing::{clear_units, dvd_blocks, encrypted_units, udf};
use palantarr_sdk::{HistoryEntry, content_types};

fn config(shelf: &Shelf) -> MoviesConfig {
    MoviesConfig {
        library_root: shelf.library(),
        downloads_root: shelf.downloads(),
        recycle_dir: shelf.recycle(),
        ..MoviesConfig::default()
    }
}

fn disc(at: &Path, files: &[(&str, &str)]) {
    for (file, bytes) in files {
        let file = at.join("BDMV").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
}

#[tokio::test]
async fn a_downloaded_disc_is_the_one_film_a_scan_of_the_library_makes_of_it() {
    with_quality(async {
        let shelf = Shelf::new("film-disc");
        let cfg = config(&shelf);
        let plugin = Movies::default();
        let about = Described { title: "Sintel".into(), year: Some(2010), ..Default::default() };
        let film =
            MovieRecord { id: "a".into(), about, status: "wanted".into(), monitored: true, ..Default::default() };
        plugin.movies.put(&film).await.unwrap();
        let download = Path::new(&cfg.downloads_root).join("Sintel.2010.1080p.BluRay.AVC-ONE");
        disc(&download, &[("index.bdmv", "INDX"), ("STREAM/00000.m2ts", "0123456789"), ("STREAM/00001.m2ts", "01")]);
        std::fs::write(download.join("poster.jpg"), b"\xff\xd8\xff\xe0 a poster").unwrap();

        // Found by a scan of the downloads.
        plugin.scan_library_with(&cfg).await.unwrap();
        let had = plugin.movies.get("a").await.unwrap().unwrap();
        let at = had.file_path.clone().expect("imported");
        let folder = at.strip_suffix("/BDMV/index.bdmv").unwrap();
        assert!(folder.starts_with("Sintel (2010)/"), "{at}");
        assert_eq!(had.size_bytes, Some(16), "all of it");
        let here = Path::new(&cfg.library_root).join(folder);
        assert!(here.join("BDMV/STREAM/00001.m2ts").is_file());
        assert!(here.join("poster.jpg").is_file() && !here.join("BDMV/poster.jpg").exists(), "beside the disc");
        assert_eq!(had.to_item().asset_types, [content_types::VIDEO_DISC]);

        plugin.scan_library_with(&cfg).await.unwrap();
        let kept = plugin.movies.list().await.unwrap();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(kept[0].file_path.as_deref(), Some(at.as_str()));

        // Another pressing takes its place, and none of the first is left.
        let again = Path::new(&cfg.downloads_root).join("Sintel.2010.PROPER.1080p.BluRay.AVC-TWO");
        disc(&again, &[("index.bdmv", "INDX2"), ("STREAM/00007.m2ts", "seven")]);
        let now = plugin.import_file_with(&cfg, &again.join("BDMV/index.bdmv"), had).await.unwrap();
        let at = Path::new(&cfg.library_root).join(now.file_path.unwrap());
        assert_eq!(std::fs::read(&at).unwrap(), b"INDX2");
        let left = palantarr_file_ops::files_under(Path::new(&cfg.library_root), 9);
        assert!(!left.iter().any(|f| f.ends_with("00000.m2ts")), "{left:?}");
        assert_eq!(palantarr_file_ops::files_under(Path::new(&cfg.recycle_dir), 9).len(), 3);
    })
    .await;
}

/// What the history says, by title.
async fn said() -> Vec<String> {
    let kept = palantarr_manager::Collection::<HistoryEntry>::default().list().await.unwrap();
    kept.into_iter().filter_map(|h| Some(format!("{}: {}", h.title, h.details?))).collect()
}

/// `files` downloaded as `name`.
fn downloaded(cfg: &MoviesConfig, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let at = Path::new(&cfg.downloads_root).join(name);
    for (file, bytes) in files {
        std::fs::create_dir_all(at.join(file).parent().unwrap()).unwrap();
        std::fs::write(at.join(file), bytes).unwrap();
    }
    at
}

fn film(title: &str) -> MovieRecord {
    let about = Described { title: title.into(), year: Some(2010), ..Default::default() };
    MovieRecord { id: title.into(), about, ..Default::default() }
}

#[tokio::test]
async fn a_disc_is_brought_as_it_was_and_one_that_can_be_read_says_nothing() {
    with_quality(async {
        let shelf = Shelf::new("film-disc-root");
        let cfg = config(&shelf);
        let plugin = Movies::default();
        let video = clear_units(9);
        let files: [(&str, &[u8]); 6] = [
            ("BDMV/index.bdmv", b"INDX"),
            ("BDMV/STREAM/00000.m2ts", &video),
            ("CERTIFICATE/id.bdmv", b"id"),
            // Left by an encryption the video no longer has.
            ("AACS/Unit_Key_RO.inf", b"of the disc it was"),
            ("Sample/sample.txt", b"sample"),
            ("one.nfo", b"nfo"),
        ];
        let from = downloaded(&cfg, "Sintel.2010.1080p.BluRay.AVC-ONE", &files);
        let had = plugin.import_file_with(&cfg, &from.join("BDMV/index.bdmv"), film("Sintel")).await.unwrap();
        let at = had.file_path.clone().unwrap();
        let root = Path::new(&cfg.library_root).join(at.strip_suffix("/BDMV/index.bdmv").unwrap());
        assert!(root.join("CERTIFICATE/id.bdmv").is_file() && root.join("AACS/Unit_Key_RO.inf").is_file());
        assert!(!root.join("Sample").exists() && !root.join("one.nfo").exists(), "none of the disc's");
        assert!(!said().await.iter().any(|s| s.contains("can't be played")), "{:?}", said().await);

        // Another takes its place, none of the first's folders left.
        let again = downloaded(&cfg, "Sintel.2010.PROPER.1080p.BluRay.AVC-TWO", &files[..2]);
        let now = plugin.import_file_with(&cfg, &again.join("BDMV/index.bdmv"), had).await.unwrap();
        let root = Path::new(&cfg.library_root).join(now.file_path.unwrap());
        assert!(root.is_file() && !root.parent().unwrap().with_file_name("AACS").exists());
    })
    .await;
}

/// A disc's name, its index and two streams, what they hold, and what's said.
type Case<'a> = (&'a str, (&'a str, &'a str, &'a str), [&'a [u8]; 2], Option<&'a str>);

#[tokio::test]
async fn a_disc_that_cant_be_read_is_said_to_be_with_why_in_a_folder_or_an_image() {
    with_quality(async {
        let shelf = Shelf::new("film-disc-unread");
        let cfg = config(&shelf);
        let plugin = Movies::default();
        let (clear, encrypted) = (clear_units(9), encrypted_units(9));
        let (plain, scrambled) = (dvd_blocks(90, false), dvd_blocks(90, true));
        let bluray = ("BDMV/index.bdmv", "BDMV/STREAM/00000.m2ts", "BDMV/STREAM/00001.m2ts");
        let dvd = ("VIDEO_TS/VIDEO_TS.IFO", "VIDEO_TS/VTS_01_1.VOB", "VIDEO_TS/VTS_02_1.VOB");
        let cases: [Case; 6] = [
            ("Alder", bluray, [&clear, &clear], None),
            ("Birch", bluray, [&encrypted, &encrypted], Some("can't be played: its video is encrypted")),
            ("Cedar", bluray, [&clear, &encrypted], Some("part of this disc can't be played: 00001.m2ts is encrypted")),
            ("Elder", bluray, [&[0; 9000], b""], Some("can't be played: its video is damaged or cut short")),
            ("Hazel", dvd, [&plain, &plain], None),
            ("Maple", dvd, [&scrambled, &plain], Some("part of this disc can't be played: VTS_01_1.VOB is encrypted")),
        ];
        for (name, (index, one, two), video, why) in cases {
            let files: [(&str, &[u8]); 3] = [(index, b"index"), (one, video[0]), (two, video[1])];
            let folder = downloaded(&cfg, &format!("{name}.2010.BluRay-ONE"), &files).join(index);
            let whole = format!("{name}.Image.2010.iso");
            let image = downloaded(&cfg, "images", &[(&whole, &udf(&files, index.ends_with("bdmv")))]).join(&whole);
            for (title, from) in [(name.to_owned(), folder), (format!("{name} Image"), image)] {
                let at = plugin.import_file_with(&cfg, &from, film(&title)).await.unwrap().file_path.unwrap();
                let told = said().await.into_iter().filter(|s| s.starts_with(&format!("{title}: ")) && s.contains(&at));
                let told: Vec<_> = told.filter(|s| s.contains("can't be played")).collect();
                match why {
                    Some(why) => assert!(matches!(&told[..], [one] if one.ends_with(why)), "{title}: {told:?}"),
                    None => assert!(told.is_empty(), "{told:?}"),
                }
            }
        }
    })
    .await;
}

#[tokio::test]
async fn a_disc_without_its_index_is_named_not_passed_over() {
    with_quality(async {
        let shelf = Shelf::new("film-disc-cut");
        let cfg = config(&shelf);
        let plugin = Movies::default();
        let download = Path::new(&cfg.downloads_root).join("Sintel.2010.1080p.BluRay.AVC-ONE");
        for root in [Path::new(&cfg.library_root).join("Kestrel (1999)"), download.clone()] {
            disc(&root, &[("STREAM/00000.m2ts", "0123456789")]);
        }
        let failed = plugin.scan_library_with(&cfg).await.unwrap().failures;
        for title in ["Kestrel (1999)", "Sintel.2010"] {
            assert!(failed.iter().any(|f| f.contains(title) && f.contains("index.bdmv")), "{title}: {failed:?}");
        }
        assert!(plugin.movies.list().await.unwrap().is_empty());
        let refused = palantarr_manager::downloaded_one(&download, Movies::imports).await.unwrap_err().to_string();
        assert!(refused.contains("without its index.bdmv"), "{refused}");
    })
    .await;
}
