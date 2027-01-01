//! The Plugins page, as the registry plugin serves it, through a real
//! server: what's installed comes first with its state and how it was
//! deployed, and a plugin that has gone can be forgotten.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use palantarr_sdk::testing::eventually;
use serde_json::{Value, json};

async fn get(base: &str, who: &str, path: &str) -> (u16, Value) {
    let r =
        reqwest::Client::new().get(format!("{base}{path}")).header("X-Auth-Request-Email", who).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
}

async fn post(base: &str, who: &str, path: &str, body: Value) -> (u16, Value) {
    let r = reqwest::Client::new()
        .post(format!("{base}{path}"))
        .header("X-Auth-Request-Email", who)
        .json(&body)
        .send()
        .await
        .unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
}

fn state_of(listings: &Value, id: &str) -> String {
    listings["listings"].as_array().unwrap().iter().find(|l| l["id"] == id).unwrap()["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_plugins_page_lists_whats_installed_first() {
    let server = palantarr_stack_tests::Server::start(None, true).await;
    server.run(palantarr_plugin_registry::Registry::new()).await;
    let (admin, user) = ("ada@example.com", "bo@example.com");
    for who in [admin, user] {
        get(&server.ui, who, "/api/v1/me").await;
    }
    let listings = "/api/v1/plugins/registry/app/listings";
    let (_, first) = eventually(|| get(&server.ui, admin, listings), |r| r.0 == 200).await;
    // The registry itself is running.
    assert_eq!(state_of(&first, "registry"), "running");
    // The page is the registry's view, declared as the Plugins page.
    let (_, contributions) = get(&server.ui, admin, "/api/v1/contributions").await;
    let view = contributions["views"].as_array().unwrap().iter().find(|v| v["plugin"] == "registry").unwrap().clone();
    assert_eq!((view["plugins_page"].clone(), view["unlisted"].clone()), (json!(true), json!(true)));

    // External plugins report how they were deployed (Helm, Compose); an
    // external claim of being hosted in-process (`wasm`) is ignored.
    let serve = |id: &'static str| async move {
        let app = axum::Router::new().route(
            "/v1/manifest",
            axum::routing::get(move || async move {
                axum::Json(json!({
                    "id": id, "name": id, "version": "0.1.0", "api_version": "v1",
                    "media_types": []
                }))
            }),
        );
        palantarr_stack_tests::spawn(app).await
    };
    let register = |url: String, install: Value| {
        reqwest::Client::new()
            .post(format!("{}/api/v1/plugins", server.plugins))
            .json(&json!({ "url": url, "install": install }))
            .send()
    };
    let helm_url = serve("ext-helm").await;
    assert!(
        register(helm_url, json!({ "kind": "helm", "name": "my-ext", "namespace": "media" }))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let spoof_url = serve("ext-spoof").await;
    assert!(register(spoof_url, json!({ "kind": "wasm", "name": "ui" })).await.unwrap().status().is_success());

    let (_, now) = get(&server.ui, admin, &format!("{listings}?refresh=1")).await;
    let find = |id: &str| now["listings"].as_array().unwrap().iter().find(|l| l["id"] == id).unwrap().clone();
    assert_eq!(
        find("ext-helm")["installed"]["install"],
        json!({ "kind": "helm", "name": "my-ext", "namespace": "media" })
    );
    assert_eq!(find("ext-spoof")["installed"]["install"], Value::Null);
    // A user can't forget one.
    let forget = "/api/v1/plugins/registry/app/forget";
    assert_eq!(post(&server.ui, user, forget, json!({ "id": "ext-helm" })).await.0, 403);

    // A running plugin can't be forgotten.
    let (status, _) = post(&server.ui, admin, forget, json!({ "id": "ext-helm" })).await;
    assert_eq!(status, 422);
}

#[tokio::test]
async fn forgetting_a_missing_plugin_clears_both_the_store_and_the_doctor() {
    // Fast expiry so the external plugin goes missing inside the test; point
    // `registry` at an empty index list so no remote HTTP fetch can race the timer.
    let store = palantarr_store::Store::in_memory().await.unwrap();
    store
        .change_plugin_settings(
            "registry",
            &[palantarr_store::plugin_settings::SettingChange::Set {
                id: "indexes",
                value: json!("").to_string(),
                secret: false,
            }],
        )
        .await
        .unwrap();
    let state = palantarr_server::api::AppState::new(palantarr_server::registry::Registry::new(), store, None, true)
        .with_login_secret(palantarr_server::testing::LOGIN_SECRET);
    let server = palantarr_stack_tests::Server::with_state(state.clone()).await;
    let registry = server.run(palantarr_plugin_registry::Registry::new()).await;

    let admin = "ada@example.com";
    get(&server.ui, admin, "/api/v1/me").await;
    let listings = "/api/v1/plugins/registry/app/listings";
    eventually(|| get(&server.ui, admin, listings), |r| r.0 == 200).await;

    let app = axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(|| async {
            axum::Json(json!({
                "id": "gone-plugin", "name": "Gone", "version": "0.1.0", "api_version": "v1",
                "media_types": []
            }))
        }),
    );
    let url = palantarr_stack_tests::spawn(app).await;
    assert!(server.register_url(&url, None).await.status().is_success());

    // Loading listings records it; wait for it to expire and become not_heard.
    let (_, before) = get(&server.ui, admin, &format!("{listings}?refresh=1")).await;
    assert_eq!(state_of(&before, "gone-plugin"), "running");

    state.clock().advance(Duration::from_secs(palantarr_sdk::EXPIRE_AFTER_SECS + 1));
    // The registry plugin's heartbeat hasn't run in the time skipped: it
    // registers again so the server still routes to it.
    registry.register().await.unwrap();
    let (_, missing) = get(&server.ui, admin, &format!("{listings}?refresh=1")).await;
    assert_eq!(state_of(&missing, "gone-plugin"), "not_heard");
    let doctor_before = Value::from(palantarr_stack_tests::requests::Ui(server.ui.clone()).doctor_checks(admin).await);
    assert!(doctor_before.to_string().contains("plugin:gone-plugin"), "{doctor_before}");

    // Forgetting it from the Plugins page clears both the store and the Doctor.
    let (status, _) =
        post(&server.ui, admin, "/api/v1/plugins/registry/app/forget", json!({ "id": "gone-plugin" })).await;
    assert_eq!(status, 200);
    let (_, after) = get(&server.ui, admin, &format!("{listings}?refresh=1")).await;
    assert!(!after["listings"].as_array().unwrap().iter().any(|l| l["id"] == "gone-plugin"), "{after}");
    let doctor_after = Value::from(palantarr_stack_tests::requests::Ui(server.ui.clone()).doctor_checks(admin).await);
    assert!(!doctor_after.to_string().contains("plugin:gone-plugin"), "{doctor_after}");
}

/// Nothing is approved for the store until an admin approves it: installing
/// through it is refused, naming the permission it needs, for the app to
/// offer.
#[tokio::test]
async fn the_store_unapproved_says_what_it_needs_to_install() {
    let server = palantarr_stack_tests::Server::start(None, true).await;
    server.serve(palantarr_plugin_registry::Registry::new()).await;
    let admin = "ada@example.com";
    get(&server.ui, admin, "/api/v1/me").await;
    let (status, refused) =
        post(&server.ui, admin, "/api/v1/plugins/registry/app/install", json!({ "id": "x", "wasm": "file:///x.wasm" }))
            .await;
    assert_eq!(status, 403, "{refused}");
    assert_eq!(refused["permission"], "acts-with.manage_plugins", "{refused}");
}
