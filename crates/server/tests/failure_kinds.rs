//! Why a plugin failed, through a real server: a plugin's own kind
//! (refused, limited, timed out) passed on as it said it, the server's
//! timeout said as timed out, in the merged views and the broker alike.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::time::Duration;

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    BrokerRequest, CalendarEntry, CalendarQuery, FailureKind, Item, LibraryQuery, Manifest, MediaType,
    NeededCapability, OfferedCapability, SearchQuery, SearchResult, Why,
    runtime::{self, Plugin, PluginError},
    service,
};
use palantarr_server::{api::AppState, registry::Registry};
use serde_json::{Value, json};

/// How long a view waits at most, here.
const DEADLINE: Duration = Duration::from_secs(4);

/// When the limited plugin's upstream said to ask again.
fn retry_after() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2098, 1, 1, 0, 0, 0).unwrap()
}

/// A plugin whose upstream fails every call as `id` says: `refused`,
/// `limited`, `slow` (its upstream timed out), `down` (no kind), or
/// `hanging` (it answers nothing within the deadline).
struct Failing(&'static str);

impl Failing {
    async fn fail<T>(&self) -> Result<T, PluginError> {
        Err(match self.0 {
            "refused" => PluginError::refused("Shelf returned HTTP 401"),
            "limited" => PluginError::limited("Shelf returned HTTP 429", Some(retry_after())),
            "slow" => PluginError::timed_out("Shelf /items failed: no answer in 12s"),
            "hanging" => {
                tokio::time::sleep(DEADLINE * 3).await;
                PluginError::Upstream("too late".into())
            }
            _ => PluginError::Upstream("Shelf returned HTTP 500".into()),
        })
    }
}

#[async_trait]
impl Plugin for Failing {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.0.into(),
            name: self.0.into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::CALENDAR),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new("thing.lookup"),
            ],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.fail().await
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.fail().await
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.fail().await
    }

    async fn handle_capability(&self, _: &str, _: Value) -> Result<Value, PluginError> {
        self.fail().await
    }
}

/// A plugin asking for `thing.lookup` through the broker.
struct Asker;

#[async_trait]
impl Plugin for Asker {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "asker".into(),
            name: "Asker".into(),
            version: "0".into(),
            needs: vec![NeededCapability::new("thing.lookup")],
            ..Default::default()
        }
    }
}

const KINDS: [(&str, FailureKind); 5] = [
    ("refused", FailureKind::Refused),
    ("limited", FailureKind::Limited),
    ("slow", FailureKind::TimedOut),
    ("down", FailureKind::Unanswered),
    ("hanging", FailureKind::TimedOut),
];

/// What a merged view's `failures` say of each plugin: its kind and
/// when it may be asked again.
fn said(view: &Value) -> Vec<(String, Why)> {
    let mut said: Vec<(String, Why)> = view["failures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["plugin"].as_str().unwrap().to_owned(), serde_json::from_value(f.clone()).unwrap()))
        .collect();
    said.sort_by(|a, b| a.0.cmp(&b.0));
    said
}

fn expected() -> Vec<(String, Why)> {
    let mut expected: Vec<(String, Why)> = KINDS
        .iter()
        .map(|(id, kind)| {
            let why = match kind {
                FailureKind::Limited => Why::limited(Some(retry_after())),
                kind => Why::of(*kind),
            };
            ((*id).to_owned(), why)
        })
        .collect();
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    expected
}

async fn server() -> common::Server {
    let state = AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false)
        .with_view_deadline(DEADLINE);
    let s = common::Server::serve(state).await;
    for (id, _) in KINDS {
        assert!(s.register(Failing(id), None).await.status().is_success(), "{id}");
    }
    s
}

#[tokio::test]
async fn each_merged_view_says_why_each_plugin_failed_and_again_while_it_fails() {
    let s = server().await;
    for view in ["calendar?start=2026-12-01&end=2026-12-31", "library/page", "search?q=thing"] {
        let get = || async { reqwest::get(format!("{}/api/v1/{view}", s.ui)).await.unwrap().json::<Value>().await };
        let first = get().await.unwrap();
        assert_eq!(said(&first), expected(), "{view}: {first}");
        // Answered from the failure while it fails: said the same.
        let again = get().await.unwrap();
        assert_eq!(said(&again), expected(), "{view}, again: {again}");
        assert!(
            again["failures"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["error"].as_str().unwrap().contains("failing since")),
            "{view}: {again}"
        );
    }
}

#[tokio::test]
async fn a_brokered_call_passes_each_providers_kind_on() {
    let s = server().await;
    let bound = runtime::bind().await.unwrap();
    let asker = bound.serve(Asker, &s.plugins, None);
    asker.host.register().await.unwrap();
    s.approve("asker", "thing.lookup").await;
    let got = asker.host.call_capability(&BrokerRequest::new("thing.lookup").payload(json!({}))).await.unwrap();
    assert!(got.answers.is_empty(), "{got:?}");
    let mut said: Vec<(String, Why)> = got.failures.into_iter().map(|f| (f.plugin, f.why)).collect();
    said.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(said, expected());
}
