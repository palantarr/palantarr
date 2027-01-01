//! A real server on both its ports, for the tests in this folder.

#![allow(dead_code)] // each test file uses its own part of this
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

pub mod arcade;
pub mod followed;
pub mod shelf;

use std::sync::{Arc, OnceLock};

use axum::response::IntoResponse;
use palantarr_sdk::runtime::{self, Plugin};
use palantarr_server::{api, registry::Registry};

/// What's logged on this thread, as the server writes it, until it's
/// dropped.
pub struct Logged {
    written: Written,
    _writing: tracing::subscriber::DefaultGuard,
}

#[derive(Clone, Default)]
struct Written(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Written {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Logged {
    pub fn here() -> Self {
        use tracing_subscriber::layer::SubscriberExt as _;
        let written = Written::default();
        let writer = written.clone();
        let sub = tracing_subscriber::registry().with(palantarr_sdk::telemetry::env_filter()).with(
            tracing_subscriber::fmt::layer()
                .with_writer(move || writer.clone())
                .event_format(palantarr_sdk::telemetry::RedactingJsonEvent)
                .fmt_fields(palantarr_sdk::telemetry::RedactingTextFields),
        );
        Logged { written, _writing: tracing::subscriber::set_default(sub) }
    }

    pub fn text(&self) -> String {
        String::from_utf8(self.written.0.lock().unwrap().clone()).unwrap()
    }
}

/// A plugin that is only its manifest.
pub struct Fixed(pub palantarr_sdk::Manifest);

#[async_trait::async_trait]
impl Plugin for Fixed {
    fn manifest(&self) -> palantarr_sdk::Manifest {
        self.0.clone()
    }
}

/// A plugin written without the SDK, needing `needs`: it keeps the grants
/// its calendar is handed.
pub fn grabber(id: &'static str, needs: &[&str], seen: Arc<std::sync::Mutex<Vec<String>>>) -> axum::Router {
    use axum::{Json, http::HeaderMap, routing};
    let needs: Vec<_> = needs.iter().map(|c| serde_json::json!({ "capability": c })).collect();
    let manifest = serde_json::json!({
        "id": id, "name": id, "version": "0", "api_version": "v1",
        "media_types": [], "offers": [{ "capability": "calendar" }], "needs": needs,
    });
    let calendar = async move |h: HeaderMap| {
        if let Some(g) = h.get(palantarr_sdk::GRANT_HEADER).and_then(|v| v.to_str().ok()) {
            seen.lock().unwrap().push(g.to_owned());
        }
        Json(serde_json::json!([]))
    };
    axum::Router::new()
        .route("/v1/manifest", routing::get(async move || Json(manifest)))
        .route("/v1/capabilities/calendar", routing::post(calendar))
}

/// The key each plugin was last issued, by where it's served: registered
/// again after the server forgot it, a plugin gets a new one.
fn issued_keys() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static KEYS: OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();
    KEYS.get_or_init(Default::default)
}

/// What a plugin answered: each call's path and status.
pub type Answers = Arc<std::sync::Mutex<Vec<(String, u16)>>>;

pub use palantarr_server::testing::LOGIN_SECRET;

/// Serves `router` on a free local port; its base URL. Like the web app
/// passing a request on from behind the login, it adds [`LOGIN_SECRET`]
/// to a request that has no login secret of its own.
pub async fn spawn(router: axum::Router) -> String {
    spawn_on(tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), router).await
}

/// [`spawn`], on `listener`.
pub async fn spawn_on(listener: tokio::net::TcpListener, router: axum::Router) -> String {
    let addr = listener.local_addr().unwrap();
    let router = palantarr_server::testing::behind_login(router);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

/// An NDJSON answer's lines (the Doctor's: each check, then the summary).
pub async fn lines(r: reqwest::Response) -> Vec<serde_json::Value> {
    let kind = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let text = r.text().await.unwrap();
    assert_eq!(kind, "application/x-ndjson", "{text}");
    palantarr_sdk::testing::ndjson(&text)
}

/// A server: its UI port and its plugin port.
pub struct Server {
    pub ui: String,
    pub plugins: String,
}

impl Server {
    /// A server; with `plugin_token_key`, plugins register by their tokens
    /// alone, and without it any plugin registers (see `AppState`).
    pub async fn start(plugin_token_key: Option<&str>, require_auth: bool) -> Server {
        let state = api::AppState::new(
            Registry::new(),
            palantarr_store::Store::in_memory().await.unwrap(),
            plugin_token_key.map(palantarr_server::plugin_tokens::PluginTokens::new),
            require_auth,
        );
        Server::serve(state.with_login_secret(LOGIN_SECRET)).await
    }

    /// Serves `state` on both ports.
    pub async fn serve(state: api::AppState) -> Server {
        Server { ui: spawn(api::router(state.clone())).await, plugins: spawn(api::plugin_router(state)).await }
    }

    /// Serves `state` by two addresses, as one with a media address is: its
    /// own, and that one (this machine's other name), which `set` goes with.
    /// The server, and the media address.
    pub async fn serve_with_media(state: api::AppState, set: palantarr_api::MediaAddressUpdate) -> (Server, String) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://localhost:{}", listener.local_addr().unwrap().port());
        let deployed = palantarr_server::media_address::Deployed { address: Some(address.clone()), set };
        let state = state.with_media_address(deployed);
        let ui = spawn_on(listener, api::router(state.clone())).await;
        (Server { ui, plugins: spawn(api::plugin_router(state)).await }, address)
    }

    /// Serves `plugin` and registers it on the plugin port. Like a plugin
    /// the SDK serves, it answers only calls showing the key it was issued:
    /// so every test here also says the server always shows it.
    pub async fn register<P: Plugin>(&self, plugin: P, token: Option<&str>) -> reqwest::Response {
        self.register_watched(plugin, token, Answers::default()).await
    }

    /// The same, noting the status of every answer the plugin gives, by path.
    pub async fn register_watched<P: Plugin>(
        &self,
        plugin: P,
        token: Option<&str>,
        answers: Answers,
    ) -> reqwest::Response {
        let url = self.serve_plugin(plugin, answers).await;
        self.register_url(&url, token).await
    }

    /// The same, the plugin reporting where its settings come from
    /// (`Registration::settings`), e.g. `{"url": "missing"}`.
    pub async fn register_reporting<P: Plugin>(&self, plugin: P, settings: serde_json::Value) -> reqwest::Response {
        let url = self.serve_plugin(plugin, Answers::default()).await;
        self.register_body(serde_json::json!({ "url": url, "settings": settings }), None).await
    }

    /// Serves `plugin`, answering only calls showing the key it's issued:
    /// where it's served.
    pub async fn serve_plugin<P: Plugin>(&self, plugin: P, answers: Answers) -> String {
        let served_at = Arc::new(OnceLock::<String>::new());
        let here = served_at.clone();
        let app = runtime::router(Arc::new(plugin)).layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let issued = here.get().and_then(|url| issued_keys().lock().unwrap().get(url).cloned());
                let answers = answers.clone();
                async move {
                    let open = matches!(req.uri().path(), "/v1/manifest" | "/healthz");
                    let shown = req.headers().get(palantarr_sdk::KEY_HEADER).and_then(|v| v.to_str().ok());
                    if !open && (issued.is_none() || shown != issued.as_deref()) {
                        let refused = format!("the server called {} without the plugin's key", req.uri().path());
                        return (axum::http::StatusCode::UNAUTHORIZED, refused).into_response();
                    }
                    let path = req.uri().path().to_owned();
                    let answer = next.run(req).await;
                    answers.lock().unwrap().push((path, answer.status().as_u16()));
                    answer
                }
            },
        ));
        let url = spawn(app).await;
        let _ = served_at.set(url.clone());
        url
    }

    /// Approves `grant` (a capability, or `acts-with.<permission>`) for
    /// `plugin`, as the admin (a server without login: everyone).
    pub async fn approve(&self, plugin: &str, grant: &str) {
        let r = palantarr_sdk::testing::client()
            .put(format!("{}/api/v1/broker/grants/{plugin}/{grant}", self.ui))
            .json(&serde_json::json!({ "approved": true }))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "approving {grant} for {plugin}: {}", r.status());
    }

    pub async fn register_url(&self, url: &str, token: Option<&str>) -> reqwest::Response {
        self.register_body(serde_json::json!({ "url": url }), token).await
    }

    /// Registers what `registration` says, noting the key it's issued.
    async fn register_body(&self, registration: serde_json::Value, token: Option<&str>) -> reqwest::Response {
        let url = registration["url"].as_str().unwrap_or_default().to_owned();
        let mut req =
            palantarr_sdk::testing::client().post(format!("{}/api/v1/plugins", self.plugins)).json(&registration);
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        let answer = req.send().await.unwrap();
        let status = answer.status();
        let body = answer.bytes().await.unwrap();
        if let Ok(registered) = serde_json::from_slice::<palantarr_sdk::Registered>(&body) {
            issued_keys().lock().unwrap().insert(url, registered.key);
        }
        reqwest::Response::from(axum::http::Response::builder().status(status).body(body).unwrap())
    }
}
