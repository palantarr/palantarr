//! What requests share the wait for (a library being fetched, what the
//! policies decide, a followed server's screens): whoever asked first may
//! leave at any point, fail, or stall, and the rest are still answered. And
//! the floor under them all: a read is answered in time, if with an error.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use axum::{Router, body::Body, extract::Request, http::StatusCode, routing::get};
use common::{
    Server,
    followed::{Followed, device, keep},
};
use palantarr_sdk::{
    Item, LibraryQuery, Manifest, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
    testing::{TempDir, comes, first_leaves},
};
use palantarr_server::{
    api::{self, AppState},
    follow::Follow,
    media::{Breaker, CACHE_TTL, MediaCache},
    read_limit,
    registry::Registry,
};
use palantarr_store::Store;
use serde_json::Value;
use tower::ServiceExt as _;

/// The merged views' reads, each through what they share.
const READS: [&str; 4] = [
    "/api/v1/library/page?media_type=thing",
    "/api/v1/library/summary",
    "/api/v1/search?q=thing",
    "/api/v1/contributions",
];

/// Things, and a policy that lets them all be seen: one that, told to,
/// fails, or never answers.
#[derive(Clone, Default)]
struct Things {
    fails: Arc<AtomicBool>,
    hangs: Arc<AtomicBool>,
    judged: Arc<AtomicUsize>,
}

#[async_trait]
impl Plugin for Things {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("thing", "Things")],
            offers: [service::LIBRARY, service::SEARCH, service::POLICY].map(OfferedCapability::new).into(),
            ..Manifest::new("things", "Things", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item { id: "1".into(), media_type: "thing".into(), title: "A thing".into(), ..Default::default() }])
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(vec![])
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        self.judged.fetch_add(1, Ordering::SeqCst);
        if self.hangs.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if self.fails.load(Ordering::SeqCst) {
            return Err(PluginError::Upstream("down".into()));
        }
        Ok(PolicyAnswer { allowed: vec![true; q.items.len()] })
    }
}

async fn open() -> AppState {
    AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false)
}

/// A server with `things`.
async fn with(things: &Things, state: AppState) -> AppState {
    let server = Server::serve(state.clone()).await;
    assert!(server.register(things.clone(), None).await.status().is_success());
    state
}

/// `state`, having kept nothing of what plugins answered.
fn afresh(state: &AppState) -> AppState {
    let breaker = Breaker::new(state.clock());
    AppState {
        media_cache: MediaCache::new(CACHE_TTL, state.clock(), breaker.clone()),
        breaker,
        policy_turns: Default::default(),
        ..state.clone()
    }
}

/// `path`, as the app reads it: in this task, so that dropped it's gone.
fn read(state: &AppState, path: &str) -> impl Future<Output = (StatusCode, Value)> + use<> {
    sent(api::router(state.clone()), "GET", path)
}

fn sent(app: Router, method: &str, path: &str) -> impl Future<Output = (StatusCode, Value)> + use<> {
    let req = Request::builder().method(method).uri(path).header("host", "localhost").body(Body::empty()).unwrap();
    async move {
        let answer = app.oneshot(req).await.unwrap();
        let status = answer.status();
        let body = axum::body::to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }
}

#[tokio::test]
async fn a_page_closed_at_any_point_leaves_no_other_waiting() {
    let state = with(&Things::default(), open().await).await;
    for path in READS {
        let (_, whole) = read(&afresh(&state), path).await;
        let begin = async || {
            let state = afresh(&state);
            (read(&state, path), vec![read(&state, path), read(&state, path)])
        };
        let points = first_leaves(begin, |all| {
            for answer in all {
                assert_eq!(answer, (StatusCode::OK, whole.clone()), "{path}");
            }
        });
        assert!(points.await > 2, "{path} waits on more than one thing");
    }
}

/// A failure isn't kept, so each asks in its turn: together still within
/// what one may take.
#[tokio::test]
async fn whoever_waits_on_a_read_that_fails_is_told_so() {
    let things = Things::default();
    things.fails.store(true, Ordering::SeqCst);
    let state = with(&things, open().await).await;
    let begin = async || {
        let state = afresh(&state);
        (read(&state, READS[0]), vec![read(&state, READS[0]), read(&state, READS[0])])
    };
    first_leaves(begin, |all| {
        for (status, page) in all {
            assert_eq!((status, page["rows"].as_array().unwrap().len()), (StatusCode::OK, 0), "{page}");
            assert_eq!(page["failures"][0]["plugin"], "things", "{page}");
        }
    })
    .await;
}

#[tokio::test]
async fn many_waiting_on_a_policy_that_never_answers_each_wait_once() {
    let things = Things::default();
    things.hangs.store(true, Ordering::SeqCst);
    let limit = Duration::from_millis(500);
    let state = with(&things, open().await.with_view_deadline(limit)).await;
    // So many that one after the other they'd take past the minute.
    let all = futures::future::join_all((0..150).map(|_| read(&state, READS[0])));
    let all = comes("each by its own deadline", all).await;
    for (status, page) in all {
        assert_eq!(status, StatusCode::OK);
        assert_eq!(page["failures"][0]["plugin"], "things", "{page}");
    }
}

/// One stalled where it asks the policies holds up only itself.
#[tokio::test]
async fn one_that_stalls_holds_up_no_other_past_its_deadline() {
    let things = Things::default();
    things.hangs.store(true, Ordering::SeqCst);
    let limit = Duration::from_millis(500);
    let state = with(&things, open().await.with_view_deadline(limit)).await;
    let mut stalled = pin!(read(&state, READS[0]));
    while things.judged.load(Ordering::SeqCst) == 0 {
        let waits = tokio::time::timeout(Duration::from_millis(5), stalled.as_mut()).await;
        assert!(waits.is_err(), "it's answered before it asked them");
    }
    // Not polled again: it never lets go.
    let (status, page) = comes("one by its own deadline", read(&state, READS[0])).await;
    assert_eq!((status, &page["failures"][0]["plugin"]), (StatusCode::OK, &Value::from("things")), "{page}");
}

#[tokio::test]
async fn a_page_closed_while_a_followed_server_is_first_asked_leaves_no_other_without_its_screens() {
    let there = Server::serve(open().await).await;
    assert!(there.register(Things::default(), None).await.status().is_success());
    let begin = async || {
        let here = open().await.following(Follow::new(&there.ui, "default"));
        let path = "/api/v1/plugins";
        (read(&here, path), vec![read(&here, path), read(&here, path)])
    };
    first_leaves(begin, |all| {
        for (_, plugins) in all {
            assert!(plugins.to_string().contains("\"things\""), "{plugins}");
        }
    })
    .await;
}

/// Sending a part of their data, or having it brought back, is one at a
/// time: whoever leaves midway doesn't keep the turn.
#[tokio::test]
async fn an_upload_left_part_way_leaves_the_next_its_turn() {
    let state = open().await;
    let part = || {
        let app = api::router(state.clone());
        let req =
            Request::builder().method("PUT").uri("/api/v1/my-data/upload?at=0&size=4").header("host", "localhost");
        async move { app.oneshot(req.body(Body::from("PK..")).unwrap()).await.unwrap().status() }
    };
    let begin = async || {
        let next = async {
            loop {
                match part().await {
                    StatusCode::CONFLICT => tokio::time::sleep(Duration::from_millis(2)).await,
                    status => return status,
                }
            }
        };
        (part(), vec![next])
    };
    assert!(first_leaves(begin, |all| assert_eq!(all, [StatusCode::OK])).await > 1);
}

/// What a device keeps is changed one at a time.
#[tokio::test]
async fn a_page_closed_as_it_removes_a_kept_item_leaves_the_rest_their_change() {
    let (tmp, there) = (TempDir::new("shared-kept"), Followed::start().await);
    let (dev, state) = device(&there.ui, tmp.path()).await;
    let at = |id: &str| format!("/api/v1/kept/vault/film/{id}");
    let begin = async || {
        keep(&dev, "1").await;
        keep(&dev, "2").await;
        let change = |method, id| sent(api::router(state.clone()), method, &at(id));
        (change("DELETE", "1"), vec![change("DELETE", "2"), change("PUT", "1")])
    };
    let points = first_leaves(begin, |all| {
        let said: Vec<StatusCode> = all.into_iter().map(|(status, _)| status).collect();
        assert_eq!(said, [StatusCode::NO_CONTENT, StatusCode::ACCEPTED]);
    });
    assert!(points.await > 1);
    keep(&dev, "1").await;
}

/// Whatever it waits on: here a policy, long before its own deadline.
#[tokio::test]
async fn a_read_that_waits_too_long_is_an_error_and_a_change_is_let_finish() {
    let things = Things::default();
    things.hangs.store(true, Ordering::SeqCst);
    let state = AppState { read_limit: Duration::from_millis(300), ..open().await };
    let state = with(&things, state).await;
    let (status, said) = comes("its answer", read(&state, READS[0])).await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT, "{said}");
    assert!(said["error"].as_str().unwrap().contains("try again"), "{said}");
    let takes = state.read_limit * 2;
    let slow = async move || tokio::time::sleep(takes).await;
    let slow = Router::new()
        .route("/", get(slow).post(slow))
        .layer(axum::middleware::from_fn_with_state(state, read_limit::middleware));
    assert_eq!(sent(slow.clone(), "GET", "/").await.0, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(sent(slow, "POST", "/").await.0, StatusCode::OK, "a change is never cut short");
}
