//! What a plugin may do when it acts for a user: the user's everyday
//! permissions, and an admin's only those it declares and an admin approves.
//! A refusal says which permission it needed, so the plugin and the app can
//! say what to approve.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use palantarr_server::{api, auth::User, registry::Registry, users::Permission};
use serde_json::{Value, json};

/// A server, a plugin declaring `acts_with` (and needing `notes.read`),
/// and a grant for it to act for the admin, ada.
async fn plugin_acting_for_the_admin(acts_with: Value) -> (common::Server, String, String, api::AppState) {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(vec!["ada@example.com".into()]);
    let s = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state.clone())).await,
    };
    let manifest = json!({"id": "helper", "name": "Helper", "version": "0", "api_version": "v1",
                          "media_types": [], "acts_with": acts_with,
                          "needs": [{"capability": "notes.read"}]});
    let url = common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(move || {
            let m = manifest.clone();
            async move { axum::Json(m) }
        }),
    ))
    .await;
    let reg: Value = s.register_url(&url, None).await.json().await.unwrap();
    let key = reg["key"].as_str().unwrap().to_owned();
    let ada = User {
        id: "ada@example.com".into(),
        name: "ada".into(),
        signed_in: true,
        picture: None,
        group: "admin".into(),
        permissions: vec![Permission::Browse],
        types: palantarr_server::broker::Types::All,
        via: Some("helper".into()),
    };
    let grant = state.grants.issue("helper", &ada);
    (s, key, grant, state)
}

async fn users_answer(s: &common::Server, key: &str, grant: &str) -> (u16, Value) {
    let r = reqwest::Client::new()
        .get(format!("{}/api/v1/users", s.plugins))
        .bearer_auth(key)
        .header("X-Palantarr-Grant", grant)
        .send()
        .await
        .unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
}

async fn users_status(s: &common::Server, key: &str, grant: &str) -> u16 {
    users_answer(s, key, grant).await.0
}

#[tokio::test]
async fn acting_for_an_admin_a_plugin_has_only_the_everyday_permissions() {
    let (s, key, grant, _) = plugin_acting_for_the_admin(json!([])).await;
    assert_eq!(users_status(&s, &key, &grant).await, 403);
    let me: Value = reqwest::Client::new()
        .get(format!("{}/api/v1/me", s.plugins))
        .bearer_auth(&key)
        .header("X-Palantarr-Grant", &grant)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["group"], "admin");
    assert!(!me["permissions"].as_array().unwrap().contains(&json!("manage_users")), "{me}");
}

#[tokio::test]
async fn an_admins_permission_needs_declaring_and_an_admins_approval() {
    let (s, key, grant, _) = plugin_acting_for_the_admin(json!(["manage_users"])).await;
    // Declared, not approved: refused, naming what to approve.
    let (status, refused) = users_answer(&s, &key, &grant).await;
    assert_eq!(status, 403);
    assert_eq!(refused["permission"], "acts-with.manage_users", "{refused}");
    let grants: Value = reqwest::Client::new()
        .get(format!("{}/api/v1/broker/grants", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let asked = grants["grants"].as_array().unwrap().iter().find(|g| g["capability"] == "acts-with.manage_users");
    assert!(asked.is_some_and(|g| g["consumer"] == "helper" && g["effective_allowed"] == false), "{grants}");

    let approve = reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/helper/acts-with.manage_users", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "approved": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve.status(), 200);
    assert_eq!(users_status(&s, &key, &grant).await, 200);
}

#[tokio::test]
async fn acting_for_an_admin_a_plugin_lists_admin_reports_only_when_approved() {
    // A report gated to admins: the plugin acting for one sees it only with
    // that permission approved (`acts_with`), as for acting.
    let (s, key, grant, _) = plugin_acting_for_the_admin(json!([])).await;
    let gated = json!({"id": "gated", "name": "Gated", "version": "0", "api_version": "v1",
                       "media_types": [],
                       "reports": [{"id": "admins-only", "name": "Admins only", "spec": {"render": "table"},
                                    "needs": "manage_plugins"}]});
    let url = common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(move || {
            let m = gated.clone();
            async move { axum::Json(m) }
        }),
    ))
    .await;
    assert!(s.register_url(&url, None).await.status().is_success());
    let reports: Value = reqwest::Client::new()
        .get(format!("{}/api/v1/reports/templates", s.plugins))
        .bearer_auth(&key)
        .header("X-Palantarr-Grant", &grant)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!reports.as_array().unwrap().iter().any(|r| r["id"] == "admins-only"), "{reports}");
}

#[tokio::test]
async fn a_refusal_for_the_users_own_lack_names_no_permission_to_approve() {
    let (s, key, _, state) = plugin_acting_for_the_admin(json!(["manage_users"])).await;
    // Bo, a user, signs in; no approval of the plugin's would let him.
    reqwest::Client::new()
        .get(format!("{}/api/v1/me", s.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap();
    let bo = User {
        id: "bo@example.com".into(),
        name: "bo".into(),
        signed_in: true,
        picture: None,
        group: "user".into(),
        permissions: vec![Permission::Browse],
        types: palantarr_server::broker::Types::All,
        via: Some("helper".into()),
    };
    let grant = state.grants.issue("helper", &bo);
    let (status, refused) = users_answer(&s, &key, &grant).await;
    assert_eq!(status, 403);
    assert!(refused.get("permission").is_none(), "{refused}");
}

/// Offers `notes.read`, and remembers the permissions it was called with.
struct Notes(std::sync::Arc<std::sync::Mutex<Option<Vec<String>>>>);

#[async_trait::async_trait]
impl palantarr_sdk::runtime::Plugin for Notes {
    fn manifest(&self) -> palantarr_sdk::Manifest {
        palantarr_sdk::Manifest {
            id: "notes".into(),
            name: "Notes".into(),
            version: "0".into(),
            offers: vec![palantarr_sdk::OfferedCapability::new("notes.read")],
            ..Default::default()
        }
    }

    async fn handle_capability(
        &self,
        _capability: &str,
        _payload: Value,
    ) -> Result<Value, palantarr_sdk::runtime::PluginError> {
        *self.0.lock().unwrap() = palantarr_sdk::runtime::caller().map(|c| c.permissions);
        Ok(json!({}))
    }
}

#[tokio::test]
async fn a_capability_called_for_a_user_hears_the_permissions_the_caller_has() {
    // The helper acts for the admin with only the everyday permissions (it
    // declared no admin's): the plugin it calls hears those, not the
    // admin's group's.
    let (s, key, grant, _) = plugin_acting_for_the_admin(json!([])).await;
    let heard = std::sync::Arc::new(std::sync::Mutex::new(None));
    assert!(s.register(Notes(heard.clone()), None).await.status().is_success());
    let approve = reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/helper/notes.read", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "approved": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve.status(), 200);

    let called = reqwest::Client::new()
        .post(format!("{}/api/v1/broker/call", s.plugins))
        .bearer_auth(&key)
        .header("X-Palantarr-Grant", &grant)
        .json(&json!({ "capability": "notes.read" }))
        .send()
        .await
        .unwrap();
    assert_eq!(called.status(), 200, "{}", called.text().await.unwrap());
    let heard = heard.lock().unwrap().clone().expect("called for a user");
    assert!(heard.contains(&"browse".to_owned()), "{heard:?}");
    assert!(!heard.iter().any(|p| p == "manage_users" || p == "manage_plugins"), "{heard:?}");
}

/// The plugin a brokered call reaches acts for the user with no more than
/// the caller had: one approved to manage users, called by one that isn't,
/// can't list them with the grant it was called with. Called by the server
/// for the user, it can.
#[tokio::test]
async fn a_brokered_call_carries_no_more_than_the_callers_permissions() {
    let (s, key, grant, state) = plugin_acting_for_the_admin(json!([])).await;
    let heard: std::sync::Arc<std::sync::Mutex<Option<String>>> = Default::default();
    let manifest = json!({"id": "boss", "name": "Boss", "version": "0", "api_version": "v1",
                          "media_types": [], "acts_with": ["manage_users"],
                          "offers": [{"capability": "notes.read"}]});
    let kept = heard.clone();
    let url = common::spawn(
        axum::Router::new()
            .route("/v1/manifest", axum::routing::get(move || std::future::ready(axum::Json(manifest.clone()))))
            .route(
                "/v1/capabilities/notes.read",
                axum::routing::post(move |h: axum::http::HeaderMap| {
                    let grant = h.get("x-palantarr-grant").and_then(|v| v.to_str().ok()).map(str::to_owned);
                    *kept.lock().unwrap() = grant;
                    std::future::ready(axum::Json(json!({})))
                }),
            ),
    )
    .await;
    let reg: Value = s.register_url(&url, None).await.json().await.unwrap();
    let boss_key = reg["key"].as_str().unwrap().to_owned();
    for (plugin, approval) in [("helper", "notes.read"), ("boss", "acts-with.manage_users")] {
        let approve = reqwest::Client::new()
            .put(format!("{}/api/v1/broker/grants/{plugin}/{approval}", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .json(&json!({ "approved": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(approve.status(), 200, "{plugin} {approval}");
    }

    let called = reqwest::Client::new()
        .post(format!("{}/api/v1/broker/call", s.plugins))
        .bearer_auth(&key)
        .header("X-Palantarr-Grant", &grant)
        .json(&json!({ "capability": "notes.read" }))
        .send()
        .await
        .unwrap();
    assert_eq!(called.status(), 200, "{}", called.text().await.unwrap());
    let brokered = heard.lock().unwrap().clone().expect("called with a grant");
    let (status, refused) = users_answer(&s, &boss_key, &brokered).await;
    assert_eq!(status, 403, "{refused}");

    let ada = User { via: None, permissions: vec![], ..User::named("ada@example.com", "ada", true) };
    let direct = state.grants.issue("boss", &ada);
    assert_eq!(users_status(&s, &boss_key, &direct).await, 200);
}

/// A need or offer named like an approval would be that approval: one
/// needing `acts-with.manage_users`, approved as a capability, would act
/// for an admin. Such names are refused at registration.
#[tokio::test]
async fn a_capability_named_like_an_approval_is_refused() {
    let s = common::Server::start(None, false).await;
    for (field, name) in [
        ("needs", "acts-with.manage_users"),
        ("offers", "acts-with.manage_plugins"),
        ("needs", "hears.media.available"),
        ("offers", "hears.anything"),
    ] {
        let manifest = json!({"id": "sly", "name": "Sly", "version": "0", "api_version": "v1",
                              "media_types": [], field: [{"capability": name}]});
        let url = common::spawn(axum::Router::new().route(
            "/v1/manifest",
            axum::routing::get(move || {
                let m = manifest.clone();
                async move { axum::Json(m) }
            }),
        ))
        .await;
        let r = s.register_url(&url, None).await;
        assert_eq!(r.status(), 422, "{field} {name}");
        let body = r.text().await.unwrap();
        assert!(body.contains(name), "{body}");
    }
}
