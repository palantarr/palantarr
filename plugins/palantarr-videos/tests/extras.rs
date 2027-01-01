#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A video's extras: its own, and no videos.

use std::path::{Path, PathBuf};

use palantarr_plugin_palantarr_videos::{Videos, VideosConfig};
use palantarr_sdk::runtime::Plugin;
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{BrokerResponse, LibraryQuery};

const VIDEO: &str = "A Channel/A Talk (2020)/A Talk.mp4";
const TRAILER: &str = "A Channel/A Talk (2020)/A Talk-trailer.mp4";
const MAKING_OF: &str = "A Channel/A Talk (2020)/Featurettes/Making Of.mkv";

fn write(lib: &Path, files: &[&str]) {
    for file in files {
        let at = lib.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, file.as_bytes()).unwrap();
    }
}

fn config(tmp: &TempDir) -> (PathBuf, VideosConfig) {
    let lib = tmp.path().join("library");
    let cfg = VideosConfig { library_root: lib.to_string_lossy().into_owned(), ..Default::default() };
    (lib, cfg)
}

async fn server() -> FakeServer {
    let server = FakeServer::start().await;
    server.answer_broker(|_| Ok(BrokerResponse::default()));
    server
}

async fn kept() -> Vec<String> {
    let mut kept: Vec<_> = Videos.all().await.unwrap().into_iter().filter_map(|v| v.file_path).collect();
    kept.sort();
    kept
}

#[tokio::test]
async fn a_videos_extras_are_its_own_and_no_videos() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("video-extras");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[VIDEO, TRAILER, MAKING_OF]);
            let said = Videos.scan_with(&cfg).await.unwrap().message;
            assert_eq!(kept().await, [VIDEO]);
            assert!(said.contains("Scanned 1 video file(s)") && said.contains("2 extra(s)"), "{said}");

            let shown = Videos.library(LibraryQuery::default()).await.unwrap();
            let files: Vec<_> = shown[0].files.iter().map(|f| (f.name.as_str(), f.kind.as_deref())).collect();
            assert_eq!(files, [(VIDEO, None), (TRAILER, Some("trailer")), (MAKING_OF, Some("featurette"))]);
            assert_eq!(shown[0].asset_types, ["video/mp4"]);

            // Each is there to be played, of its kind.
            let played = Videos.assets("video", &shown[0].id).await.unwrap().assets;
            let played: Vec<_> = played.iter().map(|a| (a.filename.as_str(), a.kind.as_deref())).collect();
            assert_eq!(
                played,
                [("A Talk.mp4", None), ("A Talk-trailer.mp4", Some("trailer")), ("Making Of.mkv", Some("featurette"))]
            );
        })
        .await;
}

#[tokio::test]
async fn a_channels_shorts_are_videos() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("channel-shorts");
            let (lib, cfg) = config(&tmp);
            let files = ["A Channel/Another.mp4", "A Channel/Shorts/A Clip.mp4", "A Channel/Shorts/One More.mp4"];
            write(&lib, &files);
            Videos.scan_with(&cfg).await.unwrap();
            assert_eq!(kept().await, files);
        })
        .await;
}

#[tokio::test]
async fn a_video_an_earlier_scan_made_of_an_extra_goes() {
    server()
        .await
        .within(async {
            let tmp = TempDir::new("former-videos");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[TRAILER, MAKING_OF]);
            // With no video beside them, each is one.
            Videos.scan_with(&cfg).await.unwrap();
            assert_eq!(kept().await, [TRAILER, MAKING_OF]);
            write(&lib, &[VIDEO]);
            Videos.scan_with(&cfg).await.unwrap();
            assert_eq!(kept().await, [VIDEO]);
            assert!(lib.join(TRAILER).is_file() && lib.join(MAKING_OF).is_file(), "left where they are");
        })
        .await;
}
