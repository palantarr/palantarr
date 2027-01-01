#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Searching the indexers for a wanted film: what's asked, and what's
//! grabbed from the answers.

use std::sync::{Arc, Mutex};

use palantarr_manager::{Described, GradedManager, OTHER_NAMES_SEARCHED};
use palantarr_plugin_palantarr_movies::{MovieRecord, Movies};
use palantarr_sdk::{TitleAlias, testing::FakeServer};
use serde_json::{Value, json};

/// Searches for `film` (kept as `m`) once, the indexers answering a query
/// with `answer`'s release names: the queries asked, and what was grabbed.
async fn searched(film: MovieRecord, answer: fn(&str) -> Vec<&'static str>) -> (Vec<String>, Vec<String>) {
    let queries = Arc::new(Mutex::new(vec![]));
    let asked = queries.clone();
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
                asked.lock().unwrap().push(query);
                json!({ "results": results })
            }
            _ => json!({ "id": "1" }),
        };
        Ok(serde_json::from_value(json!({ "answers": [{ "plugin": "p", "payload": payload }] })).unwrap())
    });
    let grabbed = server
        .within(async {
            let plugin = Movies::default();
            plugin.movies.put(&film).await.unwrap();
            plugin.search_wanted(Some("m")).await.unwrap();
            plugin.movies.get("m").await.unwrap().unwrap().grabs.grabbed
        })
        .await;
    (std::mem::take(&mut *queries.lock().unwrap()), grabbed)
}

fn wanted(title: &str, year: i32, aliases: &[&str]) -> MovieRecord {
    MovieRecord {
        id: "m".into(),
        about: Described {
            title: title.into(),
            year: Some(year),
            aliases: aliases.iter().copied().map(TitleAlias::new).collect(),
            ..Default::default()
        },
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_title_found_only_under_another_name_is_grabbed() {
    let film = wanted("Spirited Away", 2001, &["spirited away", "Sen to Chihiro no Kamikakushi", "千と千尋の神隠し"]);
    let (queries, grabbed) = searched(film, |query| match query {
        "Sen to Chihiro no Kamikakushi 2001" => vec!["Sen.to.Chihiro.no.Kamikakushi.2001.1080p.BluRay.x264-HANDJOB"],
        _ => vec!["Spirited.Away.Live.On.Stage.2022.1080p.WEB.H264-GRP"],
    })
    .await;
    assert_eq!(grabbed, ["Sen.to.Chihiro.no.Kamikakushi.2001.1080p.BluRay.x264-HANDJOB"]);
    // Its title, then its other names (the same name told once) until one is found.
    assert_eq!(queries, ["Spirited Away 2001", "Sen to Chihiro no Kamikakushi 2001"]);
}

#[tokio::test]
async fn a_release_named_for_another_title_is_still_refused() {
    let names = ["Léon", "The Professional", "Leon der Profi", "Léon el profesional", "Профессионал"];
    let film = wanted("Léon: The Professional", 1994, &names);
    let (queries, grabbed) = searched(film, |_| vec!["The.Professional.1981.FRENCH.1080p.BluRay.x264-LOST"]).await;
    assert!(grabbed.is_empty(), "{grabbed:?}");
    // Its title, then a bounded few of its other names, each once.
    assert_eq!(queries.len(), 1 + OTHER_NAMES_SEARCHED, "{queries:?}");
    assert_eq!(queries[..3], ["Léon: The Professional 1994", "Léon 1994", "The Professional 1994"]);
}

#[tokio::test]
async fn other_names_are_asked_only_when_the_main_title_finds_nothing() {
    let film = wanted("Spirited Away", 2001, &["Sen to Chihiro no Kamikakushi"]);
    let (queries, grabbed) = searched(film, |_| vec!["Spirited.Away.2001.1080p.BluRay.x264-GRP"]).await;
    assert_eq!(grabbed, ["Spirited.Away.2001.1080p.BluRay.x264-GRP"]);
    assert_eq!(queries, ["Spirited Away 2001"]);
}
