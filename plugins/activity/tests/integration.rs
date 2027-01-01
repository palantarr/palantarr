#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{Duration, Utc};
use palantarr_plugin_activity::{
    Activity,
    model::{RetentionRule, evaluate_retention, merge_discover, merge_history, merge_queue},
};
use palantarr_sdk::{BrokerAnswer, BrokerRequest, BrokerResponse, Failure, ProgressItem, runtime::Host};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[test]
fn merges_queue_with_partial_failures_and_status_ordering() {
    let resp = BrokerResponse {
        answers: vec![
            BrokerAnswer {
                plugin: "client".into(),
                payload: json!({
                    "items": [
                        { "id": "q1", "title": "Dune", "media_type": "movie", "status": "downloading", "progress": 64.5, "removable": true },
                        { "id": "q2", "title": "Bad Release", "media_type": "movie", "status": "failed", "progress": 10.0, "error": "stalled" }
                    ]
                }),
            },
            BrokerAnswer { plugin: "films".into(), payload: json!("malformed-payload") },
        ],
        failures: vec![Failure::new("shows", "timeout")],
    };

    let (items, failures) = merge_queue(resp, None);
    assert_eq!(items.len(), 2);
    // Failed items sort ahead of downloading items.
    assert_eq!(items[0].item.id, "q2");
    assert_eq!(items[0].plugin, "client");
    assert_eq!(items[1].item.id, "q1");
    // Both upstream failure and malformed payload failure are reported without failing the merge.
    assert_eq!(failures.len(), 2);
}

/// Each case's answers by plugin, in order, and the rows they come to: what
/// a row says of a field, it is; and none is listed twice.
#[test]
fn a_download_several_plugins_list_is_one_row_and_two_that_may_not_be_are_two() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("queue_cases.json")).unwrap();
    for c in cases {
        let answers = c["answers"].as_object().unwrap().iter();
        let answers =
            answers.map(|(plugin, items)| BrokerAnswer { plugin: plugin.clone(), payload: json!({ "items": items }) });
        let (items, _) = merge_queue(BrokerResponse { answers: answers.collect(), failures: vec![] }, None);
        let mut got: Vec<Value> = items.iter().map(|i| json!(i)).collect();
        for want in c["rows"].as_array().unwrap() {
            let is = |row: &Value| want.as_object().unwrap().iter().all(|(field, v)| row[field] == *v);
            let at = got.iter().position(is).unwrap_or_else(|| panic!("{}: no {want} in {got:#?}", c["case"]));
            got.remove(at);
        }
        assert!(got.is_empty(), "{}: also {got:#?}", c["case"]);
    }
}

#[test]
fn merges_history_newest_first_with_filters() {
    let now = Utc::now();
    let older = now - Duration::hours(3);
    let resp = BrokerResponse {
        answers: vec![
            BrokerAnswer {
                plugin: "films".into(),
                payload: json!({
                    "items": [
                        { "id": "h1", "title": "Old Film", "media_type": "movie", "event_type": "grabbed", "at": older.to_rfc3339() },
                        { "id": "h2", "title": "New Film", "media_type": "movie", "event_type": "imported", "at": now.to_rfc3339(), "quality": "1080p" }
                    ]
                }),
            },
            BrokerAnswer {
                plugin: "shows".into(),
                payload: json!({
                    "items": [
                        { "id": "h3", "title": "Episode 1", "media_type": "series", "event_type": "failed", "at": (now - Duration::minutes(30)).to_rfc3339() }
                    ]
                }),
            },
        ],
        failures: vec![],
    };

    let (all, _) = merge_history(resp.clone(), None, None, None, Some(10));
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].item.id, "h2");
    assert_eq!(all[1].item.id, "h3");
    assert_eq!(all[2].item.id, "h1");

    let (only_failed, _) = merge_history(resp.clone(), Some("failed"), None, None, None);
    assert_eq!(only_failed.len(), 1);
    assert_eq!(only_failed[0].plugin, "shows");

    let (only_films, _) = merge_history(resp, None, Some("films"), None, Some(1));
    assert_eq!(only_films.len(), 1);
    assert_eq!(only_films[0].item.id, "h2");
}

#[test]
fn merges_discover_lists_and_deduplicates_by_external_ids() {
    let resp = BrokerResponse {
        answers: vec![
            BrokerAnswer {
                plugin: "asks".into(),
                payload: json!({
                    "lists": [{
                        "id": "trending",
                        "label": "Trending",
                        "items": [{
                            "id": "s-1",
                            "media_type": "movie",
                            "title": "Dune",
                            "year": 2021,
                            "external_ids": { "tmdb": "438631" },
                            "in_library": false
                        }]
                    }]
                }),
            },
            BrokerAnswer {
                plugin: "films".into(),
                payload: json!({
                    "lists": [{
                        "id": "trending",
                        "label": "Trending",
                        "items": [{
                            "id": "r-438631",
                            "media_type": "movie",
                            "title": "Dune",
                            "overview": "Desert planet.",
                            "external_ids": { "tmdb": "438631", "imdb": "tt1160419" },
                            "in_library": true
                        }]
                    }]
                }),
            },
        ],
        failures: vec![Failure::new("player", "unreachable")],
    };

    let (lists, failures) = merge_discover(resp, Some("trending"), None, None);
    assert_eq!(failures.len(), 1);
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].items.len(), 1);
    let merged = &lists[0].items[0];
    assert_eq!(merged.sources, vec!["asks", "films"]);
    assert!(merged.item.in_library);
    assert_eq!(merged.item.overview.as_deref(), Some("Desert planet."));
    assert_eq!(merged.item.external_ids.get("imdb").map(String::as_str), Some("tt1160419"));
}

#[test]
fn discover_lists_merge_by_list_type_and_title_filling_what_each_lacks() {
    let answer = |plugin: &str, payload: Value| BrokerAnswer { plugin: plugin.into(), payload };
    let resp = BrokerResponse {
        answers: vec![
            answer(
                "asks",
                json!({ "lists": [
                    { "id": "Popular", "label": "Popular", "items": [
                        { "id": "a1", "media_type": "movie", "title": "Dune" },
                        { "id": "a2", "media_type": "series", "title": "Dune: Prophecy", "external_ids": { "tvdb": "1" } },
                        { "id": "a3", "media_type": "book", "title": "Dune", "external_ids": { "isbn": "9" } },
                    ]},
                    { "id": "upcoming", "label": "Upcoming", "items": [
                        { "id": "a4", "media_type": "movie", "title": "Arrival" },
                    ]},
                ]}),
            ),
            answer(
                "asks",
                // The same plugin's same id again: one title, its gaps filled.
                json!({ "lists": [{ "id": "popular", "label": "Popular!", "items": [
                    { "id": "a1", "media_type": "movie", "title": "Dune", "year": 2021, "image": "i.jpg",
                      "subtitle": "Part One", "link": "https://x.example", "in_library": true },
                ]}]}),
            ),
            answer(
                "films",
                json!({ "lists": [{ "id": "POPULAR", "label": "Popular", "items": [
                    // A shared id of another type is another title.
                    { "id": "f1", "media_type": "movie", "title": "Prophecy", "external_ids": { "tvdb": " 1 " } },
                    { "id": "f2", "media_type": "series", "title": "Dune: Prophecy", "year": 2024,
                      "external_ids": { "tvdb": "1 ", "imdb": "tt2" } },
                ]}]}),
            ),
            answer("broken", json!({ "lists": "not a list" })),
        ],
        failures: vec![],
    };

    let (lists, failures) = merge_discover(resp.clone(), None, None, None);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].error.starts_with("invalid discover payload"), "{failures:?}");
    let ids: Vec<&str> = lists.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["popular", "upcoming"]);
    assert_eq!(lists[0].label, "Popular", "the first label stands");
    let popular: Vec<(&str, Vec<&str>)> =
        lists[0].items.iter().map(|i| (i.item.id.as_str(), i.sources.iter().map(String::as_str).collect())).collect();
    assert_eq!(
        popular,
        [("a1", vec!["asks"]), ("a2", vec!["asks", "films"]), ("a3", vec!["asks"]), ("f1", vec!["films"])]
    );
    let dune = &lists[0].items[0].item;
    assert_eq!((dune.year, dune.image.as_deref(), dune.in_library), (Some(2021), Some("i.jpg"), true));
    assert_eq!((dune.subtitle.as_deref(), dune.link.as_deref()), (Some("Part One"), Some("https://x.example")));
    let prophecy = &lists[0].items[1].item;
    assert_eq!(prophecy.year, Some(2024));
    assert_eq!(prophecy.external_ids.get("imdb").map(String::as_str), Some("tt2"));
    assert_eq!(prophecy.external_ids.get("tvdb").map(String::as_str), Some("1"), "what it had stands");

    // Filtered by list and media type, and cut to a limit.
    let (only, _) = merge_discover(resp.clone(), Some("UPCOMING"), None, None);
    assert_eq!(only.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["upcoming"]);
    let (series, _) = merge_discover(resp.clone(), None, Some("series"), None);
    assert_eq!(series[0].items.iter().map(|i| i.item.id.as_str()).collect::<Vec<_>>(), ["a2"]);
    assert!(series[1].items.is_empty());
    let (cut, _) = merge_discover(resp, None, None, Some(2));
    assert_eq!(cut[0].items.len(), 2);
}

#[test]
fn a_list_a_plugin_answers_without_is_a_failure_beside_the_lists() {
    let resp = BrokerResponse {
        answers: vec![BrokerAnswer {
            plugin: "asks".into(),
            payload: json!({
                "lists": [{ "id": "popular", "label": "Popular", "items": [
                    { "id": "a1", "media_type": "movie", "title": "Dune" },
                ]}],
                "failures": ["trending: timed out"],
            }),
        }],
        failures: vec![],
    };
    let (lists, failures) = merge_discover(resp, None, None, None);
    assert_eq!(lists.len(), 1);
    assert_eq!(failures, [Failure::new("asks", "trending: timed out")]);
}

#[test]
fn evaluates_retention_rules_and_validation() {
    let now = Utc::now();
    let rules = vec![
        RetentionRule {
            id: "old-watched".into(),
            name: "Watched > 30d & >= 10 GiB".into(),
            enabled: true,
            media_type: Some("movie".into()),
            min_days_since_watched: Some(30),
            require_watched: true,
            min_size_gb: Some(10.0),
            dry_run: true,
        },
        RetentionRule {
            id: "disabled".into(),
            name: "Disabled rule".into(),
            enabled: false,
            media_type: None,
            min_days_since_watched: Some(1),
            require_watched: false,
            min_size_gb: None,
            dry_run: false,
        },
    ];
    for r in &rules {
        assert!(r.validate().is_ok());
    }

    let watched = vec![
        (
            "player".into(),
            ProgressItem {
                item_id: "m1".into(),
                media_type: "movie".into(),
                title: "Big Watched Movie".into(),
                finished: true,
                position: None,
                count: 2,
                last_at: Some(now - Duration::days(45)),
                size_bytes: Some(15 * 1_073_741_824),
                external_ids: BTreeMap::new(),
                ..Default::default()
            },
        ),
        (
            "player".into(),
            ProgressItem {
                item_id: "m2".into(),
                media_type: "movie".into(),
                title: "Recent Small Movie".into(),
                finished: true,
                position: None,
                count: 1,
                last_at: Some(now - Duration::days(5)),
                size_bytes: Some(2 * 1_073_741_824),
                external_ids: BTreeMap::new(),
                ..Default::default()
            },
        ),
    ];

    let candidates = evaluate_retention(&rules, &watched, now);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].item_id, "m1");
    assert!(candidates[0].dry_run);
    assert_eq!(candidates[0].reasons.len(), 3);
}

#[derive(Default)]
struct MockBrokerState {
    docs: Mutex<BTreeMap<(String, String), (i64, Value)>>,
    watched_items: Mutex<Vec<Value>>,
    removed_calls: Mutex<Vec<Value>>,
}

async fn spawn_mock_broker(state: Arc<MockBrokerState>) -> String {
    let app = Router::new()
        .route("/api/v1/register", post(|| async { Json(json!({ "key": "k", "settings_version": 0 })) }))
        .route(
            "/api/v1/store/{scope}/{collection}/{key}",
            get(
                |State(st): State<Arc<MockBrokerState>>,
                 Path((_scope, collection, key)): Path<(String, String, String)>| async move {
                    let map = st.docs.lock().unwrap();
                    match map.get(&(collection, key.clone())) {
                        Some((v, val)) => {
                            Json(json!({ "key": key, "value": val, "version": v, "updated_at": Utc::now() }))
                                .into_response()
                        }
                        None => StatusCode::NOT_FOUND.into_response(),
                    }
                },
            ),
        )
        .route(
            "/api/v1/broker/call",
            post(|State(st): State<Arc<MockBrokerState>>, Json(req): Json<BrokerRequest>| async move {
                match req.capability.as_str() {
                    "progress" => {
                        let items = st.watched_items.lock().unwrap().clone();
                        Json(json!({
                            "answers": [{ "plugin": "player", "payload": { "items": items } }],
                            "failures": []
                        }))
                        .into_response()
                    }
                    "media.remove" => {
                        st.removed_calls.lock().unwrap().push(req.payload.clone());
                        Json(json!({
                            "answers": [{ "plugin": "films", "payload": { "ok": true } }],
                            "failures": []
                        }))
                        .into_response()
                    }
                    _ => Json(json!({ "answers": [], "failures": [] })).into_response(),
                }
            }),
        )
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn retention_job_respects_dry_run_and_executes_live_remove() {
    let state = Arc::new(MockBrokerState::default());
    let now = Utc::now();
    *state.watched_items.lock().unwrap() = vec![
        json!({
            "item_id": "dry-1",
            "media_type": "movie",
            "title": "Keep Me (Dry Run)",
            "finished": true,
            "count": 1,
            "last_at": (now - Duration::days(60)).to_rfc3339(),
            "size_bytes": 12_000_000_000u64
        }),
        json!({
            "item_id": "live-2",
            "media_type": "series",
            "title": "Delete Me (Live)",
            "finished": true,
            "count": 3,
            "last_at": (now - Duration::days(90)).to_rfc3339(),
            "size_bytes": 25_000_000_000u64
        }),
    ];
    state.docs.lock().unwrap().insert(
        ("retention-rules".into(), "rules".into()),
        (
            1,
            json!([
                {
                    "id": "r-dry",
                    "name": "Dry-run movies",
                    "enabled": true,
                    "media_type": "movie",
                    "min_days_since_watched": 30,
                    "require_watched": true,
                    "dry_run": true
                },
                {
                    "id": "r-live",
                    "name": "Live series cleanup",
                    "enabled": true,
                    "media_type": "series",
                    "min_days_since_watched": 60,
                    "require_watched": true,
                    "dry_run": false
                }
            ]),
        ),
    );

    let base = spawn_mock_broker(state.clone()).await;
    let host = Host::new(&base, "http://127.0.0.1:9999", None);
    let outcome = Activity::default().run_retention_at(&host, now).await.unwrap();
    assert!(outcome.ok);
    assert!(outcome.message.contains("1 dry-run, 1 removed, 0 failed"), "got: {}", outcome.message);

    let removed = state.removed_calls.lock().unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0]["item_id"], "live-2");
    assert_eq!(removed[0]["media_type"], "series");
    assert_eq!(removed[0]["delete_files"], true);
}

#[test]
fn a_discovered_image_reference_is_activitys_own_relayed_from_the_plugin_that_gave_it() {
    let list = |id: &str, image: &str| {
        json!({ "lists": [{ "id": "new", "label": "New", "items": [{
            "id": id, "media_type": "movie", "title": "Dune", "external_ids": { "tmdb": "1" }, "image": image
        }] }] })
    };
    let resp = BrokerResponse {
        answers: vec![
            BrokerAnswer {
                plugin: "asks".into(),
                payload: json!({ "lists": [{ "id": "new", "label": "New", "items": [{
                "id": "a", "media_type": "movie", "title": "Dune", "external_ids": { "tmdb": "1" } }] }] }),
            },
            BrokerAnswer { plugin: "films".into(), payload: list("f", "plugin-image:cover/1.jpg") },
            BrokerAnswer { plugin: "shows".into(), payload: list("s", "https://img.example/2.jpg") },
        ],
        failures: vec![],
    };
    let (lists, _) = merge_discover(resp, None, None, None);
    // The first copy with an image wins, relayed as activity's own from the plugin that gave it.
    assert_eq!(
        lists[0].items[0].item.image.as_deref(),
        Some("/api/v1/plugins/activity/images/relay/discover/movie/films/cover/1.jpg")
    );
}

#[test]
fn discover_normalizes_list_variants_and_interleaves_media_types() {
    let resp = BrokerResponse {
        answers: vec![
            BrokerAnswer {
                plugin: "films".into(),
                payload: json!({ "lists": [
                    { "id": "trending_movies", "label": "Trending movies", "items": [
                        { "id": "m1", "media_type": "movie", "title": "Movie 1" },
                        { "id": "m2", "media_type": "movie", "title": "Movie 2" },
                    ]},
                    { "id": "recently_added", "label": "Recently added", "items": [
                        { "id": "m3", "media_type": "movie", "title": "Movie 3" },
                    ]},
                ]}),
            },
            BrokerAnswer {
                plugin: "games".into(),
                payload: json!({ "lists": [
                    { "id": "trending-games", "label": "Trending games", "items": [
                        { "id": "g1", "media_type": "game", "title": "Game 1" },
                        { "id": "g2", "media_type": "game", "title": "Game 2" },
                    ]},
                ]}),
            },
            BrokerAnswer {
                plugin: "books".into(),
                payload: json!({ "lists": [
                    { "id": "trending", "label": "Trending books", "items": [
                        { "id": "b1", "media_type": "book", "title": "Book 1" },
                    ]},
                    { "id": "recent-audiobooks", "label": "Recent audiobooks", "items": [
                        { "id": "a1", "media_type": "audiobook", "title": "Audio 1" },
                    ]},
                ]}),
            },
        ],
        failures: vec![],
    };

    let (lists, failures) = merge_discover(resp, None, None, None);
    assert!(failures.is_empty());
    let summary: Vec<(&str, &str)> = lists.iter().map(|l| (l.id.as_str(), l.label.as_str())).collect();
    assert_eq!(summary, [("trending", "Trending"), ("recent", "Recently added")]);

    // Items in Trending are interleaved across media types (movie, game, book, movie, game).
    let trending_ids: Vec<&str> = lists[0].items.iter().map(|i| i.item.id.as_str()).collect();
    assert_eq!(trending_ids, ["m1", "g1", "b1", "m2", "g2"]);

    // Recent also merges `recently_added` and `recent-audiobooks` and interleaves them.
    let recent_ids: Vec<&str> = lists[1].items.iter().map(|i| i.item.id.as_str()).collect();
    assert_eq!(recent_ids, ["m3", "a1"]);
}
