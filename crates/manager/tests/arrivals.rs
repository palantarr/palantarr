#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Which of the files waiting in the downloads folder a scan imports.

use std::path::{Path, PathBuf};

use palantarr_manager::testing::with_quality;
use palantarr_manager::{Arrival, Choice, Judge, OnHand};
use palantarr_sdk::testing::FakeServer;
use palantarr_titles::quality::parse_quality;

fn arrivals(names: &[&str]) -> Vec<Arrival> {
    let downloads = Path::new("downloads");
    names.iter().map(|n| Arrival::new(downloads, downloads.join(n), &parse_quality(n))).collect()
}

fn held(quality: &str) -> Option<OnHand> {
    Some(OnHand { quality: Some(quality.into()), ..Default::default() })
}

async fn choose(have: Option<OnHand>, names: &[&str]) -> Choice {
    Judge::new("movie").choose(None, have, &arrivals(names)).await.unwrap()
}

#[tokio::test]
async fn a_title_wanted_takes_the_best_whatever_its_order() {
    with_quality(async {
        assert_eq!(choose(None, &["A.480p.DVDRip", "B.720p.WEB-DL", "C.720p.HDTV"]).await, Choice::Take(1));
        assert_eq!(choose(None, &["A.720p.WEB-DL", "B.720p.WEB-DL"]).await, Choice::Take(0), "the first of equals");
        assert_eq!(choose(None, &[]).await, Choice::Leave(vec![]));
    })
    .await;
}

#[tokio::test]
async fn a_file_held_is_replaced_only_below_its_cutoff_and_by_better() {
    with_quality(async {
        assert_eq!(choose(held("HDTV 720p"), &["A.480p.DVDRip", "B.720p.WEB-DL"]).await, Choice::Take(1));
        let Choice::Leave(why) = choose(held("HDTV 720p"), &["A.480p.DVDRip", "B.720p.HDTV"]).await else {
            panic!("equal, or worse, taken")
        };
        assert_eq!(why, ["not better", "not better"]);
        for enough in ["WEB-DL 1080p", "Unknown"] {
            let Choice::Leave(why) = choose(held(enough), &["A.2160p.BluRay"]).await else { panic!("over {enough}") };
            assert!(why[0].contains("enough for its profile"), "{why:?}");
        }
    })
    .await;
}

/// Only what's compared needs the quality plugin.
#[tokio::test]
async fn one_file_for_a_title_wanted_is_taken_unasked_and_no_other_unjudged() {
    let server = FakeServer::start().await;
    server
        .within(async {
            assert_eq!(choose(None, &["A.480p.DVDRip"]).await, Choice::Take(0));
            let mut judge = Judge::new("movie");
            assert!(judge.choose(None, None, &arrivals(&["A.480p", "B.720p"])).await.is_err());
            assert!(judge.choose(None, held("HDTV 720p"), &arrivals(&["A.1080p"])).await.is_err());
        })
        .await;
}

/// A file named for nothing goes by its folder's release.
#[tokio::test]
async fn a_file_is_the_release_the_nearest_name_says() {
    let release = |path: &str| {
        let downloads = Path::new("downloads");
        let arrival = Arrival::new(downloads, downloads.join(path), &parse_quality("720p"));
        (arrival.path.clone(), format!("{arrival:?}"))
    };
    let (path, said) = release("Kestrel.1998.720p.WEB-DL-ONE/video.mkv");
    assert_eq!(path, PathBuf::from("downloads").join("Kestrel.1998.720p.WEB-DL-ONE/video.mkv"));
    assert!(said.contains("release: \"Kestrel.1998.720p.WEB-DL-ONE\""), "{said}");
    assert!(release("Pack.1080p/Kestrel.720p.mkv").1.contains("release: \"Kestrel.720p\""));
    assert!(release("Pack/Kestrel.mkv").1.contains("release: \"Kestrel\""));
}
