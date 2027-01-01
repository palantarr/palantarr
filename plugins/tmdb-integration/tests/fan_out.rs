//! What TMDB is asked several things for: each answered on its own, and
//! nothing asked twice that can't have changed.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use palantarr_catalogue::brokered;
use palantarr_plugin_tmdb_integration::{Tmdb, TmdbConfig};
use palantarr_sdk::testing::{Answer, Upstream};
use serde_json::{Value, json};

fn config(up: &Upstream) -> TmdbConfig {
    TmdbConfig {
        api_token: "0123456789abcdef0123456789abcdef".into(),
        api_url: up.url().into(),
        image_base_url: "https://image.example/t/p".into(),
        language: "en-US".into(),
        region: None,
        cache_ttl_hours: 24,
    }
}

fn titled(id: u64) -> Value {
    json!({ "results": [{ "id": id, "title": "A title", "name": "A title" }] })
}

#[tokio::test]
async fn a_discover_list_that_fails_leaves_the_others() {
    let up = Upstream::start(|asked| {
        if asked.is("GET", "/trending/movie/week") {
            Answer::json(json!({})).with_status(500)
        } else {
            Answer::json(titled(1))
        }
    })
    .await;
    let got = Tmdb::default().discover_with(&config(&up), json!({})).await.expect("the other lists");
    let labels: Vec<&str> = got["lists"].as_array().unwrap().iter().map(|l| l["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Trending TV", "Popular movies", "Popular TV", "Upcoming movies", "On the air TV"]);
    let failures = got["failures"].as_array().expect("the list it answers without");
    assert_eq!(failures.len(), 1, "{got}");
    assert!(failures[0].as_str().unwrap().starts_with("Trending movies: "), "{got}");

    let down = Upstream::start(|_| Answer::json(json!({})).with_status(500)).await;
    let all = Tmdb::default().discover_with(&config(&down), json!({})).await;
    assert!(all.is_err(), "every list failing is a failure: {all:?}");
}

#[tokio::test]
async fn an_outside_id_is_found_once() {
    let up = Upstream::start(|asked| {
        if asked.path.starts_with("/find/") {
            Answer::json(json!({ "movie_results": [{ "id": 7 }], "tv_results": [] }))
        } else {
            Answer::json(json!({ "id": 7, "title": "A title" }))
        }
    })
    .await;
    let (tmdb, c) = (Tmdb::default(), config(&up));
    let asked = json!({ "media_type": "movie", "external_ids": { "imdb": "tt0000007" } });
    for _ in 0..2 {
        let got = brokered(&tmdb, &c, "catalogue.lookup", asked.clone()).await.unwrap();
        assert_eq!(got["item"]["id"], "7", "{got}");
    }
    assert_eq!(up.asked().iter().filter(|a| a.path.starts_with("/find/")).count(), 1);
}

#[tokio::test]
async fn a_season_that_fails_fails_the_lookup_and_is_not_kept() {
    let failing = Arc::new(AtomicBool::new(true));
    let fails = failing.clone();
    let up = Upstream::start(move |asked| {
        if asked.path.starts_with("/tv/7/season/2") && fails.load(Ordering::SeqCst) {
            Answer::json(json!({})).with_status(500)
        } else if asked.path.starts_with("/tv/7/season/") {
            Answer::json(json!({ "episodes": [{ "episode_number": 1, "name": "One" }] }))
        } else {
            Answer::json(json!({
                "id": 7,
                "name": "A show",
                "seasons": [{ "season_number": 1, "name": "" }, { "season_number": 2, "name": "" }],
            }))
        }
    })
    .await;
    let (tmdb, c) = (Tmdb::default(), config(&up));
    let asked = json!({ "id": "7", "media_type": "series" });
    let got = brokered(&tmdb, &c, "catalogue.lookup", asked.clone()).await;
    assert!(got.is_err(), "a season TMDB didn't give is a failure, not a season of none: {got:?}");

    failing.store(false, Ordering::SeqCst);
    let got = brokered(&tmdb, &c, "catalogue.lookup", asked).await.unwrap();
    let episodes: Vec<usize> =
        got["item"]["parts"].as_array().unwrap().iter().map(|s| s["parts"].as_array().unwrap().len()).collect();
    assert_eq!(episodes, [1, 1], "{got}");
}
