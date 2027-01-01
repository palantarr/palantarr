#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A title whose search came to nothing while an indexer failed or was
//! held is searched again when that indexer is asked again, a few times
//! at most, not at the next scheduled search.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use palantarr_manager::Collection;
use palantarr_manager::indexers::Standing;
use palantarr_manager::retry::{self, Retry, TRIES};
use palantarr_sdk::{Failure, testing::FakeServer};

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-13T12:00:00Z").unwrap().with_timezone(&Utc) + Duration::minutes(minutes)
}

fn failed(plugin: &str) -> Failure {
    Failure::new(plugin, "the call's deadline passed")
}

/// Indexers `ids`, each failed at `now` as many times in a row as it's
/// listed.
fn standings(ids: &[&str], now: DateTime<Utc>) -> BTreeMap<String, Standing> {
    let mut all = BTreeMap::new();
    for id in ids {
        all.entry((*id).to_owned()).or_insert_with(|| Standing::new(*id)).failed(now, "the call's deadline passed");
    }
    all
}

#[test]
fn an_indexer_is_asked_again_when_its_back_off_ends_or_its_hour_is_up() {
    let mut idx = Standing::new("idx");
    assert_eq!(idx.asked_again(at(0)), None, "not held");
    idx.failed(at(0), "HTTP 503");
    assert_eq!(idx.asked_again(at(1)), Some(at(5)));
    assert_eq!(idx.asked_again(at(5)), None, "its back-off is over");
    let mut busy = Standing::new("busy");
    for _ in 0..palantarr_manager::indexers::SEARCHES_PER_HOUR {
        busy.answered(at(10));
    }
    assert_eq!(busy.asked_again(at(30)), Some(at(70)), "the next hour");
}

#[test]
fn a_search_left_with_nothing_is_tried_again_when_its_first_failed_indexer_is_asked_again() {
    // `slow` failed twice in a row (held ten minutes), `down` once (five).
    let held = standings(&["slow", "slow", "down"], at(0));
    let first = Retry::after(None, "saga-13", &[failed("slow"), failed("down")], &held, at(0));
    assert_eq!(first, Retry { id: "saga-13".into(), tries: 1, at: Some(at(5)) });
    assert!(!first.due(at(4)) && first.due(at(5)));
    let unknown = Retry::after(None, "saga-13", &[failed("unheard")], &held, at(0));
    assert_eq!(unknown.at, Some(at(0)), "an indexer not held is asked again now");
}

#[test]
fn a_title_is_tried_again_a_few_times_at_most_each_later_as_the_back_off_grows() {
    let mut idx = Standing::new("slow");
    let (mut kept, mut now, mut waits) = (None, at(0), vec![]);
    for _ in 0..=TRIES {
        idx.failed(now, "the call's deadline passed");
        let held = BTreeMap::from([("slow".to_owned(), idx.clone())]);
        let retry = Retry::after(kept, "saga-13", &[failed("slow")], &held, now);
        if let Some(again) = retry.at {
            waits.push((again - now).num_minutes());
            now = again;
        }
        kept = Some(retry);
    }
    assert_eq!(waits, [5, 10, 20, 40], "each when the indexer is asked again");
    let given_up = kept.unwrap();
    assert_eq!((given_up.tries, given_up.at), (TRIES + 1, None), "left to the scheduled search");
    assert!(!given_up.due(at(24 * 60)));
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Comic {
    id: String,
}

impl palantarr_manager::Keyed for Comic {
    const COLLECTION: &'static str = "comics";
    fn key(&self) -> &str {
        &self.id
    }
}

fn comic(id: &str) -> Comic {
    Comic { id: id.into() }
}

#[tokio::test]
async fn a_retry_is_kept_until_a_search_comes_to_something_and_only_a_wanted_title_is_searched_again() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let standing = Collection::<Standing>::default();
            let mut slow = Standing::new("slow");
            slow.failed(at(0), "the call's deadline passed");
            standing.put(&slow).await.unwrap();
            for id in ["a", "b"] {
                retry::searched(id, &[failed("slow")], None, at(0)).await;
            }
            let retries = Collection::<Retry>::default();
            assert_eq!(retries.get("a").await.unwrap(), Some(Retry { id: "a".into(), tries: 1, at: Some(at(5)) }));

            let wanted = || async { Ok(vec![comic("a"), comic("c")]) };
            assert!(retry::due(at(4), wanted).await.unwrap().is_empty(), "not yet");
            assert_eq!(retry::due(at(5), wanted).await.unwrap(), [comic("a")]);
            assert_eq!(retries.get("b").await.unwrap(), None, "b isn't wanted any more: forgotten");

            retry::searched("a", &[], None, at(5)).await;
            assert_eq!(retries.get("a").await.unwrap(), None, "searched, and it came to something");

            // A release of its is blocked only until then.
            retry::searched("a", &[], Some(at(20)), at(5)).await;
            assert!(retry::due(at(19), wanted).await.unwrap().is_empty(), "not yet");
            assert_eq!(retry::due(at(20), wanted).await.unwrap(), [comic("a")]);
            retry::searched("a", &[failed("slow")], Some(at(3)), at(0)).await;
            assert_eq!(retries.get("a").await.unwrap().unwrap().at, Some(at(3)), "the sooner of the two");
            retry::searched("a", &[], None, at(5)).await;

            let asked = std::sync::atomic::AtomicBool::new(false);
            let none_due = retry::due(at(60), || async {
                asked.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(Vec::<Comic>::new())
            });
            assert!(none_due.await.unwrap().is_empty());
            assert!(!asked.into_inner(), "with none due, the titles aren't read");
        })
        .await;
}

#[tokio::test]
async fn a_retry_that_cant_be_kept_is_said_and_doesnt_fail_the_search() {
    let server = FakeServer::start().await;
    let logs = palantarr_sdk::testing::Logs::capture();
    server
        .within(async {
            server.fail_store(Some("disk full"));
            retry::searched("a", &[failed("slow")], None, at(0)).await;
            assert!(retry::due(at(5), || async { Ok(vec![comic("a")]) }).await.is_err(), "said by the job");
        })
        .await;
    let logged = logs.text();
    assert!(logged.lines().any(|l| l.contains("WARN") && l.contains("disk full")), "{logged}");
}
