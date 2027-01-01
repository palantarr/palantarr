#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! The indexers a manager searches: one failing is backed off, one asked
//! too often waits, and an RSS sync reads each one's feed back to the
//! newest release it gave the last time.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use palantarr_manager::indexers::{RSS_PAGE, SEARCHES_PER_HOUR, Standing};
use palantarr_sdk::{BrokerRequest, BrokerResponse, Failure, IndexerSearchRequest, testing::FakeServer};
use serde_json::json;

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-08T12:00:00Z").unwrap().with_timezone(&Utc) + Duration::minutes(minutes)
}

#[test]
fn an_indexer_that_fails_is_backed_off_longer_each_time_in_a_row() {
    let mut idx = Standing::new("idx");
    assert_eq!(idx.held(at(0)), None);
    idx.failed(at(0), "HTTP 503");
    assert!(
        idx.held(at(4)).is_some_and(|why| why.starts_with("HTTP 503 (backing off until ")),
        "{:?}",
        idx.held(at(4))
    );
    assert_eq!(idx.held(at(5)), None, "five minutes, the first time");
    idx.failed(at(5), "HTTP 503");
    assert!(idx.held(at(14)).is_some());
    assert_eq!(idx.held(at(15)), None, "doubled the second");
    for _ in 0..30 {
        idx.failed(at(15), "HTTP 503");
    }
    assert!(idx.held(at(15 + 24 * 60 - 1)).is_some());
    assert_eq!(idx.held(at(15 + 24 * 60)), None, "a day at most");
    idx.answered(at(15 + 24 * 60));
    idx.failed(at(15 + 24 * 60), "timed out");
    assert_eq!(idx.held(at(20 + 24 * 60)), None, "an answer starts it over");
}

#[test]
fn an_indexer_asked_its_most_in_an_hour_waits_for_the_next() {
    let mut idx = Standing::new("idx");
    for _ in 0..SEARCHES_PER_HOUR {
        assert_eq!(idx.held(at(10)), None);
        idx.answered(at(10));
    }
    assert!(idx.held(at(30)).is_some_and(|why| why.contains("this hour")));
    assert_eq!(idx.held(at(70)), None, "the hour is up");
}

/// Who each `indexer.search` was asked of (none: every indexer), and what.
type Calls = Arc<Mutex<Vec<(Option<String>, IndexerSearchRequest)>>>;

/// A server whose broker answers `indexer.search` with `answer` (who it's
/// asked of, and the request): what it was asked, in order.
fn indexers(
    server: &FakeServer,
    answer: impl Fn(Option<&str>, &IndexerSearchRequest) -> BrokerResponse + Send + Sync + 'static,
) -> Calls {
    let asked = Arc::new(Mutex::new(vec![]));
    let kept = asked.clone();
    server.answer_broker(move |req: &BrokerRequest| {
        assert_eq!(req.capability, "indexer.search");
        let search: IndexerSearchRequest = serde_json::from_value(req.payload.clone()).unwrap();
        kept.lock().unwrap().push((req.plugin.clone(), search.clone()));
        Ok(answer(req.plugin.as_deref(), &search))
    });
    asked
}

fn answered(plugin: &str, titles: &[String]) -> serde_json::Value {
    let results: Vec<_> = titles.iter().map(|t| json!({ "title": t, "guid": format!("guid-{t}") })).collect();
    json!({ "plugin": plugin, "payload": { "results": results } })
}

#[tokio::test]
async fn an_indexer_backed_off_isnt_asked_the_others_are_by_name_and_it_is_said() {
    let server = FakeServer::start().await;
    let asked = indexers(&server, |_, _| {
        serde_json::from_value(json!({
            "answers": [answered("up", &["Alpha.S01E01-GRP".into()])],
            "failures": [{ "plugin": "down", "error": "HTTP 503" }],
        }))
        .unwrap()
    });
    let host = server.host();
    let search = || palantarr_manager::indexer_search(&host, "series", IndexerSearchRequest::default());
    server
        .within(async {
            let (_, failed) = search().await.unwrap();
            assert_eq!(failed.len(), 1);
            assert!(failed[0].to_string().starts_with("down: HTTP 503 (backing off until "), "{failed:?}");
            let (found, held) = search().await.unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(held, failed, "said the same while it's held, so a repeat is said once");
        })
        .await;
    let whom: Vec<_> = asked.lock().unwrap().iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(whom, [None, Some("up".into())], "all at once, then the one not held");
}

#[tokio::test]
async fn an_indexer_not_set_up_is_said_but_not_backed_off() {
    use palantarr_manager::Collection;
    let server = FakeServer::start().await;
    let set_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ready = set_up.clone();
    let asked = indexers(&server, move |_, _| {
        let answer = match ready.load(std::sync::atomic::Ordering::SeqCst) {
            true => json!({ "answers": [answered("idx", &["Alpha.S01E01-GRP".into()])] }),
            false => json!({ "answers": [], "failures": [Failure::not_set_up("idx", "not configured: URL")] }),
        };
        serde_json::from_value(answer).unwrap()
    });
    let host = server.host();
    let search = || palantarr_manager::indexer_search(&host, "series", IndexerSearchRequest::default());
    server
        .within(async {
            let (_, unset) = search().await.unwrap();
            assert_eq!(unset, [Failure::not_set_up("idx", "not configured: URL")], "said as it is");
            let standing = Collection::<Standing>::default().get("idx").await.unwrap().unwrap();
            assert_eq!((standing.failures, standing.held_until), (0, None));
            let sync = palantarr_manager::rss_sync(&host, "series", vec![()], |(), _| async { Ok(0) }).await.unwrap();
            assert_eq!(sync.failures, [], "no failure of the sync's");
            set_up.store(true, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(search().await.unwrap().0.len(), 1, "asked as soon as it's set up");
        })
        .await;
    assert_eq!(asked.lock().unwrap().len(), 3);
}

/// `n` releases, newest first, numbered from `newest` down.
fn titles(newest: usize, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Release.{}-GRP", newest - i)).collect()
}

#[tokio::test]
async fn an_rss_sync_reads_each_feed_back_to_the_newest_release_it_had() {
    let server = FakeServer::start().await;
    // The indexer's feed, newest first; it grows between syncs.
    let feed = Arc::new(Mutex::new(titles(500, 500)));
    let shown = feed.clone();
    let asked = indexers(&server, move |_, search| {
        let all = shown.lock().unwrap().clone();
        let (offset, limit) = (search.offset.unwrap_or(0), search.limit.unwrap_or(all.len()));
        let page: Vec<String> = all.into_iter().skip(offset).take(limit).collect();
        serde_json::from_value(json!({ "answers": [answered("idx", &page)] })).unwrap()
    });
    let host = server.host();
    let sync = || palantarr_manager::rss_sync(&host, "series", vec![()], |_, feed| async move { Ok(feed.len()) });
    server
        .within(async {
            let first = sync().await.unwrap();
            assert_eq!(first.releases, RSS_PAGE, "the first time, a page");
            *feed.lock().unwrap() = titles(650, 650);
            let second = sync().await.unwrap();
            assert_eq!(second.releases, 150, "the new ones, and no further");
            let third = sync().await.unwrap();
            assert_eq!(third.releases, 0, "nothing new");
        })
        .await;
    let asked = asked.lock().unwrap();
    let pages: Vec<_> = asked.iter().map(|(p, s)| (p.as_deref(), s.offset, s.limit)).collect();
    assert_eq!(
        pages,
        [
            (None, Some(0), Some(RSS_PAGE)),
            (None, Some(0), Some(RSS_PAGE)),
            (Some("idx"), Some(RSS_PAGE), Some(RSS_PAGE)),
            (None, Some(0), Some(RSS_PAGE)),
        ]
    );
}
