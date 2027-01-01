//! WebAssembly (`wasi:http/incoming-handler`) transport for a [`Plugin`], plus
//! the WASI-backed [`Host`], [`PluginStore`], [`caller`], and [`settings`]
//! API matching `palantarr_sdk::runtime`.
//!
//! One contract, two transports: the same [`Plugin`] implementation that runs
//! as an HTTP server under the `plugin` feature compiles to `wasm32-wasip2`
//! under the `wasm` feature and answers the exact same `/v1/...` routes inside
//! `palantarr-server-wasm`.

use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

use serde::Serialize;
use serde_json::Value;
use wstd::http::{Body, Method, Request, Response, StatusCode};

pub use wstd;

use crate::http::{self, Client as HttpClient, Method as HttpMethod};
pub use crate::plugin::{
    AssetBytes, AssetSource, ImageResponse, Plugin, PluginError, UiFile, Upstream, asset_parts, blocking, instance_id,
};
use crate::{
    AppRequest, ErrorBody, FEATURES_HEADER, FillContext, GRANT_HEADER, HOST_KEY_HEADER, HOST_URL_HEADER, ImageSize,
    PluginEvent, Resolved, SETTINGS_HEADER, USER_GROUP_HEADER, USER_HEADER, USER_NAME_HEADER, USER_PERMISSIONS_HEADER,
};

// ── Per-call caller, host & settings context (single-threaded Wasm) ──────

pub use crate::host::{Expect, FilePart, HostError, Kept, PluginImage, PluginStore};
pub use crate::plugin::{Caller, require, visible};

#[derive(Clone, Default)]
struct CallCtx {
    caller: Option<Caller>,
    host: Option<Host>,
    settings: Arc<Resolved>,
    /// The plugins already answering further up ([`crate::CHAIN_HEADER`]).
    chain: String,
    /// What the server has ([`FEATURES_HEADER`]), if it said.
    features: Option<String>,
}

thread_local! {
    static CTX: RefCell<CallCtx> = RefCell::new(CallCtx::default());
}

struct CtxGuard(CallCtx);

impl Drop for CtxGuard {
    fn drop(&mut self) {
        CTX.with(|c| *c.borrow_mut() = std::mem::take(&mut self.0));
    }
}

fn set_ctx(ctx: CallCtx) -> CtxGuard {
    let prev = CTX.with(|c| std::mem::replace(&mut *c.borrow_mut(), ctx));
    CtxGuard(prev)
}

/// Who the call being answered is for, if the server sent one.
pub fn caller() -> Option<Caller> {
    CTX.with(|c| c.borrow().caller.clone())
}

/// The plugin's resolved settings for this call (env, admin-stored, defaults).
pub fn settings() -> Arc<Resolved> {
    CTX.with(|c| c.borrow().settings.clone())
}

/// The server's plugin API for this call, if provided by the Wasm host.
pub fn host() -> Option<Host> {
    CTX.with(|c| c.borrow().host.clone())
}

/// Whether the server has the feature `name` ([`crate::features`]): so,
/// until it says what it has.
pub fn server_has(name: &str) -> bool {
    CTX.with(|c| c.borrow().features.as_deref().is_none_or(|has| has.split(',').any(|f| f == name)))
}

/// Waits `d`, on the host's clock: the same as natively.
pub async fn sleep(d: std::time::Duration) {
    wstd::task::sleep(wstd::time::Duration::from_millis(d.as_millis() as u64)).await;
}

/// The server's plugin API, backed by `wasi:http/outgoing-handler`.
#[derive(Clone)]
pub struct Host {
    server: String,
    key: String,
}

impl Host {
    /// The server's plugin API it calls.
    pub fn server(&self) -> &str {
        &self.server
    }

    pub(crate) async fn send_body(
        &self,
        method: HttpMethod,
        segments: &[&str],
        query: &[(String, String)],
        body: Option<crate::host::Body<'_>>,
        headers: &[(&str, String)],
        as_user: bool,
    ) -> Result<http::Response, HostError> {
        let encoded_path: Vec<String> = segments.iter().map(|s| http::encode_component(s)).collect();
        let url = format!("{}/api/v1/{}", self.server.trim_end_matches('/'), encoded_path.join("/"));
        let mut req = HttpClient::new().request(method, url).query_pairs(query).bearer_auth(&self.key);
        if as_user && let Some(c) = caller() {
            req = req.header(GRANT_HEADER, c.grant);
        }
        for (k, v) in headers {
            req = req.header(*k, v.clone());
        }
        req = match body {
            Some(crate::host::Body::Json(value)) => req.json(value).map_err(|e| HostError::Server(e.to_string()))?,
            Some(crate::host::Body::Bytes(bytes)) => req.body(bytes.to_vec()),
            None => req,
        };
        req.send().await.map_err(|e| HostError::Server(e.to_string()))
    }

    /// What's already answering further up, to pass on.
    pub(crate) fn chain(&self) -> Vec<(&'static str, String)> {
        let chain = CTX.with(|c| c.borrow().chain.clone());
        if chain.is_empty() { vec![] } else { vec![(crate::CHAIN_HEADER, chain)] }
    }
}

// ── Incoming request dispatcher ──────────────────────────────────────────

fn json_response<T: Serialize>(status: StatusCode, value: &T) -> Response<Body> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{\"error\":\"serialization failed\"}".to_vec());
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .expect("valid response")
}

/// An answer with its tag, or 304 when the caller kept it.
fn tagged_response(if_none_match: Option<&str>, (body, etag): (Vec<u8>, String)) -> Response<Body> {
    let unchanged = if_none_match.is_some_and(|inm| crate::http::etag_matches(inm, &etag));
    Response::builder()
        .status(if unchanged { StatusCode::NOT_MODIFIED } else { StatusCode::OK })
        .header("content-type", "application/json")
        .header("etag", etag)
        .body(if unchanged { Body::empty() } else { Body::from(body) })
        .expect("valid response")
}

fn error_response(err: &PluginError) -> Response<Body> {
    let status = StatusCode::from_u16(err.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    json_response(status, &err.body())
}

fn status_error(status: StatusCode, msg: impl Into<String>) -> Response<Body> {
    json_response(status, &ErrorBody::new(msg.into()))
}

fn parse_query(query: Option<&str>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(q) = query else { return map };
    for pair in q.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let form = |s: &str| crate::http::decode_component(&s.replace('+', " "));
        map.insert(form(k), form(v));
    }
    map
}

async fn read_body(mut body: Body) -> Result<Vec<u8>, String> {
    body.contents().await.map(|b| b.to_vec()).map_err(|e| e.to_string())
}

fn extract_ctx(req: &Request<Body>) -> CallCtx {
    let get =
        |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned).filter(|v| !v.is_empty());
    let caller = match (get(USER_HEADER), get(GRANT_HEADER)) {
        (Some(user), Some(grant)) => Some(Caller {
            user,
            name: get(USER_NAME_HEADER).unwrap_or_default(),
            group: get(USER_GROUP_HEADER).unwrap_or_default(),
            permissions: get(USER_PERMISSIONS_HEADER)
                .map(|p| p.split(',').map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect())
                .unwrap_or_default(),
            grant,
        }),
        _ => None,
    };
    let host = match (get(HOST_URL_HEADER), get(HOST_KEY_HEADER)) {
        (Some(server), Some(key)) => Some(Host { server, key }),
        _ => None,
    };
    let settings = get(SETTINGS_HEADER)
        .and_then(|raw| serde_json::from_str::<Resolved>(&raw).ok())
        .map(Arc::new)
        .unwrap_or_default();
    let chain = get(crate::CHAIN_HEADER).unwrap_or_default();
    CallCtx { caller, host, settings, chain, features: get(FEATURES_HEADER) }
}

/// What is left to do once a request is answered: an event to handle.
pub type After<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'a>>;

/// Handles one incoming `wasi:http` request by dispatching to `plugin`: the
/// answer, and what to do after sending it. An event is acknowledged
/// (`202`) once it's read and handled after, so its delivery doesn't wait
/// on the work; the host keeps the call running for it, to its deadline.
pub async fn handle<'a, P: Plugin>(plugin: &'a P, req: Request<Body>) -> (Response<Body>, Option<After<'a>>) {
    #[cfg(not(feature = "plugin"))]
    crate::log::tracing_lines();
    if req.method() != Method::POST || req.uri().path() != "/v1/events" {
        return (answer(plugin, req).await, None);
    }
    let ctx = extract_ctx(&req);
    let bytes = match read_body(req.into_body()).await {
        Ok(b) => b,
        Err(e) => return (status_error(StatusCode::BAD_REQUEST, e), None),
    };
    let ev: PluginEvent = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return (status_error(StatusCode::BAD_REQUEST, format!("bad event body: {e}")), None),
    };
    let after = Box::pin(async move {
        let _guard = set_ctx(ctx);
        let (id, kind) = (ev.id.clone(), ev.kind.clone());
        if let Err(e) = plugin.on_event(ev).await {
            crate::log::warn!(error = e; "event {id} ({kind}): handling failed");
        }
    });
    (json_response(StatusCode::ACCEPTED, &serde_json::json!({ "ok": true })), Some(after))
}

/// Answers a request that isn't an event.
async fn answer<P: Plugin>(plugin: &P, req: Request<Body>) -> Response<Body> {
    let _guard = set_ctx(extract_ctx(&req));
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    if method == Method::GET && path == "/healthz" {
        return Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/plain")
            .body(Body::from("ok"))
            .expect("valid response");
    }
    if let Some(app_path) = path.strip_prefix("/v1/app/")
        && (method == Method::GET || method == Method::POST)
    {
        return app(plugin, &method, app_path, req).await;
    }
    let answered = match method {
        Method::GET => match read(plugin, &path, req.uri().query()).await {
            Some(r) => Some(r),
            None => fetched(plugin, &path, &req).await,
        },
        Method::POST => posted(plugin, &path, req).await,
        _ => None,
    };
    answered.unwrap_or_else(|| status_error(StatusCode::NOT_FOUND, format!("no {method} {path}")))
}

/// A plugin's JSON answer, or its error.
fn json_answer<T: Serialize>(answer: Result<T, PluginError>) -> Response<Body> {
    match answer {
        Ok(v) => json_response(StatusCode::OK, &v),
        Err(e) => error_response(&e),
    }
}

/// Why a request's body couldn't be taken.
enum BadBody {
    Unread(String),
    NotJson(serde_json::Error),
}

impl BadBody {
    fn response(&self) -> Response<Body> {
        match self {
            BadBody::Unread(e) => status_error(StatusCode::BAD_REQUEST, e.clone()),
            BadBody::NotJson(e) => error_response(&PluginError::BadRequest(format!("not JSON: {e}"))),
        }
    }
}

/// A request's body read as JSON.
async fn json_body(body: Body) -> Result<Value, BadBody> {
    let bytes = read_body(body).await.map_err(BadBody::Unread)?;
    serde_json::from_slice(&bytes).map_err(BadBody::NotJson)
}

/// A request's JSON body, none when it's empty.
async fn optional_json_body(body: Body) -> Result<Option<Value>, BadBody> {
    let bytes = read_body(body).await.map_err(BadBody::Unread)?;
    if bytes.is_empty() { Ok(None) } else { serde_json::from_slice(&bytes).map(Some).map_err(BadBody::NotJson) }
}

/// The `GET` reads answered with JSON: the manifest, fills, datasets,
/// checks and an item's assets.
async fn read<P: Plugin>(plugin: &P, path: &str, query: Option<&str>) -> Option<Response<Body>> {
    let decode = crate::http::decode_component;
    if path == "/v1/manifest" {
        return Some(json_response(StatusCode::OK, &plugin.manifest().naming_features()));
    }
    if let Some(id) = path.strip_prefix("/v1/fills/") {
        let context = FillContext::from_query(&parse_query(query));
        return Some(json_answer(plugin.fill(&decode(id), context).await));
    }
    if let Some(id) = path.strip_prefix("/v1/datasets/") {
        return Some(json_answer(plugin.dataset(&decode(id)).await));
    }
    if let Some(id) = path.strip_prefix("/v1/checks/") {
        return Some(json_answer(
            crate::plugin::checked(plugin, &decode(id), parse_query(query).get("types").map(String::as_str)).await,
        ));
    }
    let (media_type, id) = path.strip_prefix("/v1/assets/")?.split_once('/')?;
    Some(json_answer(plugin.assets(&decode(media_type), &decode(id)).await))
}

/// The `GET`s answered with bytes: an asset, an image, a UI or doc file.
async fn fetched<P: Plugin>(plugin: &P, path: &str, req: &Request<Body>) -> Option<Response<Body>> {
    let decode = crate::http::decode_component;
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok());
    if let Some(asset_id) = path.strip_prefix("/v1/asset/") {
        let range = header("range").map(str::trim).filter(|s| !s.is_empty());
        return Some(match plugin.asset(&decode(asset_id), range).await {
            Ok(a) => asset_response(a),
            Err(e) => error_response(&e),
        });
    }
    if let Some(reference) = path.strip_prefix("/v1/images/") {
        let size = ImageSize::parse(parse_query(req.uri().query()).get("size").map(String::as_str));
        let decoded = reference.split('/').map(decode).collect::<Vec<_>>().join("/");
        return Some(match crate::image_reading::within_limit(plugin.image(&decoded, size)).await {
            Ok(Some(img)) => image_response(img, header("if-none-match")),
            Ok(None) => status_error(StatusCode::NOT_FOUND, format!("no image {decoded}")),
            Err(e) => error_response(&e),
        });
    }
    let kept = header("if-none-match");
    if let Some(file_path) = path.strip_prefix("/v1/ui/") {
        let decoded = decode(file_path);
        return Some(match crate::plugin::ui_file_for(plugin, &decoded, kept).await {
            Ok(file) => file_response(file, kept, || format!("no UI file {file_path}")),
            Err(e) => error_response(&e),
        });
    }
    let file_path = path.strip_prefix("/v1/docs/")?;
    Some(file_response(plugin.doc_file(&decode(file_path)), kept, || format!("no doc file {file_path}")))
}

/// The JSON sent, read as a `T`.
async fn sent<T: serde::de::DeserializeOwned>(body: Body) -> Result<T, BadBody> {
    serde_json::from_value(json_body(body).await?).map_err(BadBody::NotJson)
}

/// What a user takes away and brings back: `/v1/user-data/{step}`.
async fn user_data<P: Plugin>(plugin: &P, step: &str, body: Body) -> Option<Response<Body>> {
    Some(match step {
        "take" => json_answer(plugin.take_user_data().await),
        "bring-doc" => match sent(body).await {
            Ok(doc) => json_answer(plugin.bring_user_doc(doc).await),
            Err(e) => e.response(),
        },
        "bring" => match sent(body).await {
            Ok(brought) => json_answer(plugin.bring_user_data(brought).await),
            Err(e) => e.response(),
        },
        _ => return None,
    })
}

/// The `POST`s: a setting's test, a merge, a viewer's needs, a capability
/// call, a job run.
async fn posted<P: Plugin>(plugin: &P, path: &str, req: Request<Body>) -> Option<Response<Body>> {
    let decode = crate::http::decode_component;
    if let Some(id) = path.strip_prefix("/v1/jobs/") {
        return Some(json_answer(plugin.run_job(&decode(id)).await));
    }
    if let Some(collection) = path.strip_prefix("/v1/collections/").and_then(|c| c.strip_suffix("/merge")) {
        let request = match json_body(req.into_body()).await.map(serde_json::from_value) {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => return Some(BadBody::NotJson(e).response()),
            Err(e) => return Some(e.response()),
        };
        return Some(json_answer(plugin.merge(&decode(collection), request).await));
    }
    if path == "/v1/data/bring-forward" {
        return Some(match sent::<crate::BringForward>(req.into_body()).await {
            Ok(asked) => json_answer(plugin.bring_data_forward(asked.from).await),
            Err(e) => e.response(),
        });
    }
    if let Some(step) = path.strip_prefix("/v1/user-data/") {
        return user_data(plugin, step, req.into_body()).await;
    }
    if let Some(id) = path.strip_prefix("/v1/settings/test/") {
        let entry = match json_body(req.into_body()).await {
            Ok(v) => v,
            Err(e) => return Some(e.response()),
        };
        return Some(json_answer(plugin.test_setting(&decode(id), entry).await));
    }
    if let Some(viewer) = path.strip_prefix("/v1/viewers/").and_then(|v| v.strip_suffix("/needs")) {
        let item = match json_body(req.into_body()).await.map(serde_json::from_value) {
            Ok(Ok(item)) => item,
            Ok(Err(e)) => return Some(BadBody::NotJson(e).response()),
            Err(e) => return Some(e.response()),
        };
        return Some(json_answer(plugin.viewer_needs(&decode(viewer), item).await));
    }
    let cap = path.strip_prefix("/v1/capabilities/")?;
    let if_none_match = req.headers().get("if-none-match").and_then(|v| v.to_str().ok()).map(str::to_owned);
    let payload = match optional_json_body(req.into_body()).await {
        Ok(v) => v.unwrap_or(Value::Null),
        Err(e) => return Some(e.response()),
    };
    Some(match crate::plugin::answer_sent(plugin, &decode(cap), payload).await {
        Ok(sent) => tagged_response(if_none_match.as_deref(), sent),
        Err(e) => error_response(&e),
    })
}

/// A call to the plugin's own app API (`/v1/app/...`).
async fn app<P: Plugin>(plugin: &P, method: &Method, app_path: &str, req: Request<Body>) -> Response<Body> {
    let query = parse_query(req.uri().query());
    let body = match optional_json_body(req.into_body()).await {
        Ok(v) => v,
        Err(e) => return e.response(),
    };
    let path = crate::http::decode_component(app_path);
    json_answer(plugin.app(AppRequest { method: method.to_string(), path, query, body }).await)
}

/// An asset's bytes, with its range, tag and download name.
fn asset_response(a: AssetBytes) -> Response<Body> {
    let status = if a.content_range.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    let mut builder =
        Response::builder().status(status).header("content-type", a.content_type).header("accept-ranges", "bytes");
    if let Some(cr) = a.content_range {
        builder = builder.header("content-range", cr);
    }
    if let Some(etag) = a.etag {
        builder = builder.header("etag", etag);
    }
    if let Some(cd) = a.filename.as_deref().and_then(crate::plugin::content_disposition_attachment) {
        builder = builder.header("content-disposition", cd);
    }
    builder.body(Body::from(a.bytes)).expect("valid asset response")
}

/// An image, or 304 when the caller kept it.
fn image_response(img: ImageResponse, if_none_match: Option<&str>) -> Response<Body> {
    if let (Some(inm), Some(etag)) = (if_none_match, img.etag.as_deref())
        && crate::http::etag_matches(inm, etag)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header("etag", etag)
            .body(Body::empty())
            .expect("valid response");
    }
    let mut b = Response::builder().status(StatusCode::OK).header("content-type", img.content_type);
    if let Some(cc) = img.cache_control {
        b = b.header("cache-control", cc);
    }
    if let Some(etag) = img.etag {
        b = b.header("etag", etag);
    }
    b.body(Body::from(img.body)).expect("valid response")
}

/// A UI or doc file, tagged; 304 when the caller kept it; or 404.
fn file_response(
    file: Option<UiFile>,
    if_none_match: Option<&str>,
    missing: impl FnOnce() -> String,
) -> Response<Body> {
    let Some(f) = file else {
        return status_error(StatusCode::NOT_FOUND, missing());
    };
    let etag = f.etag();
    if f.kept_by(if_none_match) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header("etag", etag)
            .body(Body::empty())
            .expect("valid response");
    }
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", f.content_type)
        .header("etag", etag)
        .body(Body::from(f.body.to_vec()))
        .expect("valid response")
}

/// Exports a [`Plugin`] as a `wasi:http/incoming-handler` WebAssembly component.
#[macro_export]
macro_rules! export_wasm {
    ($plugin_ty:ty, $ctor:expr) => {
        mod __palantarr_wasm_export {
            use super::*;
            use $crate::wasm::wstd;

            struct TheServer;

            impl wstd::__internal::wasip2::exports::http::incoming_handler::Guest for TheServer {
                fn handle(
                    request: wstd::__internal::wasip2::http::types::IncomingRequest,
                    response_out: wstd::__internal::wasip2::http::types::ResponseOutparam,
                ) {
                    let responder = wstd::http::server::Responder::new(response_out);
                    wstd::runtime::block_on(async move {
                        match wstd::http::request::try_from_incoming(request) {
                            Ok(request) => {
                                static PLUGIN: ::std::sync::OnceLock<$plugin_ty> =
                                    ::std::sync::OnceLock::new();
                                let plugin = PLUGIN.get_or_init(|| $ctor);
                                let (response, after) = $crate::wasm::handle(plugin, request).await;
                                // told: the caller is gone, and with it whoever would hear.
                                let _ = responder.respond(response).await;
                                if let Some(after) = after {
                                    after.await;
                                }
                            }
                            Err(err) => responder.fail(err),
                        }
                    })
                }
            }

            wstd::__internal::wasip2::http::proxy::export!(
                TheServer with_types_in wstd::__internal::wasip2
            );
        }
    };
}
