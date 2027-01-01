//! The contract's endpoints, as a plugin serves them.

use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::Value;

use super::{
    CALLER, CHAIN, CURRENT, Host, caller, from_the_server, host, own_storage, remember_caller, sessions, spawn,
};
use crate::plugin::{Plugin, PluginError, UiFile};
use crate::{
    AppRequest, AssetsResponse, CheckOutcome, ErrorBody, FillContext, FillData, ImageSize, JobOutcome, Manifest,
    PluginEvent,
};

/// How many events a plugin handles at once. Past it a delivery is
/// answered `503`, and the server delivers it again.
pub const EVENTS_AT_ONCE: usize = 32;

/// How many images a plugin has in hand at once, each held whole until it's
/// sent. A page of a library asks for a hundred together: the rest wait.
pub const IMAGES_AT_ONCE: usize = 16;

/// How much of an image is handed on at a time.
const IMAGE_PART: usize = 64 << 10;

/// The turns images take ([`IMAGES_AT_ONCE`]).
#[derive(Clone)]
struct ImageTurns(Arc<tokio::sync::Semaphore>);

/// The events a plugin is handling: each acknowledged as it's accepted,
/// then handled in the background, so the server's wait on a delivery
/// covers the delivery, not the work.
#[derive(Clone)]
pub(super) struct Handling {
    slots: Arc<tokio::sync::Semaphore>,
    at_once: u32,
}

impl Handling {
    pub(super) fn new(at_once: usize) -> Self {
        Handling { slots: Arc::new(tokio::sync::Semaphore::new(at_once)), at_once: at_once as u32 }
    }

    /// Takes `event` to handle in the background, as this plugin (its
    /// Host) and the call's caller: `false` if it's handling all it can.
    fn take<P: Plugin>(&self, plugin: Arc<P>, event: PluginEvent) -> bool {
        let Ok(slot) = self.slots.clone().try_acquire_owned() else { return false };
        let span = tracing::info_span!(parent: None, "plugin.event_handle", event_id = %event.id, kind = %event.kind);
        span.follows_from(tracing::Span::current());
        let (caller, chain) = (caller(), CHAIN.try_with(Clone::clone).unwrap_or_default());
        let handled = async move {
            let _slot = slot;
            let (id, kind) = (event.id.clone(), event.kind.clone());
            if let Err(e) = plugin.on_event(event).await {
                tracing::warn!(event_id = %id, %kind, error = %e, "event handling failed");
            }
        };
        spawn(CALLER.scope(caller, CHAIN.scope(chain, tracing::Instrument::instrument(handled, span))));
        true
    }

    /// Waits up to `drain` for the events being handled: whether they
    /// all were.
    pub(super) async fn settled(&self, drain: Duration) -> bool {
        tokio::time::timeout(drain, self.slots.acquire_many(self.at_once)).await.is_ok()
    }
}

impl IntoResponse for PluginError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(self.body())).into_response()
    }
}

/// The contract's routes for `plugin`, for embedding in a larger router.
pub fn router<P: Plugin>(plugin: Arc<P>) -> Router {
    routes(plugin, None, Handling::new(EVENTS_AT_ONCE))
}

/// The routes, the Host each request is answered with, and the events
/// being handled.
pub(super) fn routes<P: Plugin>(plugin: Arc<P>, host: Option<Host>, handling: Handling) -> Router {
    let plugin_id = plugin.manifest().id;
    Router::new()
        .route("/v1/manifest", get(manifest::<P>))
        .route("/v1/registration", post(registration))
        // Past the key check: it holds the key shown.
        .route("/v1/key", get(|| async { StatusCode::NO_CONTENT }))
        .route("/v1/fills/{id}", get(fill::<P>))
        .route("/v1/datasets/{id}", get(dataset::<P>))
        .route("/v1/checks/{id}", get(check::<P>))
        .route("/v1/settings/test/{id}", post(test_setting::<P>))
        .route("/v1/capabilities/{capability}", post(capability::<P>))
        .route(
            "/v1/events",
            post(move |State(p): State<Arc<P>>, Json(event): Json<PluginEvent>| async move { accept(&handling, p, event) }),
        )
        .route("/v1/jobs/{id}", post(job::<P>))
        .route("/v1/data/bring-forward", post(bring_data_forward::<P>))
        .route("/v1/collections/{collection}/merge", post(merge::<P>))
        .route("/v1/user-data/take", post(take_user_data::<P>))
        .route("/v1/user-data/bring-doc", post(bring_user_doc::<P>))
        .route("/v1/user-data/bring", post(bring_user_data::<P>))
        .route("/v1/images/{*path}", get(image::<P>))
        .layer(axum::Extension(ImageTurns(Arc::new(tokio::sync::Semaphore::new(IMAGES_AT_ONCE)))))
        .route("/v1/assets/{media_type}/{id}", get(assets::<P>))
        .route("/v1/asset/{*asset_id}", get(asset::<P>))
        .route("/v1/open/{viewer}", get(open_viewer::<P>))
        .route("/v1/viewers/{viewer}/needs", post(viewer_needs::<P>))
        .route("/v1/sessions", post(sessions::start::<P>))
        .route("/v1/sessions/{id}", delete(sessions::end::<P>))
        .route("/v1/sessions/{id}/alive", post(sessions::alive::<P>))
        .route("/v1/sessions/{id}/stream", get(sessions::stream::<P>))
        .route("/v1/ui/{*path}", get(ui_file::<P>))
        .route("/v1/docs/{*path}", get(doc_file::<P>))
        .route("/v1/module", get(module::<P>))
        .route("/v1/app/{*path}", get(app::<P>).post(app::<P>))
        .merge(own_storage::routes())
        .route("/healthz", get(|| async { "ok" }))
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let host = host.clone();
            async move {
                if let Some(refused) = from_the_server(host.as_ref(), &req) {
                    return refused;
                }
                CURRENT.scope(host, remember_caller(req, next)).await
            }
        }))
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let plugin_id = plugin_id.clone();
            async move { crate::telemetry::plugin_http_trace(plugin_id, req, next).await }
        }))
        .with_state(plugin)
}

async fn check<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<CheckOutcome>, PluginError> {
    crate::plugin::checked(p.as_ref(), &id, q.get("types").map(String::as_str)).await.map(Json)
}

async fn test_setting<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
    Json(entry): Json<Value>,
) -> Result<Json<CheckOutcome>, PluginError> {
    p.test_setting(&id, entry).await.map(Json)
}

async fn capability<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(capability): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, PluginError> {
    let payload = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).map_err(|e| PluginError::BadRequest(format!("not JSON: {e}")))?
    };
    let (body, etag) = crate::plugin::answer_sent(&*p, &capability, payload).await?;
    let inm = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok());
    let unchanged = inm.is_some_and(|inm| crate::http::etag_matches(inm, &etag));
    Ok(Response::builder()
        .status(if unchanged { StatusCode::NOT_MODIFIED } else { StatusCode::OK })
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ETAG, etag)
        .body(if unchanged { axum::body::Body::empty() } else { axum::body::Body::from(body) })
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}

#[derive(serde::Deserialize)]
struct OpenViewerQuery {
    item: String,
}

async fn open_viewer<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(viewer): Path<String>,
    Query(q): Query<OpenViewerQuery>,
) -> Result<Json<crate::ViewerOpenResponse>, PluginError> {
    p.open_viewer(&viewer, &q.item).await.map(Json)
}

async fn viewer_needs<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(viewer): Path<String>,
    Json(item): Json<crate::ViewedItem>,
) -> Result<Json<crate::ViewerNeeds>, PluginError> {
    p.viewer_needs(&viewer, item).await.map(Json)
}

async fn assets<P: Plugin>(
    State(p): State<Arc<P>>,
    Path((media_type, id)): Path<(String, String)>,
) -> Result<Json<AssetsResponse>, PluginError> {
    p.assets(&media_type, &id).await.map(Json)
}

async fn asset<P: Plugin>(State(p): State<Arc<P>>, Path(asset_id): Path<String>, headers: HeaderMap) -> Response {
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::trim).filter(|s| !s.is_empty());
    p.asset_stream(&asset_id, range).await.map_or_else(IntoResponse::into_response, streamed)
}

/// A file's answer, its bytes sent on as they come.
pub(super) fn streamed(a: crate::plugin::AssetStream) -> Response {
    let status = if a.content_range.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    let mut resp = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, a.content_type)
        .header(header::ACCEPT_RANGES, "bytes");
    if let Some(cr) = a.content_range {
        resp = resp.header(header::CONTENT_RANGE, cr);
    }
    if let Some(etag) = a.etag {
        resp = resp.header(header::ETAG, etag);
    }
    if let Some(cd) = a.filename.as_deref().and_then(crate::plugin::content_disposition_attachment) {
        resp = resp.header(header::CONTENT_DISPOSITION, cd);
    }
    if let Some(len) = a.total_size.filter(|_| status == StatusCode::OK) {
        resp = resp.header(header::CONTENT_LENGTH, len);
    }
    let chunks = futures::stream::unfold(a.chunks, |mut rx| async move {
        rx.recv().await.map(|c| (c.map_err(std::io::Error::other), rx))
    });
    resp.body(axum::body::Body::from_stream(chunks))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// `image`, its turn over once it's all sent.
fn sent_in_turn(image: Vec<u8>, turn: tokio::sync::OwnedSemaphorePermit) -> axum::body::Body {
    let parts = futures::stream::unfold((Bytes::from(image), turn), |(mut rest, turn)| async move {
        let part = rest.split_to(rest.len().min(IMAGE_PART));
        (!part.is_empty()).then_some((Ok::<_, std::convert::Infallible>(part), (rest, turn)))
    });
    axum::body::Body::from_stream(parts)
}

async fn image<P: Plugin>(
    State(p): State<Arc<P>>,
    axum::Extension(turns): axum::Extension<ImageTurns>,
    Path(path): Path<String>,
    Query(raw): Query<std::collections::BTreeMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let size = ImageSize::parse(raw.get("size").map(String::as_str));
    let if_none_match = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).map(str::trim);
    let turn = turns.0.acquire_owned().await.expect("the turns are never closed");
    match crate::image_reading::within_limit(p.image(&path, size)).await {
        Ok(Some(img)) => {
            if let (Some(inm), Some(etag)) = (if_none_match, img.etag.as_deref())
                && crate::http::etag_matches(inm, etag)
            {
                return Response::builder()
                    .status(StatusCode::NOT_MODIFIED)
                    .header(header::ETAG, etag)
                    .body(axum::body::Body::empty())
                    .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
            }
            let mut resp = Response::builder().status(StatusCode::OK);
            resp = resp.header(header::CONTENT_TYPE, img.content_type);
            if let Some(cc) = img.cache_control {
                resp = resp.header(header::CACHE_CONTROL, cc);
            }
            if let Some(etag) = img.etag {
                resp = resp.header(header::ETAG, etag);
            }
            resp = resp.header(header::CONTENT_LENGTH, img.body.len());
            resp.body(sent_in_turn(img.body, turn))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Ok(None) => (StatusCode::NOT_FOUND, Json(ErrorBody::new(format!("no image {path}")))).into_response(),
        Err(e) => e.into_response(),
    }
}

async fn ui_file<P: Plugin>(State(p): State<Arc<P>>, Path(path): Path<String>, headers: HeaderMap) -> Response {
    let kept = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok());
    match crate::plugin::ui_file_for(&*p, &path, kept).await {
        Ok(file) => file_response(file, &headers, || format!("no UI file {path}")),
        Err(e) => e.into_response(),
    }
}

async fn doc_file<P: Plugin>(State(p): State<Arc<P>>, Path(path): Path<String>, headers: HeaderMap) -> Response {
    file_response(p.doc_file(&path), &headers, || format!("no doc file {path}"))
}

/// The plugin's own module, tagged by its digest, when it's for devices.
/// `HEAD` says which it is and its size.
async fn module<P: Plugin>(State(p): State<Arc<P>>) -> Response {
    let file = p.module().filter(|_| p.manifest().on_devices.takes_it());
    let from = file.clone();
    let read = move || from.map_or_else(|| Err(std::io::ErrorKind::NotFound.into()), std::fs::read);
    let read = crate::plugin::blocking(read).await.and_then(|read| read);
    match read {
        Ok(bytes) => {
            let tag = crate::http::digest_tag(&bytes);
            ([(header::CONTENT_TYPE, "application/wasm".to_owned()), (header::ETAG, tag)], bytes).into_response()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (StatusCode::NOT_FOUND, Json(ErrorBody::new("no module for a device"))).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, ?file, "the plugin's module can't be read");
            PluginError::Upstream(format!("its module can't be read: {e}")).into_response()
        }
    }
}

/// A UI or doc file, tagged; 304 when the caller kept it; or 404.
fn file_response(file: Option<UiFile>, headers: &HeaderMap, missing: impl FnOnce() -> String) -> Response {
    let Some(f) = file else {
        return (StatusCode::NOT_FOUND, Json(ErrorBody::new(missing()))).into_response();
    };
    let etag = f.etag();
    if f.kept_by(headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok())) {
        return (StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response();
    }
    ([(header::CONTENT_TYPE, f.content_type.to_owned()), (header::ETAG, etag)], f.body.into_owned()).into_response()
}

async fn app<P: Plugin>(
    State(p): State<Arc<P>>,
    method: Method,
    Path(path): Path<String>,
    Query(query): Query<std::collections::BTreeMap<String, String>>,
    body: Bytes,
) -> Result<Json<Value>, PluginError> {
    let body = if body.is_empty() {
        None
    } else {
        Some(serde_json::from_slice(&body).map_err(|e| PluginError::BadRequest(format!("not JSON: {e}")))?)
    };
    p.app(AppRequest { method: method.to_string(), path, query, body }).await.map(Json)
}

async fn fill<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
    Query(raw): Query<std::collections::BTreeMap<String, String>>,
) -> Result<Json<FillData>, PluginError> {
    p.fill(&id, FillContext::from_query(&raw)).await.map(Json)
}

async fn dataset<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
) -> Result<Json<crate::DatasetRows>, PluginError> {
    p.dataset(&id).await.map(Json)
}

async fn manifest<P: Plugin>(State(p): State<Arc<P>>) -> Json<Manifest> {
    Json(p.manifest().naming_features())
}

/// A server that restarted asks its plugins to register: it's answered by
/// registering now rather than at the next heartbeat.
async fn registration() -> StatusCode {
    match host() {
        Some(h) => {
            h.inner.asked.notify_one();
            StatusCode::ACCEPTED
        }
        None => StatusCode::NOT_FOUND,
    }
}

/// `202` once the event is taken to handle; `503`, to be delivered
/// again, while the plugin handles all it can.
fn accept<P: Plugin>(handling: &Handling, p: Arc<P>, event: PluginEvent) -> Response {
    if handling.take(p, event) {
        (StatusCode::ACCEPTED, Json(serde_json::json!({ "ok": true }))).into_response()
    } else {
        let busy = ErrorBody::new(format!("handling {EVENTS_AT_ONCE} events already: deliver it again"));
        (StatusCode::SERVICE_UNAVAILABLE, Json(busy)).into_response()
    }
}

async fn bring_data_forward<P: Plugin>(
    State(p): State<Arc<P>>,
    Json(asked): Json<crate::BringForward>,
) -> Result<Json<()>, PluginError> {
    p.bring_data_forward(asked.from).await.map(Json)
}

async fn merge<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(collection): Path<String>,
    Json(request): Json<crate::MergeRequest>,
) -> Result<Json<crate::Merged>, PluginError> {
    p.merge(&collection, request).await.map(Json)
}

async fn take_user_data<P: Plugin>(State(p): State<Arc<P>>) -> Result<Json<crate::UserData>, PluginError> {
    p.take_user_data().await.map(Json)
}

async fn bring_user_doc<P: Plugin>(
    State(p): State<Arc<P>>,
    Json(doc): Json<crate::BringDoc>,
) -> Result<Json<crate::BroughtDoc>, PluginError> {
    p.bring_user_doc(doc).await.map(Json)
}

async fn bring_user_data<P: Plugin>(
    State(p): State<Arc<P>>,
    Json(brought): Json<crate::BringRecords>,
) -> Result<Json<crate::RecordsBrought>, PluginError> {
    p.bring_user_data(brought).await.map(Json)
}

async fn job<P: Plugin>(State(p): State<Arc<P>>, Path(id): Path<String>) -> Result<Json<JobOutcome>, PluginError> {
    p.run_job(&id).await.map(Json)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::plugin::AssetStream;
    use crate::{Item, KEY_HEADER, LibraryQuery};

    use super::*;

    /// Streams two chunks, the second only once it's told to.
    struct Streaming(std::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>);

    #[async_trait::async_trait]
    impl Plugin for Streaming {
        fn manifest(&self) -> Manifest {
            Manifest { id: "streamer".into(), name: "Streamer".into(), version: "1".into(), ..Default::default() }
        }

        async fn asset_stream(&self, _asset_id: &str, _range: Option<&str>) -> Result<AssetStream, PluginError> {
            let go = self.0.lock().unwrap().take().expect("asked once");
            let (tx, chunks) = tokio::sync::mpsc::channel(1);
            tokio::spawn(async move {
                let _ = tx.send(Ok(b"first ".to_vec())).await;
                let _ = go.await;
                let _ = tx.send(Ok(b"second".to_vec())).await;
            });
            Ok(AssetStream { content_type: "video/x-matroska".into(), chunks, ..Default::default() })
        }
    }

    #[tokio::test]
    async fn an_asset_is_sent_as_it_comes_not_held_whole() {
        let (go, wait) = tokio::sync::oneshot::channel();
        let app = router(Arc::new(Streaming(std::sync::Mutex::new(Some(wait)))));
        let url = format!("{}/v1/asset/film", crate::testing::serve(app).await);

        let mut resp = reqwest::get(&url).await.unwrap();
        assert_eq!(resp.status(), 200);
        // The first chunk arrives while the second isn't made yet: held whole,
        // it never would.
        let first = crate::testing::comes("a part", resp.chunk()).await.unwrap();
        assert_eq!(first.as_deref(), Some(&b"first "[..]));
        go.send(()).unwrap();
        let mut rest = Vec::new();
        while let Some(c) = resp.chunk().await.unwrap() {
            rest.extend_from_slice(&c);
        }
        assert_eq!(rest, b"second");
    }

    /// Each event handled: its id, and the server of the Host it had.
    type Handled = Arc<Mutex<Vec<(String, Option<String>)>>>;

    /// Takes its time over each event, then notes it and whose Host it had.
    struct Slow {
        takes: Duration,
        handled: Handled,
    }

    #[async_trait::async_trait]
    impl Plugin for Slow {
        fn manifest(&self) -> Manifest {
            Manifest { id: "slow".into(), name: "Slow".into(), version: "1".into(), ..Default::default() }
        }
        async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
            tokio::time::sleep(self.takes).await;
            self.handled.lock().unwrap().push((event.id, host().map(|h| h.inner.server.clone())));
            Ok(())
        }
    }

    fn an_event(id: &str) -> PluginEvent {
        crate::EmitEvent { kind: "download.failed".into(), ..Default::default() }.stamped(id.into(), "a-client")
    }

    #[tokio::test]
    async fn an_event_is_acknowledged_at_once_and_handled_after() {
        // The server waits on a delivery for so long, then delivers again:
        // a handler slower than that would be sent the event twice.
        let host = Host::new("http://server-a", "http://127.0.0.1:9", None);
        *host.inner.key.write().unwrap() = Some("the-key".into());
        let handled = Arc::new(Mutex::new(Vec::new()));
        let plugin = Slow { takes: Duration::from_secs(3), handled: handled.clone() };
        let app = routes(Arc::new(plugin), Some(host), Handling::new(EVENTS_AT_ONCE));
        let url = format!("{}/v1/events", crate::testing::serve(app).await);

        let delivered = reqwest::Client::new()
            .post(&url)
            .header(KEY_HEADER, "the-key")
            .json(&an_event("e1"))
            .send()
            .await
            .expect("acknowledged before the handler finished");
        assert_eq!(delivered.status(), StatusCode::ACCEPTED);
        assert!(handled.lock().unwrap().is_empty(), "acknowledged first, handled after");

        crate::testing::eventually(|| async { handled.lock().unwrap().len() }, |n| *n > 0).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let handled = handled.lock().unwrap().clone();
        assert_eq!(handled, [("e1".to_owned(), Some("http://server-a".to_owned()))], "once, as its own plugin");
    }

    #[tokio::test]
    async fn handling_all_it_can_a_plugin_has_an_event_delivered_again_and_stops_when_they_are_done() {
        let handled = Arc::new(Mutex::new(Vec::new()));
        let plugin = Arc::new(Slow { takes: Duration::from_millis(400), handled: handled.clone() });
        let handling = Handling::new(1);
        let url = format!("{}/v1/events", crate::testing::serve(routes(plugin, None, handling.clone())).await);
        let http = reqwest::Client::new();
        let deliver = |id: &str| {
            let req = http.post(&url).json(&an_event(id));
            async move { req.send().await.unwrap().status() }
        };

        assert_eq!(deliver("e1").await, StatusCode::ACCEPTED);
        assert_eq!(deliver("e2").await, StatusCode::SERVICE_UNAVAILABLE, "the server delivers it again");
        assert!(!handling.settled(Duration::from_millis(50)).await, "stopping waits only so long");
        assert!(handling.settled(Duration::from_secs(5)).await, "stopping waits for the event being handled");
        assert_eq!(handled.lock().unwrap().len(), 1);
        assert!(handling.settled(Duration::ZERO).await, "nothing left to wait for");
    }

    /// Has one thing, always the same.
    struct Same;

    #[async_trait::async_trait]
    impl Plugin for Same {
        fn manifest(&self) -> Manifest {
            Manifest { id: "same".into(), name: "Same".into(), version: "1".into(), ..Default::default() }
        }
        async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
            Ok(vec![Item { id: "1".into(), ..Default::default() }])
        }
    }

    #[tokio::test]
    async fn an_answer_the_caller_kept_is_not_sent_again() {
        let url = format!("{}/v1/capabilities/library", crate::testing::serve(router(Arc::new(Same))).await);
        let http = reqwest::Client::new();
        let ask = |kept: Option<&str>| {
            let mut req = http.post(&url).json(&serde_json::json!({}));
            if let Some(tag) = kept {
                req = req.header(header::IF_NONE_MATCH, tag);
            }
            async move { req.send().await.unwrap() }
        };
        let first = ask(None).await;
        assert_eq!(first.status(), 200);
        let tag = first.headers()[header::ETAG].to_str().unwrap().to_owned();
        let again = ask(Some(&tag)).await;
        assert_eq!(again.status(), 304);
        assert!(again.bytes().await.unwrap().is_empty());
        assert_eq!(ask(Some("\"another\"")).await.status(), 200);
    }

    #[tokio::test]
    async fn a_key_it_doesnt_hold_is_refused_and_that_connection_closed() {
        // The caller's connection may have reached it by a stale route (a
        // rolled pod's address, now this plugin's): kept, every call over it
        // would be refused here, meant for another.
        let host = Host::new("http://server-a", "http://127.0.0.1:9", None);
        *host.inner.key.write().unwrap() = Some("the-key".into());
        let app = routes(Arc::new(Same), Some(host), Handling::new(EVENTS_AT_ONCE));
        let url = format!("{}/v1/capabilities/library", crate::testing::serve(app).await);
        let call =
            |key: &str| reqwest::Client::new().post(&url).header(KEY_HEADER, key).json(&serde_json::json!({})).send();

        let refused = call("another's").await.unwrap();
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(refused.headers().get(header::CONNECTION).map(|v| v.as_bytes()), Some(&b"close"[..]));
        let held = call("the-key").await.unwrap();
        assert_eq!(held.status(), StatusCode::OK);
        assert!(held.headers().get(header::CONNECTION).is_none(), "its own caller's connection is kept");
    }
}
