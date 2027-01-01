//! A manager whose download fails or stalls, through a real server: the
//! client's event reaches it by its subscriptions, the release is
//! blocklisted, and the next one is grabbed, the quality plugin ranking
//! them.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{CatalogueTitle, events, runtime::Plugin};
use palantarr_stack_tests::{
    Server,
    managers::{Feeds, release},
    requests::Ui,
};
use serde_json::json;

/// An admin requests `item` of `media_type` from `manager`, with `feeds`
/// its catalogue, indexer and client; then each release it grabs fails,
/// with `kinds` in turn. What the client was handed.
async fn fail_each<P: Plugin>(manager: P, feeds: Feeds, media_type: &str, item: &str, kinds: &[&str]) -> Vec<String> {
    let s = Server::start(None, true).await;
    let id = manager.manifest().id;
    s.run(Requests).await;
    s.run(palantarr_plugin_palantarr_quality::Quality).await;
    s.run(manager).await;
    let client = s.serve(feeds.clone()).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", "ada@example.com").await.0, 200);
    let asked = json!({"plugin": id, "media_type": media_type, "item_id": item, "title": item});
    let (status, made) = ui.post("plugins/palantarr-requests/app/requests", "ada@example.com", asked).await;
    assert_eq!(status, 200, "{made}");
    for (n, kind) in kinds.iter().enumerate() {
        let handed = feeds.handed_at_least(n + 1).await;
        let Some(last) = handed.get(n) else { panic!("{id} grabbed only {handed:?}") };
        Feeds::give_up(&client, kind, media_type, item, last).await;
    }
    feeds.handed_at_least(kinds.len() + 1).await
}

#[tokio::test]
async fn a_film_whose_download_fails_or_stalls_is_grabbed_again_from_another_release() {
    let (best, next, last) = (
        "The.Matrix.1999.1080p.BluRay.x265-GRP",
        "The.Matrix.1999.1080p.WEB-DL.x264-GRP",
        "The.Matrix.1999.720p.WEB-DL.x264-GRP",
    );
    let feeds = Feeds {
        titles: vec![CatalogueTitle {
            id: "tmdb-603".into(),
            media_type: "movie".into(),
            title: "The Matrix".into(),
            year: Some(1999),
            ..Default::default()
        }],
        releases: vec![release(best), release(next), release(last)],
        ..Default::default()
    };
    let handed = fail_each(
        palantarr_plugin_palantarr_movies::Movies::default(),
        feeds,
        "movie",
        "tmdb-603",
        &[events::DOWNLOAD_FAILED, events::DOWNLOAD_STALLED],
    )
    .await;
    assert_eq!(handed, [best, next, last]);
}

#[tokio::test]
async fn a_game_whose_download_fails_or_stalls_is_grabbed_again_from_another_release() {
    let releases = ["Hades.II-GOG", "Hades.II.v1.0-GOG", "Hades.II-RUNE"];
    let feeds = Feeds {
        titles: vec![CatalogueTitle {
            id: "hades-ii".into(),
            media_type: "game".into(),
            title: "Hades II".into(),
            ..Default::default()
        }],
        releases: releases.map(release).to_vec(),
        ..Default::default()
    };
    let mut handed = fail_each(
        palantarr_plugin_palantarr_games::Games::default(),
        feeds,
        "game",
        "hades-ii",
        &[events::DOWNLOAD_FAILED, events::DOWNLOAD_STALLED],
    )
    .await;
    handed.sort();
    let mut all = releases.map(String::from).to_vec();
    all.sort();
    assert_eq!(handed, all, "each release once");
}

#[tokio::test]
async fn a_series_whose_download_fails_or_stalls_is_grabbed_again_from_another_release() {
    let releases = [
        "Severance.S01.1080p.WEB-DL.x264-GRP",
        "Severance.S01.1080p.BluRay.x264-GRP",
        "Severance.S01.720p.WEB-DL.x264-GRP",
    ];
    let feeds = Feeds {
        titles: vec![CatalogueTitle {
            id: "tvdb-371980".into(),
            media_type: "series".into(),
            title: "Severance".into(),
            year: Some(2022),
            ..Default::default()
        }],
        releases: releases.map(release).to_vec(),
        ..Default::default()
    };
    let mut handed = fail_each(
        palantarr_plugin_palantarr_tv::Tv::default(),
        feeds,
        "series",
        "tvdb-371980",
        &[events::DOWNLOAD_FAILED, events::DOWNLOAD_STALLED],
    )
    .await;
    handed.sort();
    let mut all = releases.map(String::from).to_vec();
    all.sort();
    assert_eq!(handed, all, "each release once");
}

/// An admin requests `item` of `media_type` from `manager`, with `feeds`
/// its catalogue, indexer and client; then blocklists by hand, through the
/// app, the release it grabbed. What the client was handed.
async fn block_by_hand<P: Plugin>(manager: P, feeds: Feeds, media_type: &str, item: &str) -> Vec<String> {
    let s = Server::start(None, true).await;
    let id = manager.manifest().id;
    s.run(Requests).await;
    s.run(palantarr_plugin_palantarr_quality::Quality).await;
    s.run(manager).await;
    s.serve(feeds.clone()).await;
    let ui = Ui(s.ui.clone());
    let admin = "ada@example.com";
    assert_eq!(ui.get("me", admin).await.0, 200);
    let asked = json!({"plugin": id, "media_type": media_type, "item_id": item, "title": item});
    let (status, made) = ui.post("plugins/palantarr-requests/app/requests", admin, asked).await;
    assert_eq!(status, 200, "{made}");
    let first = feeds.handed_at_least(1).await[0].clone();
    // As the item's view names it: its id in the library.
    let (status, library) = ui.get(&format!("library/page?media_types={media_type}&limit=500"), admin).await;
    assert_eq!(status, 200, "{library}");
    let kept = library["rows"].as_array().unwrap().iter().find(|i| i["plugin"] == id.as_str()).unwrap();
    let block = json!({"id": kept["id"], "release": first, "reason": "wrong language"});
    let (status, said) = ui.post(&format!("plugins/{id}/app/blocklist"), admin, block).await;
    assert_eq!(status, 200, "{said}");
    feeds.handed_at_least(2).await
}

#[tokio::test]
async fn a_games_release_blocklisted_by_hand_is_replaced_by_another() {
    let releases = ["Hades.II-GOG", "Hades.II-RUNE"];
    let feeds = Feeds {
        titles: vec![CatalogueTitle {
            id: "hades-ii".into(),
            media_type: "game".into(),
            title: "Hades II".into(),
            ..Default::default()
        }],
        releases: releases.map(release).to_vec(),
        ..Default::default()
    };
    let handed = block_by_hand(palantarr_plugin_palantarr_games::Games::default(), feeds, "game", "hades-ii").await;
    assert_eq!(handed.len(), 2, "{handed:?}");
    assert_ne!(handed[0], handed[1]);
}

#[tokio::test]
async fn a_series_release_blocklisted_by_hand_is_replaced_by_another() {
    let releases = ["Severance.S01.1080p.WEB-DL.x264-GRP", "Severance.S01.720p.WEB-DL.x264-GRP"];
    let feeds = Feeds {
        titles: vec![CatalogueTitle {
            id: "tvdb-371980".into(),
            media_type: "series".into(),
            title: "Severance".into(),
            year: Some(2022),
            ..Default::default()
        }],
        releases: releases.map(release).to_vec(),
        ..Default::default()
    };
    let handed = block_by_hand(palantarr_plugin_palantarr_tv::Tv::default(), feeds, "series", "tvdb-371980").await;
    assert_eq!(handed, releases);
}
