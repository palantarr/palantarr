//! What the shelves cost with a large library: the Continue shelf is on
//! Home, so what each view of it asks a plugin, and what that answers,
//! goes by what its user took up, not by what the plugin has.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    Item, LibraryQuery, Manifest, MediaType, OfferedCapability, Progress, ProgressItem, ProgressQuery,
    runtime::{Plugin, PluginError},
    service,
};
use palantarr_server::{api::AppState, media::CACHE_TTL};
use serde_json::{Value, json};

/// What the plugin has, and how many of those were taken up.
const TITLES: usize = 20_000;
const TAKEN_UP: usize = 5;

/// What was asked of a plugin's `progress`, and how many bytes it answered.
#[derive(Clone, Default)]
struct Asked {
    queries: Arc<Mutex<Vec<Value>>>,
    bytes: Arc<AtomicUsize>,
    once: Arc<tokio::sync::Notify>,
}

impl Asked {
    fn calls(&self) -> usize {
        self.queries.lock().unwrap().len()
    }
}

/// `titles` things, the first few taken up by its account; `heeds` what
/// it's asked for, or answers everything whatever that is.
struct Shelf {
    titles: usize,
    heeds: bool,
    asked: Asked,
    /// Answers its library once its `progress` has been asked for.
    waits: bool,
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("thing", "Things"), MediaType::new("other", "Others")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::PROGRESS)],
            ..Manifest::new("shelf", "Shelf", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if self.waits {
            self.asked.once.notified().await;
        }
        let item = |i: usize| Item {
            id: i.to_string(),
            media_type: "thing".into(),
            title: format!("Thing {i:05}"),
            ..Default::default()
        };
        Ok((0..self.titles).map(item).collect())
    }

    async fn handle_capability(&self, _: &str, payload: Value) -> Result<Value, PluginError> {
        self.asked.queries.lock().unwrap().push(payload.clone());
        self.asked.once.notify_one();
        let place = |i: usize| ProgressItem {
            item_id: i.to_string(),
            media_type: "thing".into(),
            title: format!("Thing {i:05}"),
            position: (i < TAKEN_UP).then_some(0.5),
            last_at: (i < TAKEN_UP).then(|| Utc.with_ymd_and_hms(2026, 12, 1 + i as u32, 9, 0, 0).unwrap()),
            size_bytes: Some(40_000),
            ..Default::default()
        };
        let all = Progress { items: (0..self.titles).map(place).collect() };
        let query = ProgressQuery::from_payload(payload).map_err(PluginError::BadRequest)?;
        let answer = serde_json::to_value(if self.heeds { all.only(&query) } else { all }).unwrap();
        self.asked.bytes.fetch_add(answer.to_string().len(), Ordering::SeqCst);
        Ok(answer)
    }
}

/// A server without login, `shelf` on it, and its state.
async fn stack(titles: usize, heeds: bool) -> (AppState, common::Server, Asked) {
    let shelf = Shelf { titles, heeds, waits: false, asked: Asked::default() };
    served(shelf).await
}

async fn served(shelf: Shelf) -> (AppState, common::Server, Asked) {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    );
    let s = common::Server::serve(state.clone()).await;
    let asked = shelf.asked.clone();
    assert!(s.register(shelf, None).await.status().is_success());
    (state, s, asked)
}

async fn shelf(s: &common::Server, query: &str) -> Value {
    let page: Value =
        reqwest::get(format!("{}/api/v1/library/page?{query}", s.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(page["failures"], json!([]));
    page
}

#[tokio::test]
async fn what_the_continue_shelf_reads_goes_by_what_was_taken_up_not_by_the_library() {
    let mut read = vec![];
    for titles in [100, TITLES] {
        let (_, s, asked) = stack(titles, true).await;
        let page = shelf(&s, "shelf=in_progress&limit=12").await;
        assert_eq!((page["total"].as_u64(), &page["rows"][0]["id"]), (Some(TAKEN_UP as u64), &json!("4")));
        read.push(asked.bytes.load(Ordering::SeqCst));
        eprintln!("{titles} titles, {TAKEN_UP} taken up: {} calls, {} bytes", asked.calls(), read[read.len() - 1]);
    }
    assert_eq!(read[0], read[1], "as many bytes, whatever the library's size");
}

#[tokio::test]
async fn home_and_a_shelfs_pages_ask_a_plugin_once_until_its_answer_is_old() {
    let (state, s, asked) = stack(100, true).await;
    // Home's shelves, of one media type or all, at once; then the shelf, page by page.
    let home = ["shelf=in_progress", "shelf=in_progress&media_types=thing", "shelf=finished", "shelf=in_progress"];
    let pages = futures::future::join_all(home.map(|q| shelf(&s, q))).await;
    assert_eq!(pages.iter().map(|p| p["total"].as_u64().unwrap()).collect::<Vec<_>>(), [5, 5, 0, 5]);
    for offset in 0..3 {
        shelf(&s, &format!("shelf=in_progress&limit=2&offset={offset}")).await;
    }
    assert_eq!(asked.calls(), 1, "{:?}", asked.queries.lock().unwrap());

    // A place saved here is on it at once, the plugin's answer as it was.
    let url = format!("{}/api/v1/progress/shelf/thing/50", s.ui);
    let place = json!({ "finished": false, "position": 0.3, "cursor": "c" });
    assert!(reqwest::Client::new().put(url).json(&place).send().await.unwrap().status().is_success());
    let page = shelf(&s, "shelf=in_progress").await;
    assert_eq!((&page["total"], &page["rows"][0]["id"]), (&json!(6), &json!("50")));
    assert_eq!(asked.calls(), 1);

    state.clock().advance(CACHE_TTL);
    shelf(&s, "shelf=in_progress").await;
    assert_eq!(asked.calls(), 2, "read again once it's old");
    state.media_cache.invalidate("shelf");
    shelf(&s, "shelf=in_progress").await;
    assert_eq!(asked.calls(), 3, "and once the plugin has changed");
}

/// A viewer opens as soon as the slowest answers, not after each in turn.
#[tokio::test]
async fn opening_a_title_asks_for_its_place_and_its_other_copies_at_once() {
    let (_, s, asked) = served(Shelf { titles: 10, heeds: true, waits: true, asked: Asked::default() }).await;
    let at = |id: &str| format!("{}/api/v1/progress/shelf/thing/{id}", s.ui);
    // A place in another title: whether that's a copy of this one is the library's to say.
    let place = json!({ "finished": false, "position": 0.3, "cursor": "c", "external_ids": { "ref": "7" } });
    assert!(reqwest::Client::new().put(at("9")).json(&place).send().await.unwrap().status().is_success());
    let logs = palantarr_sdk::testing::Logs::capture();
    let opened: Value = reqwest::get(at("1")).await.unwrap().json().await.unwrap();
    assert_eq!((&opened["items"][0]["position"], &opened["failures"]), (&json!(0.5), &json!([])), "{opened}");
    assert!(!logs.text().contains("isn't known"), "{}", logs.text());
    let queries = asked.queries.lock().unwrap().clone();
    assert_eq!(queries, [json!({ "media_type": "thing", "items": ["1"] })], "of the one title");
}

#[tokio::test]
async fn a_plugin_answering_more_than_was_asked_is_shown_right() {
    let (_, s, _) = stack(100, false).await;
    assert_eq!(shelf(&s, "shelf=in_progress").await["total"], TAKEN_UP);
    assert_eq!(shelf(&s, "shelf=finished").await["total"], 0);
}
