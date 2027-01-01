//! Libraries at scale, through a real server: tens of thousands of items
//! across several plugins, measured; and the cache that keeps them cheap to
//! fetch again and keeps a failing plugin's last good library on the page.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use palantarr_sdk::{
    Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    runtime::{Plugin, PluginError},
    service,
    testing::eventually,
};
use palantarr_server::{
    api::AppState,
    media::{CACHE_TTL, STALE_FOR},
};
use serde_json::Value;

/// `n` things, the first half known by a reference every shelf shares; its
/// edition is in each title. Counts its calls, and fails while it's down.
struct Shelf {
    id: String,
    n: usize,
    cache_secs: Option<u32>,
    everyones: bool,
    apart: bool,
    calls: Arc<AtomicUsize>,
    edition: Arc<AtomicUsize>,
    down: Arc<AtomicBool>,
}

impl Shelf {
    fn new(id: &str, n: usize) -> Shelf {
        Shelf {
            id: id.into(),
            n,
            cache_secs: None,
            everyones: false,
            apart: false,
            calls: Default::default(),
            edition: Default::default(),
            down: Default::default(),
        }
    }

    /// Its media type: its own, for one [`Self::apart`].
    fn thing(&self) -> String {
        if self.apart { format!("{}-thing", self.id) } else { "thing".into() }
    }
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        let mut library = OfferedCapability::new(service::LIBRARY);
        if let Some(secs) = self.cache_secs {
            library = library.cache_secs(secs);
        }
        library.everyones = self.everyones;
        Manifest {
            id: self.id.clone(),
            name: self.id.clone(),
            version: "0".into(),
            media_types: vec![MediaType::new(self.thing(), "Things")],
            offers: vec![library],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            return Err(PluginError::Upstream("down".into()));
        }
        let edition = self.edition.load(Ordering::SeqCst);
        Ok((0..self.n)
            .map(|i| Item {
                id: i.to_string(),
                media_type: self.thing(),
                title: format!("{} {i} ({edition})", self.id),
                external_ids: if i < self.n / 2 { [("ref".into(), i.to_string())].into() } else { Default::default() },
                available: i % 3 == 0,
                ..Default::default()
            })
            .collect())
    }
}

/// A server without login (everyone is one user), and its state.
async fn stack() -> (AppState, common::Server) {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    );
    let s = common::Server {
        ui: common::spawn(palantarr_server::api::router(state.clone())).await,
        plugins: common::spawn(palantarr_server::api::plugin_router(state.clone())).await,
    };
    (state, s)
}

/// Where `id` is served, to register it again: a plugin does every
/// [`palantarr_sdk::REGISTER_EVERY_SECS`], or the server forgets it.
fn served_at(state: &AppState, id: &str) -> String {
    state.registry.find(id).unwrap().url.clone()
}

async fn get(url: String) -> Value {
    reqwest::get(url).await.unwrap().json().await.unwrap()
}

async fn timed(url: String) -> (Value, Duration) {
    let started = Instant::now();
    let answer = get(url).await;
    (answer, started.elapsed())
}

fn titles(library: &Value) -> Vec<String> {
    library["rows"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn tens_of_thousands_of_items_across_plugins_merge_and_count() {
    const N: usize = 10_000;
    let (_, s) = stack().await;
    let mut calls = vec![];
    for id in ["a", "b", "c", "d"] {
        let shelf = Shelf::new(id, N);
        calls.push(shelf.calls.clone());
        assert!(s.register(shelf, None).await.status().is_success());
    }
    // The shared half merges into one item each.
    let merged = 4 * N / 2 + N / 2;

    let (summary, cold) = timed(format!("{}/api/v1/library/summary", s.ui)).await;
    assert_eq!(summary["counts"][0]["total"], merged, "{}", summary["failures"]);
    let (page, paged) = timed(format!("{}/api/v1/library/page?limit=50", s.ui)).await;
    assert_eq!((page["total"].as_u64(), page["rows"].as_array().unwrap().len()), (Some(merged as u64), 50));
    eprintln!("{merged} merged from {} items: summary {cold:?} (fetched), page {paged:?}", 4 * N);

    // Fetched once each: the rest came from the cache.
    assert!(calls.iter().all(|c| c.load(Ordering::SeqCst) == 1));
}

#[tokio::test]
async fn a_lapsed_library_is_served_while_it_refreshes() {
    let (state, s) = stack().await;
    let shelf = Shelf::new("a", 3);
    let (calls, edition) = (shelf.calls.clone(), shelf.edition.clone());
    assert!(s.register(shelf, None).await.status().is_success());
    let library = || get(format!("{}/api/v1/library/page", s.ui));
    assert!(titles(&library().await).iter().all(|t| t.ends_with("(0)")));

    edition.store(1, Ordering::SeqCst);
    state.clock().advance(CACHE_TTL + Duration::from_secs(1));
    let lapsed = library().await;
    assert!(titles(&lapsed).iter().all(|t| t.ends_with("(0)")), "served as it was: {lapsed}");
    assert_eq!(lapsed["failures"], serde_json::json!([]), "a lapsed library isn't a failure");

    let refreshed = eventually(|| async { titles(&library().await) }, |t| t.iter().all(|t| t.ends_with("(1)"))).await;
    assert!(refreshed.iter().all(|t| t.ends_with("(1)")), "never refreshed: {refreshed:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 2, "refreshed once");
}

#[tokio::test]
async fn an_unchanged_library_is_answered_not_modified() {
    let (state, s) = stack().await;
    let answers = common::Answers::default();
    let shelf = Shelf::new("a", 3);
    let calls = shelf.calls.clone();
    assert!(s.register_watched(shelf, None, answers.clone()).await.status().is_success());
    let library = || get(format!("{}/api/v1/library/page", s.ui));
    let first = library().await;

    state.clock().advance(CACHE_TTL + Duration::from_secs(1));
    let _ = library().await;
    let refreshed = || answers.lock().unwrap().iter().filter(|(p, _)| p == "/v1/capabilities/library").count() == 2;
    assert!(eventually(|| async { refreshed() }, |held| *held).await, "never refreshed");
    let statuses: Vec<u16> =
        answers.lock().unwrap().iter().filter(|(p, _)| p == "/v1/capabilities/library").map(|(_, s)| *s).collect();
    assert_eq!(statuses, [200, 304]);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "the plugin still looked: what it saved is sending it");
    assert_eq!(library().await, first, "and the server kept what it had");
}

#[tokio::test]
async fn a_failing_plugin_shows_its_last_good_library_marked_stale() {
    let (state, s) = stack().await;
    let shelf = Shelf::new("a", 3);
    let down = shelf.down.clone();
    assert!(s.register(shelf, None).await.status().is_success());
    let url = served_at(&state, "a");
    let library = || get(format!("{}/api/v1/library/page", s.ui));
    let good = titles(&library().await);

    down.store(true, Ordering::SeqCst);
    let logs = palantarr_sdk::testing::Logs::capture();
    state.clock().advance(CACHE_TTL + Duration::from_secs(1));
    let failures = eventually(|| async { library().await["failures"].clone() }, |f| f[0]["stale"] == true).await;
    assert_eq!(failures[0]["stale"], true, "the failure, marked stale: {failures}");
    let logged = logs.text();
    assert!(
        logged.lines().any(|l| l.contains("WARN") && l.contains("plugin=a") && l.contains("down")),
        "the refresh's failure, logged: {logged}"
    );
    let stale = library().await;
    assert_eq!(titles(&stale), good, "its last good library, still on the page");
    assert_eq!(stale["failures"][0]["plugin"], "a");
    assert!(stale["failures"][0]["error"].as_str().unwrap().contains("down"), "{stale}");
    for path in ["library/summary", "library/page"] {
        let other = get(format!("{}/api/v1/{path}", s.ui)).await;
        assert_eq!(other["failures"][0]["stale"], true, "{path}: {other}");
    }

    // Back up: the next refresh clears it.
    down.store(false, Ordering::SeqCst);
    let failures = eventually(|| async { library().await["failures"].clone() }, |f| *f == serde_json::json!([])).await;
    assert_eq!(failures, serde_json::json!([]), "the failure cleared");

    // Gone too long, there's nothing left to show.
    down.store(true, Ordering::SeqCst);
    state.clock().advance(CACHE_TTL + STALE_FOR + Duration::from_secs(1));
    assert!(s.register_url(&url, None).await.status().is_success());
    let gone = library().await;
    assert_eq!(gone["rows"], serde_json::json!([]));
    assert_eq!(gone["failures"][0]["plugin"], "a");
    assert!(gone["failures"][0]["error"].as_str().unwrap().contains("down"), "{gone}");
    assert!(gone["failures"][0].get("stale").is_none(), "nothing stale shown: {gone}");
}

#[tokio::test]
async fn a_plugin_may_declare_its_library_keeps_longer() {
    let (state, s) = stack().await;
    let mut shelf = Shelf::new("a", 3);
    shelf.cache_secs = Some(3600);
    let calls = shelf.calls.clone();
    assert!(s.register(shelf, None).await.status().is_success());
    // One keeping the server's own lifetime: its refresh says one was due.
    let other = Shelf::new("b", 3);
    let others = other.calls.clone();
    assert!(s.register(other, None).await.status().is_success());
    let url = served_at(&state, "a");
    let library = || get(format!("{}/api/v1/library/page", s.ui));
    let _ = library().await;

    state.clock().advance(CACHE_TTL + Duration::from_secs(1));
    let _ = library().await;
    assert_eq!(eventually(|| async { others.load(Ordering::SeqCst) }, |n| *n == 2).await, 2, "the other refreshed");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "still fresh at the server's own lifetime");

    state.clock().advance(Duration::from_secs(3600));
    assert!(s.register_url(&url, None).await.status().is_success());
    let _ = library().await;
    assert_eq!(
        eventually(|| async { calls.load(Ordering::SeqCst) }, |n| *n == 2).await,
        2,
        "a refresh after its own lifetime"
    );
}

#[tokio::test]
async fn a_library_said_to_be_everyones_is_asked_for_once_and_another_for_each_user() {
    let s = common::Server::start(None, true).await;
    let (all, each) = (Shelf { everyones: true, ..Shelf::new("a", 3) }, Shelf::new("b", 3));
    let (alls, eachs) = (all.calls.clone(), each.calls.clone());
    assert!(s.register(all, None).await.status().is_success());
    assert!(s.register(each, None).await.status().is_success());
    for user in ["ada", "bob", "ada"] {
        let page = reqwest::Client::new()
            .get(format!("{}/api/v1/library/page", s.ui))
            .header("X-Auth-Request-Email", format!("{user}@example.com"));
        let page: Value = page.send().await.unwrap().json().await.unwrap();
        // The first of each is the other's too: linked, so one item.
        assert_eq!(page["total"], 5, "{user}: {page}");
    }
    assert_eq!((alls.load(Ordering::SeqCst), eachs.load(Ordering::SeqCst)), (1, 2));
}

#[tokio::test]
async fn past_its_bound_a_library_is_read_again_and_one_too_large_says_so_alone() {
    let (state, _) = stack().await;
    let state = state.with_library_cache(300 << 10);
    let s = common::Server::serve(state.clone()).await;
    // Each fits, not both: about 250 bytes and more a title.
    let mut calls = vec![];
    for id in ["a", "b"] {
        let shelf = Shelf { apart: true, ..Shelf::new(id, 800) };
        calls.push(shelf.calls.clone());
        assert!(s.register(shelf, None).await.status().is_success());
    }
    let calls = || calls.iter().map(|c| c.load(Ordering::SeqCst)).collect::<Vec<_>>();
    let of = |plugin: &str| get(format!("{}/api/v1/library/page?media_types={plugin}-thing", s.ui));
    for (id, asked) in [("a", [1, 0]), ("a", [1, 0]), ("b", [1, 1]), ("a", [2, 1])] {
        let page = of(id).await;
        assert_eq!((&page["total"], &page["failures"]), (&800.into(), &serde_json::json!([])), "{id}");
        assert_eq!(calls(), asked, "{id}");
        assert!(state.media_cache.bytes() <= 300 << 10, "{}", state.media_cache.bytes());
    }

    // One that can't fit fails with why, and the others are shown.
    assert!(s.register(Shelf { apart: true, ..Shelf::new("huge", 5_000) }, None).await.status().is_success());
    assert!(s.register(Shelf { apart: true, ..Shelf::new("small", 5) }, None).await.status().is_success());
    let page = get(format!("{}/api/v1/library/page?media_types=huge-thing,small-thing", s.ui)).await;
    assert_eq!(page["total"], 5, "{}", page["failures"]);
    assert_eq!(page["failures"][0]["plugin"], "huge");
    assert!(page["failures"][0]["error"].as_str().unwrap().contains("doesn't fit"), "{}", page["failures"]);
}
