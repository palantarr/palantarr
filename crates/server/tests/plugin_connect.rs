//! The origins a plugin's screens may reach (`Manifest::connect`): passed on
//! to the app only for a plugin signed by a signer the deployment trusts (or
//! built in), never for one that isn't, so an unsigned plugin's framed screen keeps no network.

mod common;

use async_trait::async_trait;
use palantarr_sdk::{Manifest, runtime::Plugin};
use palantarr_server::api::{AppState, plugin_router, router};
use palantarr_store::plugin_trust::SignedBy;
use serde_json::{Value, json};

struct Reaching(&'static str);

#[async_trait]
impl Plugin for Reaching {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.0.into(),
            name: self.0.into(),
            version: "0.1.0".into(),
            connect: vec!["https://models.example".into()],
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn only_a_signed_plugins_declared_origins_reach_the_app() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state = AppState::new(palantarr_server::registry::Registry::new(), store.clone(), None, false)
        .with_trusted_signers(vec![palantarr_sdk::ExpectedSigner::new("https://issuer", "https://identity")]);
    let server = common::Server {
        ui: common::spawn(router(state.clone())).await,
        plugins: common::spawn(plugin_router(state)).await,
    };
    assert!(server.register(Reaching("signed-plugin"), None).await.status().is_success());
    assert!(server.register(Reaching("unsigned-plugin"), None).await.status().is_success());
    store
        .record_plugin_signature(
            "signed-plugin",
            Some(&SignedBy { issuer: "https://issuer", identity: "https://identity", ..SignedBy::default() }),
            Some("sha256:a"),
        )
        .await
        .unwrap();
    store.record_plugin_signature("unsigned-plugin", None, None).await.unwrap();

    let c: Value = reqwest::get(format!("{}/api/v1/contributions", server.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(c["connect"], json!({ "signed-plugin": ["https://models.example"] }), "{c}");

    // The plugins page shows what each declares, signed or not, for an admin to see.
    let plugins: Value = reqwest::get(format!("{}/api/v1/plugins", server.ui)).await.unwrap().json().await.unwrap();
    let declared = plugins.as_array().unwrap().iter().find(|p| p["id"] == "unsigned-plugin").unwrap();
    assert_eq!(declared["connect"], json!(["https://models.example"]));
}
