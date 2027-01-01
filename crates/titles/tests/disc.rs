//! Discs as a library keeps them.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use palantarr_titles::{disc, film};

#[test]
fn a_discs_folder_is_one_title_by_its_index() {
    let title = |p: &str| disc::is_library_video(Path::new(p));
    for is in [
        "Alpha (2026)/Alpha.iso",
        "Alpha (2026)/Alpha.mkv",
        "Alpha (2026)/BDMV/index.bdmv",
        r"C:\films\Alpha (2026)\video_ts\video_ts.ifo",
    ] {
        assert!(title(is), "{is}");
    }
    for isnt in [
        "Alpha (2026)/BDMV/STREAM/00001.m2ts",
        "Alpha (2026)/BDMV/BACKUP/index.bdmv",
        "Alpha (2026)/BDMV/MovieObject.bdmv",
        "Alpha (2026)/VIDEO_TS/VTS_01_0.IFO",
        "Alpha (2026)/index.bdmv",
        "Alpha (2026)/Alpha.nfo",
    ] {
        assert!(!title(isnt), "{isnt}");
    }
}

#[test]
fn a_disc_is_named_by_its_image_or_the_folder_it_is_in() {
    assert_eq!(disc::folder("Alpha (2026)/BDMV/index.bdmv"), Some("Alpha (2026)/BDMV"));
    assert_eq!(disc::folder("Alpha (2026)/Alpha.iso"), None);
    assert_eq!(disc::named("Alpha (2026)/BDMV/index.bdmv"), "Alpha (2026)");
    assert_eq!(disc::named("Alpha.iso"), "Alpha.iso");
    assert_eq!(disc::file_name(Path::new("films/Alpha (2026)/BDMV/index.bdmv")), "Alpha (2026)");
    assert_eq!(disc::file_name(Path::new("films/Alpha.iso")), "Alpha.iso");
    assert!(disc::is_disc("Alpha.ISO") && disc::is_disc("VIDEO_TS/VIDEO_TS.IFO") && !disc::is_disc("Alpha.mkv"));
    for path in ["Films/Alpha (2026)/BDMV/index.bdmv", "Films/Alpha (2026).iso"] {
        let parsed = film::parse(path);
        assert_eq!((parsed.title.as_str(), parsed.year), ("Alpha", Some(2026)), "{path}");
    }
}

#[test]
fn a_disc_folder_without_its_index_is_told_by_the_index_it_hasnt() {
    let missing = |files: &[&str]| {
        let files: Vec<_> = files.iter().map(PathBuf::from).collect();
        disc::missing_indexes(&files).into_iter().collect::<Vec<_>>()
    };
    let whole =
        ["A/BDMV/index.bdmv", "A/BDMV/STREAM/1.m2ts", "B/video_ts/video_ts.ifo", "B/video_ts/VTS_01_1.VOB", "C.mkv"];
    assert_eq!(missing(&whole), Vec::<PathBuf>::new());
    let cut = ["A/BDMV/STREAM/1.m2ts", "A/BDMV/BACKUP/index.bdmv", "B/VIDEO_TS/VTS_01_1.VOB", "C/BDMV/index.bdmv"];
    assert_eq!(missing(&cut), [PathBuf::from("A/BDMV/index.bdmv"), PathBuf::from("B/VIDEO_TS/VIDEO_TS.IFO")]);
}
