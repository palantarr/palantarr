//! Servers with their plugin hosts, one of them a device's that keeps a copy
//! of the other.

use std::path::{Path, PathBuf};

use palantarr_server::{
    api::{AppState, plugin_router, router},
    follow::{self, Follow},
    offline,
    plugin_host::{HostConfig, PluginHost},
    plugin_tokens::PluginTokens,
    registry::Registry,
    signing::SignaturePolicy,
};
use palantarr_store::Store;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

use crate::components::file_url;

/// Any free port.
pub const ANYWHERE: &str = "127.0.0.1:0";

/// What a server's UI port is served by, its own: gone, the port and every
/// connection to it are too.
struct Serving(Option<tokio::runtime::Runtime>);

impl Serving {
    /// `state`'s UI port at `addr`, and its address.
    fn of(state: &AppState, addr: &str) -> (String, Serving) {
        let listener = std::net::TcpListener::bind(addr).unwrap();
        listener.set_nonblocking(true).unwrap();
        let ui = format!("http://{}", listener.local_addr().unwrap());
        let app = router(state.clone());
        let serving = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        serving.spawn(
            async move { axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await.unwrap() },
        );
        (ui, Serving(Some(serving)))
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if let Some(running) = self.0.take() {
            running.shutdown_background();
        }
    }
}

/// A server with its plugin host, stopped when told to.
pub struct Running {
    pub ui: String,
    pub state: AppState,
    serving: Serving,
}

impl Running {
    /// Its data in `dir`; following `follows`, as a device does.
    pub async fn start(dir: &Path, follows: Option<&str>, sig_policy: SignaturePolicy) -> Running {
        Running::start_on(dir, follows, sig_policy, false, ANYWHERE).await
    }

    /// Started again after [`Running::stop`], at the address it had.
    pub async fn again(dir: &Path, ui: &str) -> Running {
        Running::start_on(dir, None, SignaturePolicy::Auto, false, ui.strip_prefix("http://").unwrap()).await
    }

    /// The same, on a device that `hides` other programs' files or doesn't.
    /// Its UI port at `addr`.
    pub async fn start_on(
        dir: &Path,
        follows: Option<&str>,
        sig_policy: SignaturePolicy,
        hides: bool,
        addr: &str,
    ) -> Running {
        let store = Store::open(dir).await.unwrap();
        let registry = Registry::new();
        let plugins = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cfg = HostConfig {
            enabled: true,
            data_dir: Some(dir.to_owned()),
            server_plugin_url: Some(format!("http://{}", plugins.local_addr().unwrap())),
            sig_policy,
            follows: follows.map(str::to_owned),
            ..Default::default()
        };
        let host = PluginHost::start(cfg, registry.clone(), store.clone()).await.unwrap();
        let mut state = AppState::new(registry, store, Some(PluginTokens::new("a test's")), false).with_host(host);
        if let Some(server) = follows {
            let kept = Follow::new(server, "default").keeping_in(dir, offline::ART_CACHE_DEFAULT).unwrap();
            state = state.following(kept.hiding_others_files(hides));
        }
        let plugin_api = plugin_router(state.clone());
        tokio::spawn(async move { axum::serve(plugins, plugin_api).await.unwrap() });
        let (ui, serving) = Serving::of(&state, addr);
        Running { ui, state, serving }
    }

    /// A server with `plugins`, each its id and component.
    pub async fn server(dir: &Path, plugins: &[(&str, PathBuf)]) -> Running {
        let there = Running::start(dir, None, SignaturePolicy::Auto).await;
        for (id, module) in plugins {
            there.install(id, module).await;
        }
        there
    }

    /// A device following `there`, its first pass done.
    pub async fn device(dir: &Path, there: &str) -> Running {
        let here = Running::start(dir, Some(there), SignaturePolicy::Auto).await;
        here.pass().await;
        here
    }

    /// Installs `plugin`, the component at `module`.
    pub async fn install(&self, plugin: &str, module: &Path) {
        let r = Client::new().post(format!("{}/api/v1/host/install", self.ui));
        let r = r.json(&json!({ "id": plugin, "wasm": file_url(module) })).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{plugin}: {}", r.text().await.unwrap());
    }

    /// One pass, and what it set going done.
    pub async fn pass(&self) {
        follow::pass(&self.state).await;
        self.state.follows.as_ref().unwrap().modules_settled().await;
    }

    /// What its API answers at `path`.
    pub async fn get(&self, path: &str) -> Value {
        let r = reqwest::get(format!("{}/api/v1/{path}", self.ui)).await.unwrap();
        assert!(r.status().is_success(), "{path}: {}", r.status());
        r.json().await.unwrap()
    }

    /// What the device says of the plugins it takes.
    pub async fn taken(&self) -> Value {
        self.get("sync/status").await["plugins"].clone()
    }

    /// Each hosted plugin here: its id, digest and who put it here.
    pub async fn hosted(&self) -> Vec<(String, String, String)> {
        let host = self.get("host").await;
        let text = |p: &Value, k: &str| p[k].as_str().unwrap().to_owned();
        let plugins = host["plugins"].as_array().unwrap().iter();
        plugins.map(|p| (text(p, "id"), text(p, "sha256"), text(p, "managed_by"))).collect()
    }

    /// The ids of the plugins hosted here.
    pub async fn ids(&self) -> Vec<String> {
        self.hosted().await.into_iter().map(|(id, ..)| id).collect()
    }

    /// No longer there.
    pub async fn stop(self) {
        drop(self.serving);
        self.state.store.close().await;
    }
}
