//! A plugin that fails to answer, through a real server: the merged views
//! answer from its failure at once, and ask it again behind until it answers.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use axum::response::IntoResponse as _;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, CalendarQuery, Fill, FillContent, FillContext,
    FillData, Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    runtime::{self, Host, Plugin, PluginError},
    service,
};
use palantarr_server::{api::AppState, media::RETRY_FIRST};
use serde_json::Value;

/// How long a view waits at most, here.
const DEADLINE: Duration = Duration::from_secs(4);

/// A plugin whose upstream, while it's away, never answers: it answers
/// nothing past the view's deadline. Counts its calls.
#[derive(Clone, Default)]
struct Hanging {
    away: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}

impl Hanging {
    async fn answer<T>(&self, answer: T) -> Result<T, PluginError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.away.load(Ordering::SeqCst) {
            tokio::time::sleep(DEADLINE * 3).await;
        }
        Ok(answer)
    }
}

#[async_trait]
impl Plugin for Hanging {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "hanging".into(),
            name: "Hanging".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let item = Item { id: "1".into(), media_type: "thing".into(), title: "A thing".into(), ..Default::default() };
        self.answer(vec![item]).await
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let entry = CalendarEntry {
            id: "1".into(),
            media_type: "thing".into(),
            title: "A thing".into(),
            label: "Out".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 5, 0, 0, 0).unwrap(),
            ..Default::default()
        };
        self.answer(vec![entry]).await
    }
}

/// A library whose items an artwork source may know, by `thingref`.
struct Shelf;

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item {
            id: "1".into(),
            media_type: "thing".into(),
            title: "A thing".into(),
            external_ids: [("thingref".to_owned(), "7".to_owned())].into(),
            ..Default::default()
        }])
    }
}

/// An artwork source for `thingref` that, like [`Hanging`], may not answer.
#[derive(Clone, Default)]
struct HangingArt(Hanging);

#[async_trait]
impl Plugin for HangingArt {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "hanging-art".into(),
            name: "Hanging art".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::ARTWORK)],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["thingref".into()],
            ..Default::default()
        }
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.0.answer(req.items.iter().map(|_| ArtworkMatch::default()).collect()).await
    }
}

/// A home widget's list that, like [`Hanging`], may not answer.
#[derive(Clone, Default)]
struct HangingWidget(Hanging);

#[async_trait]
impl Plugin for HangingWidget {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "hanging-widget".into(),
            name: "Hanging widget".into(),
            version: "0".into(),
            fills: vec![Fill {
                id: "recent".into(),
                slot: "home.widget".into(),
                label: "Recent".into(),
                content: FillContent::List,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    async fn fill(&self, _: &str, _: FillContext) -> Result<FillData, PluginError> {
        self.0.answer(FillData::List { items: vec![] }).await
    }
}

/// A home widget built on the merged calendar, read through the SDK's
/// `Host` for whoever it's shown to.
#[derive(Default)]
struct Week {
    host: OnceLock<Host>,
}

#[async_trait]
impl Plugin for Week {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "week".into(),
            name: "Week".into(),
            version: "0".into(),
            fills: vec![Fill {
                id: "week".into(),
                slot: "home.widget".into(),
                label: "This week".into(),
                content: FillContent::List,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    async fn fill(&self, _: &str, _: FillContext) -> Result<FillData, PluginError> {
        let q = CalendarQuery::month(2026, 12).expect("a month");
        let merged = self.host.get().expect("wired up").calendar(q, &[]).await?;
        let items = merged.entries.into_iter().map(|e| palantarr_sdk::ListItem {
            title: e.item.title,
            subtitle: None,
            image: None,
            link: None,
            at: None,
            item: None,
        });
        Ok(FillData::List { items: items.collect() })
    }
}

/// The view at `path`, and how long it took.
async fn timed(s: &common::Server, path: &str) -> (Value, Duration) {
    let started = Instant::now();
    let answer = reqwest::get(format!("{}/api/v1/{path}", s.ui)).await.unwrap().json().await.unwrap();
    (answer, started.elapsed())
}

fn error(view: &Value) -> &str {
    view["failures"][0]["error"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn a_plugin_that_failed_to_answer_isnt_waited_on_until_it_answers_again() {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_view_deadline(DEADLINE);
    let s = common::Server::serve(state.clone()).await;
    let plugin = Hanging::default();
    let (away, calls) = (plugin.away.clone(), plugin.calls.clone());
    assert!(s.register(plugin, None).await.status().is_success());
    away.store(true, Ordering::SeqCst);

    for (view, shown) in [("library/page", "rows"), ("calendar?start=2026-12-01&end=2026-12-31", "entries")] {
        let (first, waited) = timed(&s, view).await;
        assert!(waited >= DEADLINE, "{view}: waited on once ({waited:?})");
        assert_eq!(first["failures"][0]["plugin"], "hanging", "{view}: {first}");

        let (again, took) = timed(&s, view).await;
        assert!(took < DEADLINE / 2, "{view}: answered at once ({took:?})");
        assert_eq!(again[shown], serde_json::json!([]), "{view}: {again}");
        assert_eq!(again["failures"][0]["plugin"], "hanging", "{view}: {again}");
        assert!(error(&again).starts_with("failing since "), "{view}: says since when: {again}");
    }
    let asked = calls.load(Ordering::SeqCst);
    assert_eq!(asked, 2, "asked once a view");

    // Back, and past the wait: asked again, and what failed beside it too.
    away.store(false, Ordering::SeqCst);
    state.clock().advance(RETRY_FIRST);
    for (view, shown) in [("library/page", "rows"), ("calendar?start=2026-12-01&end=2026-12-31", "entries")] {
        let (back, _) = timed(&s, view).await;
        assert_eq!(back[shown][0]["title"], "A thing", "{view}: {back}");
        assert_eq!(back["failures"], serde_json::json!([]), "{view}: {back}");
    }
}

#[tokio::test]
async fn a_plugin_started_again_is_asked_at_once() {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_view_deadline(DEADLINE);
    let s = common::Server::serve(state).await;
    let plugin = Hanging::default();
    let (away, calls) = (plugin.away.clone(), plugin.calls.clone());
    let restarted = Arc::new(AtomicBool::new(false));
    let holds_no_key = restarted.clone();
    let app =
        runtime::router(Arc::new(plugin)).layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let refused = req.uri().path() == "/v1/key" && holds_no_key.load(Ordering::SeqCst);
                async move {
                    if refused { axum::http::StatusCode::UNAUTHORIZED.into_response() } else { next.run(req).await }
                }
            },
        ));
    let url = common::spawn(app).await;
    let host = Host::new(&s.plugins, &url, None);
    host.register().await.unwrap();
    away.store(true, Ordering::SeqCst);
    timed(&s, "library/page").await;

    // Its heartbeat says nothing of what it talks to: not waited on again.
    host.register().await.unwrap();
    let (still, took) = timed(&s, "library/page").await;
    assert!(error(&still).starts_with("failing since "), "{still}");
    assert!(took < DEADLINE / 2, "answered at once ({took:?})");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // A new process has no key: it's issued another.
    away.store(false, Ordering::SeqCst);
    restarted.store(true, Ordering::SeqCst);
    Host::new(&s.plugins, &url, None).register().await.unwrap();
    let (back, _) = timed(&s, "library/page").await;
    assert_eq!(back["rows"][0]["title"], "A thing", "{back}");
}

#[tokio::test]
async fn an_artwork_source_that_failed_to_answer_isnt_waited_on_either() {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_view_deadline(DEADLINE);
    let s = common::Server::serve(state.clone()).await;
    let art = HangingArt::default();
    art.0.away.store(true, Ordering::SeqCst);
    assert!(s.register(Shelf, None).await.status().is_success());
    assert!(s.register(art.clone(), None).await.status().is_success());

    let (first, waited) = timed(&s, "library/page").await;
    assert!(waited >= DEADLINE, "waited on once ({waited:?})");
    assert_eq!(first["rows"][0]["title"], "A thing", "{first}");

    let (again, took) = timed(&s, "library/page").await;
    assert!(took < DEADLINE / 2, "answered at once ({took:?})");
    assert_eq!(again["rows"][0]["title"], "A thing", "{again}");
    assert_eq!(again["failures"][0]["plugin"], "hanging-art", "{again}");
    assert!(error(&again).contains("failing since "), "says since when: {again}");
    assert_eq!(art.0.calls.load(Ordering::SeqCst), 1, "asked once");
}

#[tokio::test]
async fn a_widget_whose_plugin_failed_to_answer_isnt_waited_on_either() {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_view_deadline(DEADLINE);
    let s = common::Server::serve(state.clone()).await;
    let widget = HangingWidget::default();
    widget.0.away.store(true, Ordering::SeqCst);
    assert!(s.register(widget.clone(), None).await.status().is_success());
    let fill = |s: &common::Server| {
        let url = format!("{}/api/v1/fills/hanging-widget/recent", s.ui);
        async move {
            let started = Instant::now();
            let r = reqwest::get(url).await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap(), started.elapsed())
        }
    };

    let logs = palantarr_sdk::testing::Logs::capture();
    let (status, failed, waited) = fill(&s).await;
    assert_eq!(status, 502, "a failure");
    let said = failed["error"].as_str().unwrap_or_default().to_owned();
    let logged = logs.text();
    assert!(
        logged.lines().any(|l| l.contains("WARN") && l.contains("502") && l.contains(&said)),
        "the 502 and why, logged: {logged}"
    );
    assert!(waited < DEADLINE * 2, "waited on no longer than a view ({waited:?})");

    let (status, again, took) = fill(&s).await;
    assert_eq!(status, 502);
    assert!(took < DEADLINE / 2, "answered at once ({took:?})");
    assert!(again["error"].as_str().unwrap_or_default().contains("failing since "), "says since when: {again}");
    assert_eq!(widget.0.calls.load(Ordering::SeqCst), 1, "asked once");
}

#[tokio::test]
async fn a_widget_built_on_a_merged_view_answers_while_a_plugin_in_it_hangs() {
    let state = AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_view_deadline(DEADLINE);
    let s = common::Server::serve(state).await;
    let hanging = Hanging::default();
    hanging.away.store(true, Ordering::SeqCst);
    assert!(s.register(hanging, None).await.status().is_success());
    let week = Arc::new(Week::default());
    let url = common::spawn(runtime::router(week.clone())).await;
    let host = Host::new(&s.plugins, &url, None);
    host.register().await.unwrap();
    week.host.set(host).ok().unwrap();

    // The merged view it reads answers within the widget's own wait: the
    // hanging plugin is a failure beside it, not the widget's.
    let r = reqwest::get(format!("{}/api/v1/fills/week/week", s.ui)).await.unwrap();
    let status = r.status().as_u16();
    let body: Value = r.json().await.unwrap();
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["kind"], "list", "{body}");
}
