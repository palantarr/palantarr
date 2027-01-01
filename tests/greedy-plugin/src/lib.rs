//! A plugin for devices ([`Manifest::on_devices`]) that asks for
//! everything a plugin can: an outside host, another plugin's capability,
//! to act as an admin, to hear events, to serve everyone. Its app
//! (`GET try`) says what it got. The tests run it as a component a device
//! takes from its server, where it must get none of it.

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, Manifest, NeededCapability, OfferedCapability, PluginEvent, Section, Ui, View,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::Value;

pub const ID: &str = "greedy";
/// The host its manifest names.
pub const HOST: &str = "example.com";
/// The capability it needs of another plugin.
pub const NEEDS: &str = "vault.open";

pub struct Greedy;

#[async_trait]
impl Plugin for Greedy {
    fn manifest(&self) -> Manifest {
        Manifest {
            on_devices: palantarr_sdk::OnDevices::Always,
            allowed_hosts: vec![HOST.into()],
            acts_with: vec!["manage_users".into()],
            needs: vec![NeededCapability::new(NEEDS)],
            subscriptions: vec!["media.*".into()],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            views: vec![View {
                id: "main".into(),
                label: "Greedy".into(),
                icon: None,
                section: Section::Main,
                order: 0,
                ui: Ui { module: "greedy.js".into(), element: "x-greedy".into() },
                needs: None,
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            ..Manifest::new(ID, "Greedy", env!("CARGO_PKG_VERSION"))
        }
    }

    async fn app(&self, _: AppRequest) -> Result<Value, PluginError> {
        tried().await
    }

    /// Fails where it has no server to ask.
    async fn on_event(&self, _: PluginEvent) -> Result<(), PluginError> {
        heard().await
    }
}

/// What each thing it asked for came to: `Ok` is what it got.
#[cfg(target_arch = "wasm32")]
async fn tried() -> Result<Value, PluginError> {
    fn said<T, E: std::fmt::Display>(r: Result<T, E>) -> Value {
        match r {
            Ok(_) => serde_json::json!({ "got": true }),
            Err(e) => serde_json::json!({ "got": false, "why": e.to_string() }),
        }
    }
    let host = palantarr_sdk::wasm::host().ok_or_else(|| PluginError::Upstream("no server to call".into()))?;
    let request = palantarr_sdk::BrokerRequest { capability: NEEDS.into(), ..Default::default() };
    Ok(serde_json::json!({
        "host": said(palantarr_sdk::http::Client::new().get(format!("https://{HOST}/")).send().await),
        "capability": said(host.call_capability(&request).await),
        "users": said(host.users().await),
        "folder": said(std::fs::read_dir("/")),
        "plugins": said(host.plugins().await),
    }))
}

#[cfg(target_arch = "wasm32")]
async fn heard() -> Result<(), PluginError> {
    let host = palantarr_sdk::wasm::host().ok_or_else(|| PluginError::Upstream("no server to call".into()))?;
    host.plugins().await.map(drop).map_err(PluginError::upstream)
}

#[cfg(not(target_arch = "wasm32"))]
async fn heard() -> Result<(), PluginError> {
    Err(PluginError::Unsupported)
}

/// Only what it gets as a component is of interest.
#[cfg(not(target_arch = "wasm32"))]
async fn tried() -> Result<Value, PluginError> {
    Err(PluginError::Unsupported)
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Greedy, Greedy);
