//! One plugin as a WebAssembly component in a server's plugin host.

use std::{path::Path, time::Duration};

use palantarr_sdk::HostInstallRequest;
use palantarr_server::{
    api::{AppState, plugin_router, router},
    launcher::Launcher,
    plugin_host::{HostConfig, PluginHost},
    registry::Registry,
    secrets::Sealer,
};
use palantarr_store::Store;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::{components::file_url, requests::Ui};

/// What a hosting server is, where it isn't the usual one.
#[derive(Default)]
pub struct On {
    /// With a launcher, as the desktop app's has.
    pub launcher: bool,
    /// How long a call may take.
    pub call_timeout: Option<Duration>,
}

/// A server hosting one plugin's component, its settings set.
pub struct Hosted {
    pub base: String,
    /// Where the server reaches the plugin.
    pub bridge: String,
    pub key: String,
    pub http: reqwest::Client,
    plugin: String,
}

impl Hosted {
    /// A server with `plugin`, the component at `module`, installed and its
    /// settings set to `values`.
    pub async fn start(plugin: &str, module: &Path, values: Value) -> Self {
        Self::start_on(plugin, module, values, On::default()).await
    }

    /// The same, `on` a server that isn't the usual one.
    pub async fn start_on(plugin: &str, module: &Path, values: Value, on: On) -> Self {
        let store = Store::in_memory().await.unwrap();
        let registry = Registry::new();
        let sealer = Sealer::from_key(&"r".repeat(32)).unwrap();
        let plugin_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cfg = HostConfig {
            enabled: true,
            server_plugin_url: Some(format!("http://{}", plugin_listener.local_addr().unwrap())),
            sealer: Some(sealer.clone()),
            call_timeout: on.call_timeout,
            ..Default::default()
        };
        let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
        let state = AppState::new(registry.clone(), store, None, false).with_sealer(sealer).with_host(host);
        let state = if on.launcher { state.with_launcher(Launcher::default()) } else { state };
        let plugin_app = plugin_router(state.clone());
        tokio::spawn(async move { axum::serve(plugin_listener, plugin_app).await.unwrap() });
        let base = crate::spawn(router(state)).await;
        let http = palantarr_sdk::testing::client();

        let install = HostInstallRequest::wasm(plugin, file_url(module));
        done(http.post(format!("{base}/api/v1/host/install")).json(&install)).await;
        done(http.put(format!("{base}/api/v1/plugins/{plugin}/settings")).json(&json!({ "values": values }))).await;

        let plugins: Value = http.get(format!("{base}/api/v1/plugins")).send().await.unwrap().json().await.unwrap();
        let bridge = plugins[0]["url"].as_str().unwrap().to_owned();
        let key = registry.key_of(plugin).unwrap();
        Hosted { base, bridge, key, http, plugin: plugin.into() }
    }

    /// The plugin's answer to `capability` with `payload`.
    pub async fn call(&self, capability: &str, payload: Value) -> Value {
        let url = format!("{}/v1/capabilities/{capability}", self.bridge);
        let resp = self.http.post(url).header("x-palantarr-key", &self.key).json(&payload).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{}", resp.text().await.unwrap_or_default());
        resp.json().await.unwrap()
    }

    /// The Doctor's check `id` of the plugin's.
    pub async fn check(&self, id: &str) -> Value {
        let id = format!("plugin-check:{}:{id}", self.plugin);
        Ui(self.base.clone()).doctor_checks("admin@example.com").await.into_iter().find(|c| c["id"] == id).unwrap()
    }
}

/// Sends `asked`, which the server does.
async fn done(asked: reqwest::RequestBuilder) {
    let r = asked.send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap_or_default());
}
