#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A series' extras: its own, and no episodes.

use std::path::{Path, PathBuf};

use palantarr_manager::{Imported as _, ScanSummary, Scans as _};
use palantarr_plugin_palantarr_tv::{Tv, TvConfig};
use palantarr_sdk::LibraryQuery;
use palantarr_sdk::runtime::Plugin;
use palantarr_sdk::testing::{FakeServer, TempDir};

const EPISODE: &str = "A Show (2001)/Season 01/A Show S01E01.mkv";
const SPECIAL: &str = "A Show (2001)/Specials/A Show S00E01.mkv";
const TRAILER: &str = "A Show (2001)/Season 01/A Show S01E01-trailer.mkv";
const SAMPLE: &str = "A Show (2001)/Season 01/Sample/a.show.s01e02.sample.mkv";
const MAKING_OF: &str = "A Show (2001)/Extras/Making Of.mkv";

fn write(lib: &Path, files: &[&str]) {
    for file in files {
        let at = lib.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, file.as_bytes()).unwrap();
    }
}

fn config(tmp: &TempDir) -> (PathBuf, TvConfig) {
    let lib = tmp.path().join("library");
    let cfg = TvConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
        ..TvConfig::default()
    };
    (lib, cfg)
}

async fn server() -> FakeServer {
    let server = FakeServer::start().await;
    server.answer_broker(|req| Ok(palantarr_manager::testing::quality(req).unwrap_or_default()));
    server
}

async fn scan(cfg: &TvConfig) -> ScanSummary {
    Tv::default().scan_library_with(cfg).await.unwrap()
}

/// Each episode with a file, as `season x episode`, and its file.
async fn episodes() -> Vec<(u32, u32, String)> {
    let kept = Tv::default().series.list().await.unwrap();
    let files = kept.iter().flat_map(|s| s.episodes());
    let mut files: Vec<_> = files.filter_map(|(s, n, e)| Some((s, n, e.file_path.clone()?))).collect();
    files.sort();
    files
}

#[tokio::test]
async fn a_series_extras_are_its_own_and_no_episodes() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("series-extras");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[EPISODE, SPECIAL, TRAILER, SAMPLE, MAKING_OF]);
            let done = scan(&cfg).await;

            assert_eq!(episodes().await, [(0, 1, SPECIAL.into()), (1, 1, EPISODE.into())]);
            assert_eq!((done.scanned_files, done.matched, done.extras, done.skipped), (2, 2, 3, vec![]));

            let shown = Tv::default().library(LibraryQuery::default()).await.unwrap();
            assert_eq!(shown.len(), 1);
            let extras: Vec<_> =
                shown[0].files.iter().filter_map(|f| Some((f.name.as_str(), f.kind.as_deref()?))).collect();
            assert_eq!(extras, [(MAKING_OF, "extra"), (TRAILER, "trailer"), (SAMPLE, "sample")]);
        })
        .await;
}

#[tokio::test]
async fn a_series_named_as_extras_is_a_series() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("series-named-extras");
            let (lib, cfg) = config(&tmp);
            let files = ["Extras/Extras S01E01.mkv", "Extras/Season 02/Extras S02E01.mkv", "Shorts/S01E01.mkv"];
            write(&lib, &files);
            let done = scan(&cfg).await;
            assert_eq!(episodes().await.len(), 3);
            assert_eq!((done.scanned_files, done.extras), (3, 0));
        })
        .await;
}

#[tokio::test]
async fn an_episode_an_earlier_scan_made_of_an_extra_lets_it_go_unless_a_person_picked_it() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("former-episodes");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[EPISODE]);
            scan(&cfg).await;
            let plugin = Tv::default();
            write(&lib, &[SAMPLE, TRAILER]);
            let mut series = plugin.series.list().await.unwrap().remove(0);
            let season = series.seasons.iter_mut().find(|s| s.season_number == 1).unwrap();
            let first = season.episodes[0].clone();
            let mut second = first.clone();
            (second.episode_number, second.file_path) = (2, Some(SAMPLE.into()));
            season.episodes.push(second);
            season.episodes[0].file_path = Some(TRAILER.into());
            season.episodes[0].picked = true;
            plugin.series.put(&series).await.unwrap();

            scan(&cfg).await;
            assert_eq!(episodes().await, [(1, 1, TRAILER.into())]);
            assert!(lib.join(SAMPLE).is_file(), "the file is left where it is");
        })
        .await;
}

#[tokio::test]
async fn a_downloads_extras_take_no_episodes_place_and_keep_the_download() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("pack-extras");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[EPISODE]);
            scan(&cfg).await;
            let pack = tmp.path().join("downloads/A.Show.S01.1080p-GRP");
            write(
                &pack,
                &[
                    "A.Show.S01E02.1080p.mkv",
                    "Sample/a.show.s01e02.sample.mkv",
                    "Featurettes/A.Show.S01E02.1080p.Inside.the.Episode.mkv",
                    "Featurettes/A.Show.S01E03.1080p.Inside.the.Episode.mkv",
                ],
            );
            let id = Tv::default().series.list().await.unwrap().remove(0).id;
            let done = Tv::default().import_download_with(&cfg, &pack, Some(&id)).await.unwrap();
            assert_eq!(done.imported_episodes, ["S01E02"]);
            assert!(!done.whole(), "taken off its client, its extras would go with it");
            let bytes = std::fs::read(lib.join(&done.destination_paths[0])).unwrap();
            assert_eq!(bytes, b"A.Show.S01E02.1080p.mkv");
        })
        .await;
}

#[tokio::test]
async fn an_extra_a_scan_had_a_person_asked_about_is_taken_back() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("series-extra-asked-about");
            let (lib, cfg) = config(&tmp);
            // Alone there, its episode not come yet.
            let (trailer, episode) = ("Alpha/Season 1/S01E01-trailer.mkv", "Alpha/Season 1/S01E01.mkv");
            write(&lib, &[trailer]);
            assert_eq!(scan(&cfg).await.held, 1);
            reviewed.lock().unwrap().clear();

            write(&lib, &[episode]);
            let done = scan(&cfg).await;
            assert_eq!((done.extras, done.held, done.failures), (1, 1, vec![]));
            let said = std::mem::take(&mut *reviewed.lock().unwrap());
            let said: Vec<_> = said.iter().map(|r| (r.importer.as_str(), Path::new(&r.path), r.withdrawn)).collect();
            let (trailer, episode) = (lib.join(trailer), lib.join(episode));
            assert_eq!(said, [("palantarr-tv", trailer.as_path(), true), ("palantarr-tv", episode.as_path(), false)]);
            assert!(trailer.is_file(), "the file is left where it is");
        })
        .await;
}
