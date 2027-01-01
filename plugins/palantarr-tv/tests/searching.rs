#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Searching the indexers for a series' wanted episodes: what's asked, and
//! what's grabbed from the answers.

use std::sync::{Arc, Mutex};

use palantarr_manager::Described;
use palantarr_plugin_palantarr_tv::{EpisodeRecord, SeasonRecord, SeriesRecord, Tv};
use palantarr_sdk::testing::FakeServer;
use serde_json::{Value, json};

/// What a search asked and handed off: the indexers' queries, and the
/// releases submitted to a download client.
#[derive(Default)]
struct Asked {
    queries: Vec<String>,
    submitted: Vec<String>,
}

/// Searches `series` (kept as `s`) once, the indexers answering a query
/// with `answer`'s release names: what was asked.
async fn searched(series: SeriesRecord, answer: fn(&str) -> Vec<&'static str>) -> Asked {
    let asked = Arc::new(Mutex::new(Asked::default()));
    let kept = asked.clone();
    let server = FakeServer::start().await;
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        let payload = match req.capability.as_str() {
            "indexer.search" => {
                let query = req.payload["query"].as_str().unwrap_or_default().to_owned();
                let results: Vec<Value> = answer(&query)
                    .into_iter()
                    .map(|t| json!({ "title": t, "download_url": format!("https://idx/{t}.nzb"), "protocol": "nzb" }))
                    .collect();
                kept.lock().unwrap().queries.push(query);
                json!({ "results": results })
            }
            _ => {
                kept.lock().unwrap().submitted.push(req.payload["name"].as_str().unwrap_or_default().to_owned());
                json!({ "id": "1" })
            }
        };
        Ok(serde_json::from_value(json!({ "answers": [{ "plugin": "p", "payload": payload }] })).unwrap())
    });
    let host = server.host();
    server
        .within(async {
            let plugin = Tv::default();
            plugin.series.put(&series).await.unwrap();
            plugin.search_and_grab_series_on(&host, "s", None, false).await.unwrap();
        })
        .await;
    std::mem::take(&mut *asked.lock().unwrap())
}

fn episode(season: u32, number: u32, air_date: Option<&str>, on_hand: bool) -> EpisodeRecord {
    EpisodeRecord {
        season_number: season,
        episode_number: number,
        air_date: air_date.map(str::to_owned),
        monitored: true,
        has_file: on_hand,
        quality: on_hand.then(|| palantarr_manager::testing::CUTOFF.to_owned()),
        ..Default::default()
    }
}

fn series(title: &str, seasons: Vec<Vec<EpisodeRecord>>) -> SeriesRecord {
    SeriesRecord {
        id: "s".into(),
        about: Described { title: title.into(), ..Default::default() },
        status: "continuing".into(),
        monitored: true,
        seasons: seasons
            .into_iter()
            .enumerate()
            .map(|(i, episodes)| SeasonRecord { season_number: i as u32 + 1, monitored: true, episodes, art: None })
            .collect(),
        updated_at: "2026-12-01T00:00:00Z".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_daily_shows_episode_not_yet_aired_is_not_wanted() {
    let show = series(
        "Daily Talk",
        vec![vec![episode(1, 1, Some("2026-01-05"), false), episode(1, 2, Some("2099-01-05"), false)]],
    );
    let asked = searched(show, |_| {
        vec!["Daily.Talk.2026.01.05.720p.HDTV.x264-GRP", "Daily.Talk.2099.01.05.1080p.WEB-DL.H264-GRP"]
    })
    .await;
    assert_eq!(asked.submitted, ["Daily.Talk.2026.01.05.720p.HDTV.x264-GRP"]);
}

#[tokio::test]
async fn each_missing_episode_is_grabbed_from_one_search() {
    let show = series("Some Show", vec![vec![episode(1, 1, None, false), episode(1, 2, None, false)]]);
    let asked = searched(show, |_| {
        vec![
            "Some.Show.S01E01.1080p.WEB-DL.H264-GRP",
            "Some.Show.S01E01.720p.HDTV.x264-GRP",
            "Some.Show.S01E02.720p.HDTV.x264-GRP",
        ]
    })
    .await;
    assert_eq!(asked.submitted, ["Some.Show.S01E01.1080p.WEB-DL.H264-GRP", "Some.Show.S01E02.720p.HDTV.x264-GRP"]);
    assert_eq!(asked.queries, ["Some Show S01"]);
}

#[tokio::test]
async fn an_episode_numbered_through_the_series_is_found_by_its_title_and_grabbed() {
    // Season 2's episodes are the series' 3rd and 4th.
    let show = series(
        "Hoshi no Kanata",
        vec![
            vec![episode(1, 1, None, true), episode(1, 2, None, true)],
            vec![episode(2, 1, None, false), episode(2, 2, None, false)],
        ],
    );
    let asked = searched(show, |query| match query {
        "Hoshi no Kanata" => vec![
            "[Kawaii-Subs] Hoshi no Kanata - 02 [1080p][A1B2C3D4].mkv",
            "[Kawaii-Subs] Hoshi no Kanata - 03 [1080p][B2C3D4E5].mkv",
            "[Kawaii-Subs] Hoshi no Kanata - 04 [1080p][C3D4E5F6].mkv",
        ],
        _ => vec![],
    })
    .await;
    assert_eq!(
        asked.submitted,
        [
            "[Kawaii-Subs] Hoshi no Kanata - 03 [1080p][B2C3D4E5].mkv",
            "[Kawaii-Subs] Hoshi no Kanata - 04 [1080p][C3D4E5F6].mkv"
        ]
    );
    assert_eq!(asked.queries, ["Hoshi no Kanata S02", "Hoshi no Kanata"]);
}

#[tokio::test]
async fn a_partly_held_seasons_search_grabs_only_its_missing_episodes() {
    // Its episodes have aired: their days are known.
    let aired = |e: u32| format!("2011-0{e}-01");
    let show = series("Some Show", vec![(1..=4).map(|e| episode(1, e, Some(&aired(e)), e <= 2)).collect()]);
    let asked = searched(show, |_| {
        vec![
            "Some.Show.S01E01.720p.HDTV.x264-GRP",
            "Some.Show.S01E02.720p.HDTV.x264-GRP",
            "Some.Show.S01E03.720p.HDTV.x264-GRP",
            "Some.Show.S01E04.720p.HDTV.x264-GRP",
        ]
    })
    .await;
    assert_eq!(asked.submitted, ["Some.Show.S01E03.720p.HDTV.x264-GRP", "Some.Show.S01E04.720p.HDTV.x264-GRP"]);
}

/// `title`, also known as `aliases`.
fn known_as(mut show: SeriesRecord, aliases: &[&str]) -> SeriesRecord {
    show.about.aliases = aliases.iter().copied().map(palantarr_sdk::TitleAlias::new).collect();
    show
}

#[tokio::test]
async fn a_title_found_only_under_another_name_is_grabbed() {
    let show = known_as(
        series("Frieren: Beyond Journey's End", vec![vec![episode(1, 1, None, false)]]),
        &["Sousou no Frieren", "葬送のフリーレン"],
    );
    let asked = searched(show, |query| match query {
        "Sousou no Frieren S01" => vec!["Sousou.no.Frieren.S01E01.1080p.WEB.H264-VARYG"],
        _ => vec!["Frieren.The.Slayer.S01E01.1080p.WEB.H264-GRP"],
    })
    .await;
    assert_eq!(asked.submitted, ["Sousou.no.Frieren.S01E01.1080p.WEB.H264-VARYG"]);
    // Each name with the season, then (its episodes counted through the series) alone.
    assert_eq!(
        asked.queries,
        ["Frieren: Beyond Journey's End S01", "Frieren: Beyond Journey's End", "Sousou no Frieren S01"]
    );
}

#[tokio::test]
async fn an_episode_numbered_through_the_series_is_found_by_another_name_alone() {
    let show = known_as(
        series(
            "Attack on Titan",
            vec![vec![episode(1, 1, None, true), episode(1, 2, None, true)], vec![episode(2, 1, None, false)]],
        ),
        &["Shingeki no Kyojin"],
    );
    let asked = searched(show, |query| match query {
        "Shingeki no Kyojin" => vec!["[SubsPlease] Shingeki no Kyojin - 03 (1080p) [8E4D2A31].mkv"],
        _ => vec![],
    })
    .await;
    assert_eq!(asked.submitted, ["[SubsPlease] Shingeki no Kyojin - 03 (1080p) [8E4D2A31].mkv"]);
    assert_eq!(
        asked.queries,
        ["Attack on Titan S02", "Attack on Titan", "Shingeki no Kyojin S02", "Shingeki no Kyojin"]
    );
}

#[tokio::test]
async fn a_release_named_for_another_title_is_still_refused() {
    let names = ["Frieren", "Sousou no Frieren", "葬送のフリーレン", "Frieren: Remnants of the Departed"];
    let show = known_as(series("Frieren: Beyond Journey's End", vec![vec![episode(1, 1, None, false)]]), &names);
    let asked = searched(show, |_| vec!["Frieren.The.Slayer.S01E01.1080p.WEB.H264-GRP"]).await;
    assert!(asked.submitted.is_empty(), "{:?}", asked.submitted);
    // Its title, then a bounded few of its other names, each with the season and alone.
    assert_eq!(asked.queries.len(), 2 * (1 + palantarr_manager::OTHER_NAMES_SEARCHED), "{:?}", asked.queries);
}

#[tokio::test]
async fn other_names_are_asked_only_when_the_main_title_finds_nothing() {
    let show = known_as(series("Some Show", vec![vec![episode(1, 1, None, false)]]), &["Ein Programm"]);
    let asked = searched(show, |_| vec!["Some.Show.S01E01.1080p.WEB-DL.H264-GRP"]).await;
    assert_eq!(asked.submitted, ["Some.Show.S01E01.1080p.WEB-DL.H264-GRP"]);
    assert_eq!(asked.queries, ["Some Show S01"]);
}
