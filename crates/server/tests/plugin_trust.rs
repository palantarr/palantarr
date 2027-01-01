//! Integration tests: in-app screens for signed plugins,
//! admin per-plugin UI trust overrides, RBAC, and Doctor warnings.

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    Manifest, Section, Ui, View,
    runtime::{Plugin, PluginError},
};
use palantarr_server::{
    api::{AppState, plugin_router, router},
    registry::Registry,
};
use palantarr_store::{Store, plugin_trust::SignedBy};
use reqwest::StatusCode;
use serde_json::{Value, json};

struct DemoUiPlugin(&'static str);

#[async_trait]
impl Plugin for DemoUiPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.0.into(),
            name: self.0.into(),
            version: "0.1.0".into(),
            views: vec![View {
                id: "main".into(),
                label: self.0.into(),
                icon: None,
                section: Section::Main,
                order: 10,
                ui: Ui { module: "view.js".into(), element: "demo-view".into() },
                needs: None,
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            ..Default::default()
        }
    }
    async fn app(&self, _: palantarr_sdk::AppRequest) -> Result<Value, PluginError> {
        Ok(json!({}))
    }
}

#[tokio::test]
async fn signed_plugins_default_in_app_unsigned_default_framed_and_doctor_warns_on_unsigned_in_app() {
    let store = Store::in_memory().await.unwrap();
    let registry = Registry::new();
    let state = AppState::new(registry, store.clone(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(vec!["admin@example.com".into()])
        .with_trusted_signers(vec![palantarr_sdk::ExpectedSigner::new(
            "https://token.actions.githubusercontent.com",
            "https://github.com/palantarr/palantarr/.github/workflows/*@refs/heads/*",
        )]);
    let ui = common::spawn(router(state.clone())).await;
    let plugins_port = common::spawn(plugin_router(state.clone())).await;
    let server = common::Server { ui: ui.clone(), plugins: plugins_port };

    // Register two external plugins: one signed, one unsigned.
    assert!(server.register(DemoUiPlugin("signed-plugin"), None).await.status().is_success());
    assert!(server.register(DemoUiPlugin("unsigned-plugin"), None).await.status().is_success());

    store
        .record_plugin_signature(
            "signed-plugin",
            Some(&SignedBy {
                issuer: "https://token.actions.githubusercontent.com",
                identity: "https://github.com/palantarr/palantarr/.github/workflows/ci.yml@refs/heads/main",
                ..SignedBy::default()
            }),
            Some("sha256:abc"),
        )
        .await
        .unwrap();
    store.record_plugin_signature("unsigned-plugin", None, None).await.unwrap();

    let http = reqwest::Client::new();
    let as_admin = |r: reqwest::RequestBuilder| r.header("X-Auth-Request-Email", "admin@example.com");
    let as_user = |r: reqwest::RequestBuilder| r.header("X-Auth-Request-Email", "user@example.com");
    as_admin(http.get(format!("{ui}/api/v1/me"))).send().await.unwrap();
    as_user(http.get(format!("{ui}/api/v1/me"))).send().await.unwrap();

    // 1. Contributions: signed-plugin is in_app; unsigned-plugin is framed.
    let contrib: Value =
        as_user(http.get(format!("{ui}/api/v1/contributions"))).send().await.unwrap().json().await.unwrap();
    let in_app: Vec<&str> = contrib["in_app"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(in_app.contains(&"signed-plugin"), "{in_app:?}");
    assert!(!in_app.contains(&"unsigned-plugin"), "{in_app:?}");

    // 2. Doctor has NO unsigned-in-app warnings initially.
    let doc = common::lines(as_admin(http.get(format!("{ui}/api/v1/doctor"))).send().await.unwrap()).await;
    assert!(!doc.iter().any(|c| c["id"].as_str().is_some_and(|id| id.starts_with("unsigned-in-app:"))));

    // 3. RBAC: a regular user can't change trust.
    assert_eq!(
        as_user(http.put(format!("{ui}/api/v1/plugins/unsigned-plugin/trust")))
            .json(&json!({ "ui_mode": "in_app" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    // 4. Admin forces signed-plugin to framed -> removed from in_app.
    let resp = as_admin(http.put(format!("{ui}/api/v1/plugins/signed-plugin/trust")))
        .json(&json!({ "ui_mode": "framed" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tv: Value = resp.json().await.unwrap();
    assert_eq!(tv["signed"], true);
    assert_eq!(tv["ui_mode"], "framed");
    assert_eq!(tv["effective_in_app"], false);

    let contrib: Value =
        as_user(http.get(format!("{ui}/api/v1/contributions"))).send().await.unwrap().json().await.unwrap();
    assert!(!contrib["in_app"].as_array().unwrap().iter().any(|v| v == "signed-plugin"));

    // 5. Admin promotes unsigned-plugin to in_app -> added to in_app AND triggers amber Doctor warning!
    let resp = as_admin(http.put(format!("{ui}/api/v1/plugins/unsigned-plugin/trust")))
        .json(&json!({ "ui_mode": "in_app" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tv: Value = resp.json().await.unwrap();
    assert_eq!(tv["signed"], false);
    assert_eq!(tv["effective_in_app"], true);

    let contrib: Value =
        as_user(http.get(format!("{ui}/api/v1/contributions"))).send().await.unwrap().json().await.unwrap();
    assert!(contrib["in_app"].as_array().unwrap().iter().any(|v| v == "unsigned-plugin"));

    let doc = common::lines(as_admin(http.get(format!("{ui}/api/v1/doctor"))).send().await.unwrap()).await;
    let warn = doc.iter().find(|c| c["id"] == "unsigned-in-app:unsigned-plugin").unwrap();
    assert_eq!(warn["ok"], false);
    assert_eq!(warn["severity"], "warning");

    // 6. Resetting unsigned-plugin to default clears the Doctor warning.
    assert_eq!(
        as_admin(http.put(format!("{ui}/api/v1/plugins/unsigned-plugin/trust")))
            .json(&json!({ "ui_mode": "default" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let doc = common::lines(as_admin(http.get(format!("{ui}/api/v1/doctor"))).send().await.unwrap()).await;
    assert!(!doc.iter().any(|c| c["id"] == "unsigned-in-app:unsigned-plugin"));
}

#[tokio::test]
async fn a_signature_counts_only_from_a_signer_the_deployment_trusts() {
    // Any registry can name its own signer: signed by it, a plugin is only
    // as trusted as one that isn't signed at all.
    let store = Store::in_memory().await.unwrap();
    let state = AppState::new(Registry::new(), store.clone(), None, false).with_trusted_signers(vec![
        palantarr_sdk::ExpectedSigner::new(
            "https://token.actions.githubusercontent.com",
            "https://github.com/palantarr/palantarr/.github/workflows/*@refs/heads/*",
        ),
    ]);
    let ui = common::spawn(router(state.clone())).await;
    let server = common::Server { ui: ui.clone(), plugins: common::spawn(plugin_router(state)).await };
    assert!(server.register(DemoUiPlugin("theirs"), None).await.status().is_success());
    store
        .record_plugin_signature(
            "theirs",
            Some(&SignedBy {
                issuer: "https://token.actions.githubusercontent.com",
                identity: "https://github.com/someone-else/plugins/.github/workflows/ci.yml@refs/heads/main",
                ..SignedBy::default()
            }),
            Some("sha256:abc"),
        )
        .await
        .unwrap();

    let contrib: Value = reqwest::get(format!("{ui}/api/v1/contributions")).await.unwrap().json().await.unwrap();
    assert!(!contrib["in_app"].as_array().unwrap().iter().any(|v| v == "theirs"), "{contrib}");
    let plugins: Value = reqwest::get(format!("{ui}/api/v1/plugins")).await.unwrap().json().await.unwrap();
    let theirs = plugins.as_array().unwrap().iter().find(|p| p["id"] == "theirs").unwrap();
    let trust = &theirs["trust"];
    assert_eq!(trust["signed"], true, "it is signed: {trust}");
    assert_eq!(trust["trusted_signer"], false, "{trust}");
    assert_eq!(trust["effective_in_app"], false, "{trust}");
}
