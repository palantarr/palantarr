//! The bridge to a hosted plugin: a loopback HTTP server whose every call
//! runs the plugin's component in a fresh, limited guest store.

use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use http_body_util::{BodyExt, Full};
use palantarr_sdk::{
    FEATURES_HEADER, HOST_KEY_HEADER, HOST_URL_HEADER, SETTINGS_HEADER, features, sent_by_the_server,
    sync::RwLocked as _,
};
use tokio::sync::oneshot;
use wasmtime::{
    Engine, Store as WasmStore,
    component::{Component, Linker, ResourceTable},
};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};
use wasmtime_wasi_http::{
    WasiHttpCtx, WasiHttpCtxView, WasiHttpView,
    p2::bindings::{ProxyPre, http::types::Scheme},
};

use super::{
    deadline,
    limits::GuestLimits,
    outbound::{AllowlistHooks, Outbound},
    output::GuestOutput,
};

/// Max incoming HTTP request body bridged into a Wasm plugin (16 MiB).
const MAX_REQ_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Max answer a Wasm plugin may give one call (it's held whole).
const MAX_RESP_BODY_BYTES: usize = 128 * 1024 * 1024;
/// Calls one hosted plugin runs at once; the rest wait, within their deadline.
const MAX_CONCURRENT_CALLS: usize = 16;

#[derive(Clone, Default)]
pub(super) struct BridgeContext {
    /// Who its output is logged as: its source until its manifest names it.
    pub(super) plugin: String,
    pub(super) host_url: Option<String>,
    pub(super) host_key: Option<String>,
    pub(super) settings_json: Option<String>,
    pub(super) outbound: Outbound,
    /// The host's directories it's given: each opened at its WASI name.
    pub(super) folders: Vec<(PathBuf, String)>,
}

pub(super) struct GuestState {
    wasi: WasiCtx,
    http: WasiHttpCtx,
    table: ResourceTable,
    hooks: AllowlistHooks,
    limits: GuestLimits,
}

impl WasiView for GuestState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl WasiHttpView for GuestState {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView { ctx: &mut self.http, table: &mut self.table, hooks: &mut self.hooks }
    }
}

/// `component`, linked to what the host gives a guest, ready to run.
pub(super) fn linked(engine: &Engine, component: &Component) -> wasmtime::Result<ProxyPre<GuestState>> {
    let mut linker: Linker<GuestState> = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
    wasmtime_wasi_http::p2::add_only_http_to_linker_async(&mut linker)?;
    ProxyPre::new(linker.instantiate_pre(component)?)
}

pub(super) async fn start_bridge(
    pre: ProxyPre<GuestState>,
    ctx: Arc<RwLock<BridgeContext>>,
    call_timeout: Duration,
) -> std::io::Result<(String, oneshot::Sender<()>)> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
    let addr = listener.local_addr()?;
    let url = format!("http://127.0.0.1:{}", addr.port());
    let pre = Arc::new(pre);
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_CALLS));
    let app = Router::new().fallback(move |req: Request| {
        let pre = pre.clone();
        let ctx = ctx.clone();
        let slots = slots.clone();
        async move {
            // The whole call, waiting for a slot and the plugin's own requests
            // included, ends by its deadline: its task is dropped there.
            let deadline = tokio::time::Instant::now() + call_timeout;
            let call = async {
                let slot = slots.acquire_owned().await.ok();
                invoke_wasm(pre, ctx, req, slot, deadline).await
            };
            match tokio::time::timeout_at(deadline, call).await {
                Ok(resp) => resp,
                Err(_) => (StatusCode::GATEWAY_TIMEOUT, "the plugin took too long").into_response(),
            }
        }
    });
    let (tx, rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let served = axum::serve(listener, app).with_graceful_shutdown(async move {
            let _ = rx.await;
        });
        if let Err(e) = served.await {
            tracing::error!(error = %e, "a hosted plugin is no longer reached");
        }
    });
    Ok((url, tx))
}

/// The call as the guest gets it, the server's headers in place of any
/// sent: the host's URL and key, and its settings, only on a call made with
/// its key, not on the paths anyone may call ([`sent_by_the_server`]). What
/// the server has is on every one: its manifest may go by it.
fn guest_request(
    mut parts: http::request::Parts,
    body_bytes: axum::body::Bytes,
    snap: &BridgeContext,
) -> Result<http::Request<Full<axum::body::Bytes>>, http::Error> {
    if !parts.headers.contains_key(http::header::HOST) {
        parts.headers.insert(http::header::HOST, HeaderValue::from_static("127.0.0.1"));
    }
    // Strip any untrusted copy of internal host/settings headers before injecting ours.
    parts.headers.remove(HOST_URL_HEADER);
    parts.headers.remove(HOST_KEY_HEADER);
    parts.headers.remove(SETTINGS_HEADER);

    // No key opens any path: those it does are anyone's.
    let keyed = !sent_by_the_server(parts.uri.path(), None, None);
    let settings = snap.settings_json.as_deref().map(ascii_json);
    let injected = [
        (HOST_URL_HEADER, snap.host_url.as_deref()),
        (HOST_KEY_HEADER, snap.host_key.as_deref()),
        (SETTINGS_HEADER, settings.as_deref()),
    ];
    for (name, value) in injected.into_iter().filter(|_| keyed) {
        if let Some(v) = value.and_then(|v| HeaderValue::from_str(v).ok()) {
            parts.headers.insert(HeaderName::from_static(name), v);
        }
    }

    if let Ok(has) = HeaderValue::from_str(&features::names().join(",")) {
        parts.headers.insert(HeaderName::from_static(FEATURES_HEADER), has);
    }

    let mut builder = http::Request::builder().method(parts.method).uri(parts.uri);
    for (k, v) in &parts.headers {
        builder = builder.header(k, v);
    }
    builder.body(Full::new(body_bytes))
}

/// `json` with every character a header can't carry (past ASCII, and
/// DEL) escaped: the same JSON, as a header value.
fn ascii_json(json: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() && c != '\u{7f}' {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out
}

/// How long a plugin's directory may take to answer before a call goes on
/// without it.
const ANSWERED_IN: Duration = Duration::from_secs(2);

/// Those of `folders` that answer. One that hangs is touched here first, on
/// a thread of its own: opening it for a guest would hold a worker of the
/// server's.
async fn answering(plugin: &str, folders: Vec<(PathBuf, String)>) -> Vec<(PathBuf, String)> {
    let asked = folders.into_iter().map(|given| async move {
        let answered = palantarr_sdk::answering::answers(&given.0, ANSWERED_IN).await;
        if let Err(silent) = &answered {
            tracing::warn!(plugin, error = %silent, "a call goes on without a plugin's directory");
        }
        answered.ok().map(|()| given)
    });
    futures::future::join_all(asked).await.into_iter().flatten().collect()
}

/// A fresh guest store for one call: its limits, its deadline, no sockets,
/// and the directories an admin gave it.
fn guest_store(
    pre: &ProxyPre<GuestState>,
    snap: BridgeContext,
    deadline: tokio::time::Instant,
) -> WasmStore<GuestState> {
    // No sockets, nor name lookups: a plugin reaches out by HTTP alone,
    // through the allowlist (the default denies every address too; this
    // says so). Its files are the directories an admin gave it.
    let mut wasi = WasiCtx::builder();
    wasi.allow_tcp(false).allow_udp(false).allow_ip_name_lookup(false);
    wasi.stdout(GuestOutput::new(&snap.plugin, false)).stderr(GuestOutput::new(&snap.plugin, true));
    for (host, guest) in &snap.folders {
        if let Err(e) = wasi.preopened_dir(host, guest, FsPerms::ReadWrite) {
            tracing::warn!(dir = %host.display(), error = %e, "couldn't open a plugin's directory");
        }
    }
    let mut store = WasmStore::new(
        pre.engine(),
        GuestState {
            wasi: wasi.build(),
            http: WasiHttpCtx::new(),
            table: ResourceTable::new(),
            hooks: AllowlistHooks { outbound: snap.outbound },
            limits: GuestLimits::new(),
        },
    );
    store.limiter(|s| &mut s.limits);
    deadline::keep_to(&mut store, deadline.into_std());
    store
}

/// Calls the plugin, holding `slot`: once answered, a plugin still
/// working (on an event it acknowledged) keeps it, to `deadline`.
async fn invoke_wasm(
    pre: Arc<ProxyPre<GuestState>>,
    ctx: Arc<RwLock<BridgeContext>>,
    req: Request,
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
    deadline: tokio::time::Instant,
) -> Response {
    let (parts, body) = req.into_parts();
    let body_bytes = match axum::body::to_bytes(body, MAX_REQ_BODY_BYTES).await {
        Ok(b) => b,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("body read failed: {e}")).into_response(),
    };
    let mut snap = ctx.reading().clone();
    // Anything on this machine can reach the loopback port: answer only the server.
    let shown = parts.headers.get(palantarr_sdk::KEY_HEADER).and_then(|v| v.to_str().ok());
    if !sent_by_the_server(parts.uri.path(), shown, snap.host_key.as_deref()) {
        let why = palantarr_sdk::ErrorBody::new("only the server this plugin is registered with may call it");
        return (StatusCode::UNAUTHORIZED, axum::Json(why)).into_response();
    }
    let hyper_req = match guest_request(parts, body_bytes, &snap) {
        Ok(r) => r,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    snap.folders = answering(&snap.plugin, std::mem::take(&mut snap.folders)).await;
    let opening = pre.clone();
    let mut store = match tokio::task::spawn_blocking(move || guest_store(&opening, snap, deadline)).await {
        Ok(store) => store,
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("the plugin's store: {e}")).into_response(),
    };

    let (sender, receiver) = oneshot::channel();
    let incoming = match store.data_mut().http().new_incoming_request(Scheme::Http, hyper_req) {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("incoming request: {e}")).into_response(),
    };
    let out = match store.data_mut().http().new_response_outparam(sender) {
        Ok(o) => o,
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("response outparam: {e}")).into_response(),
    };

    let task: tokio::task::JoinHandle<wasmtime::Result<()>> = tokio::spawn(async move {
        let proxy = pre.instantiate_async(&mut store).await?;
        proxy.wasi_http_incoming_handler().call_handle(&mut store, incoming, out).await?;
        Ok(())
    });
    let mut task = AbortOnDrop(task);

    match receiver.await {
        Ok(Ok(resp)) => {
            let (resp_parts, resp_body) = resp.into_parts();
            let collected = match http_body_util::Limited::new(resp_body, MAX_RESP_BODY_BYTES).collect().await {
                Ok(c) => c.to_bytes(),
                Err(e) => return (StatusCode::BAD_GATEWAY, format!("wasm response body: {e}")).into_response(),
            };
            let mut out_resp = Response::builder().status(resp_parts.status);
            for (k, v) in &resp_parts.headers {
                if let (Ok(name), Ok(val)) =
                    (HeaderName::from_bytes(k.as_str().as_bytes()), HeaderValue::from_bytes(v.as_bytes()))
                {
                    out_resp = out_resp.header(name, val);
                }
            }
            work_on(task, slot, deadline);
            out_resp
                .body(Body::from(collected))
                .unwrap_or_else(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        Ok(Err(e)) => (StatusCode::BAD_GATEWAY, format!("wasm error: {e}")).into_response(),
        Err(_) => {
            let msg = match (&mut task.0).await {
                Ok(Ok(())) => "wasm plugin returned no HTTP response".to_owned(),
                Ok(Err(e)) => format!("wasm plugin trapped: {e}"),
                Err(e) => format!("wasm task panicked: {e}"),
            };
            tracing::warn!(error = %msg, "wasm invocation failed");
            (StatusCode::BAD_GATEWAY, msg).into_response()
        }
    }
}

/// A plugin that answered and works on runs to `deadline`, keeping its
/// `slot`, and is stopped there.
fn work_on(
    mut task: AbortOnDrop<wasmtime::Result<()>>,
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
    deadline: tokio::time::Instant,
) {
    if task.0.is_finished() {
        return;
    }
    tokio::spawn(async move {
        let _slot = slot;
        match tokio::time::timeout_at(deadline, &mut task.0).await {
            Err(_) => tracing::warn!("a hosted plugin worked past its call's deadline after answering: stopped"),
            Ok(Ok(Err(e))) => tracing::warn!(error = %e, "a hosted plugin trapped after answering"),
            Ok(_) => {}
        }
    });
}

/// A task ended when its handle is dropped: a call past its deadline
/// stops running.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> BridgeContext {
        BridgeContext {
            host_url: Some("http://127.0.0.1:9".into()),
            host_key: Some("the-key".into()),
            settings_json: Some(r#"{"values":{"name":"Zoë 🎬 \u007f"},"sources":{}}"#.into()),
            ..Default::default()
        }
    }

    fn guest_headers(path: &str) -> http::HeaderMap {
        let (parts, ()) = http::Request::builder().uri(path).body(()).expect("a request").into_parts();
        guest_request(parts, axum::body::Bytes::new(), &snap()).expect("a guest request").headers().clone()
    }

    /// A share whose machine went away: nothing that touches it returns.
    #[tokio::test]
    async fn a_directory_that_hangs_is_left_out_and_holds_up_neither_the_plugin_nor_the_server() {
        let (hung, fine) = (palantarr_sdk::testing::TempDir::new("hung"), palantarr_sdk::testing::TempDir::new("fine"));
        let _gone = palantarr_sdk::testing::Hung::at(hung.path()).await;
        let given = |dir: &palantarr_sdk::testing::TempDir, at: &str| (dir.path().to_owned(), at.to_owned());
        for _ in 0..50 {
            let left = answering("acme", vec![given(&hung, "/hung"), given(&fine, "/fine")]).await;
            assert_eq!(left, [given(&fine, "/fine")]);
        }
    }

    #[test]
    fn a_setting_past_ascii_reaches_the_guest_whole() {
        let headers = guest_headers("/v1/library");
        let sent = headers.get(SETTINGS_HEADER).expect("its settings are sent");
        let settings: serde_json::Value = serde_json::from_str(sent.to_str().expect("as text")).expect("as JSON");
        assert_eq!(settings["values"]["name"], "Zoë 🎬 \u{7f}");
    }

    #[test]
    fn a_path_anyone_may_call_gets_neither_the_key_nor_settings() {
        for path in ["/v1/manifest", "/healthz", "/v1/registration"] {
            let headers = guest_headers(path);
            for name in [HOST_URL_HEADER, HOST_KEY_HEADER, SETTINGS_HEADER] {
                assert!(!headers.contains_key(name), "{path} got {name}");
            }
            let has = headers.get(FEATURES_HEADER).expect("what the server has").to_str().expect("as text");
            assert!(has.split(',').eq(features::names()), "{path}: {has}");
        }
        let keyed = guest_headers("/v1/library");
        assert_eq!(keyed.get(HOST_KEY_HEADER).expect("a keyed call gets the key"), "the-key");
    }
}
