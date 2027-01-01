//! The merged views scoped to media types, through a real server: they ask
//! only the plugins offering one of them, so a plugin of another type that
//! fails is never asked, and its failure is nowhere on the view.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, CalendarQuery, Item, LibraryQuery, Manifest,
    MediaType, OfferedCapability, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

fn book() -> Item {
    Item {
        id: "1".into(),
        media_type: "book".into(),
        title: "A book".into(),
        external_ids: [("shelfmark".to_owned(), "7".to_owned())].into(),
        ..Default::default()
    }
}

/// Books: a library, search and calendar of them.
struct Books;

#[async_trait]
impl Plugin for Books {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "books".into(),
            name: "Books".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            offers: OfferedCapability::each(&[service::LIBRARY, service::SEARCH, service::CALENDAR]),
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![book()])
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        assert_eq!(q.media_type.as_deref(), Some("book"), "asked for its one type");
        Ok(vec![SearchResult { item: book(), in_library: true }])
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![CalendarEntry {
            id: "1".into(),
            media_type: "book".into(),
            title: "A book".into(),
            label: "Out".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 5, 0, 0, 0).unwrap(),
            ..Default::default()
        }])
    }
}

/// Films, failing at everything it offers (artwork for its own type
/// included, by the books' scheme), counting each call.
#[derive(Clone, Default)]
struct Films {
    calls: Arc<AtomicUsize>,
}

impl Films {
    fn fail<T>(&self) -> Result<T, PluginError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(PluginError::Upstream("away".into()))
    }
}

#[async_trait]
impl Plugin for Films {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "films".into(),
            name: "Films".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: OfferedCapability::each(&[service::LIBRARY, service::SEARCH, service::CALENDAR, service::ARTWORK]),
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["shelfmark".into()],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.fail()
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.fail()
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.fail()
    }

    async fn artwork_resolve(&self, _: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.fail()
    }
}

async fn view(s: &common::Server, path: &str) -> Value {
    reqwest::get(format!("{}/api/v1/{path}", s.ui)).await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn a_view_scoped_to_a_media_type_never_asks_a_plugin_of_another() {
    let s = common::Server::start(None, false).await;
    let films = Films::default();
    let calls = films.calls.clone();
    assert!(s.register(Books, None).await.status().is_success());
    assert!(s.register(films, None).await.status().is_success());

    for (path, shown) in [
        ("library/page?media_types=book", "/rows/0/title"),
        ("search?q=a&media_types=book", "/results/0/title"),
        ("calendar?start=2026-12-01&end=2026-12-31&media_types=book", "/entries/0/title"),
    ] {
        let got = view(&s, path).await;
        assert_eq!(got.pointer(shown), Some(&json!("A book")), "{path}: {got}");
        assert_eq!(got["failures"], json!([]), "{path}: {got}");
        assert_eq!(calls.load(Ordering::SeqCst), 0, "{path}: films asked");
    }

    // Unscoped, every type's plugins are asked, and their failures said.
    let all = view(&s, "library/page").await;
    assert!(calls.load(Ordering::SeqCst) > 0);
    assert!(all["failures"].as_array().unwrap().iter().any(|f| f["plugin"] == "films"), "{all}");
}
