//! Real plugins through a real server, in one process: each plugin served on
//! its own loopback port and registered like any outside plugin. The
//! server's own tests use fakes; a plugin's behaviour through the server is
//! tested here.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

pub mod components;
pub mod contract;
#[cfg(feature = "plugin-host")]
pub mod devices;
#[cfg(feature = "plugin-host")]
pub mod hosted;
pub mod managers;
pub mod requests;

use std::sync::Arc;

use palantarr_sdk::{
    Manifest,
    runtime::{self, Plugin},
};
use palantarr_server::{api, registry::Registry};

/// Whether a `/plugins` listing has every one of `ids`.
pub fn lists(plugins: &serde_json::Value, ids: &[&str]) -> bool {
    plugins.as_array().is_some_and(|p| ids.iter().all(|id| p.iter().any(|p| p["id"] == *id)))
}

/// Serves `router` on a free local port; its base URL. As from behind the
/// login: a request with no login secret gets the tests' own.
pub async fn spawn(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = palantarr_server::testing::behind_login(router);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

/// A server: its UI port, its plugin port, and its state.
pub struct Server {
    pub ui: String,
    pub plugins: String,
    pub state: api::AppState,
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
        Server::with_state(state).await
    }

    /// A server over `state` (a store or host of the test's own).
    pub async fn with_state(state: api::AppState) -> Server {
        let state = state.with_login_secret(palantarr_server::testing::LOGIN_SECRET);
        Server {
            ui: spawn(api::router(state.clone())).await,
            plugins: spawn(api::plugin_router(state.clone())).await,
            state,
        }
    }

    /// Runs `plugin` as its own service, registered with this server, with
    /// what it declares (acting permissions, capabilities it needs, events it
    /// hears) approved,
    /// as an admin would.
    pub async fn run<P: Plugin>(&self, plugin: P) -> runtime::Host {
        self.approve(&plugin.manifest()).await;
        self.serve(plugin).await
    }

    /// Approves what `manifest` declares (acting permissions, capabilities
    /// it needs, events it hears), as an admin would.
    pub async fn approve(&self, manifest: &Manifest) {
        for grant in palantarr_server::broker::asked(manifest) {
            self.state.store.set_capability_grant(&manifest.id, &grant, Some(true)).await.unwrap();
        }
    }

    /// Runs `plugin` as its own service, registered with this server, with
    /// nothing approved: as a deployment's default plugin starts.
    pub async fn serve<P: Plugin>(&self, plugin: P) -> runtime::Host {
        let id = plugin.manifest().id;
        let served = runtime::bind().await.unwrap().serve(plugin, &self.plugins, None);
        served.host.register().await.unwrap_or_else(|e| panic!("{id} didn't register: {e}"));
        served.host
    }

    /// Serves `plugin` and registers it on the plugin port (a fake, as the
    /// server's own tests do).
    pub async fn register<P: Plugin>(&self, plugin: P, token: Option<&str>) -> reqwest::Response {
        let url = spawn(runtime::router(Arc::new(plugin))).await;
        self.register_url(&url, token).await
    }

    pub async fn register_url(&self, url: &str, token: Option<&str>) -> reqwest::Response {
        let mut req = palantarr_sdk::testing::client()
            .post(format!("{}/api/v1/plugins", self.plugins))
            .json(&serde_json::json!({ "url": url }));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        req.send().await.unwrap()
    }
}
