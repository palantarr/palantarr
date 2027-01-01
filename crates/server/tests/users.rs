//! Users and groups through a real server: the first user is admin, groups
//! decide what each may do, and plugins are told.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Manifest, OfferedCapability,
    runtime::{Plugin, PluginError, caller},
    service,
};
use palantarr_server::{api, registry::Registry};
use reqwest::Method as M;
use serde_json::{Value, json};

fn as_user(method: reqwest::Method, url: String, user: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().request(method, url).header("X-Auth-Request-Email", user)
}

async fn status(r: reqwest::RequestBuilder) -> u16 {
    r.send().await.unwrap().status().as_u16()
}

async fn json(r: reqwest::RequestBuilder) -> Value {
    r.send().await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn the_first_user_is_admin_and_groups_decide_what_each_may_do() {
    let s = common::Server::start(None, true).await;
    let api = |p: &str| format!("{}/api/v1/{p}", s.ui);

    let ada = json(as_user(M::GET, api("me"), "ada@example.com")).await;
    assert_eq!(ada["group"], "admin");
    let bo = json(as_user(M::GET, api("me"), "bo@example.com")).await;
    assert_eq!(
        (bo["group"].as_str(), &bo["permissions"]),
        (Some("user"), &json!(["browse", "request", "own_settings", "download_media", "keep_offline"]))
    );

    // Only an admin sees and changes users.
    assert_eq!(status(as_user(M::GET, api("users"), "bo@example.com")).await, 403);
    let users = json(as_user(M::GET, api("users"), "ada@example.com")).await;
    let ids: Vec<&str> = users["users"].as_array().unwrap().iter().map(|u| u["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["ada@example.com", "bo@example.com"]);
    assert_eq!(users["users"][0]["how"], "first");
    assert_eq!(
        status(as_user(M::PUT, api("users/ada@example.com"), "bo@example.com").json(&json!({"group": "guest"}))).await,
        403
    );

    // A guest browses, and does nothing else.
    let to_guest = as_user(M::PUT, api("users/bo@example.com"), "ada@example.com").json(&json!({"group": "guest"}));
    assert_eq!(status(to_guest).await, 200);
    assert_eq!(json(as_user(M::GET, api("me"), "bo@example.com")).await["permissions"], json!(["browse"]));
    assert_eq!(status(as_user(M::GET, api("calendar"), "bo@example.com")).await, 200);
    assert_eq!(status(as_user(M::GET, api("settings"), "bo@example.com")).await, 403);

    // Never no admin; never a group that isn't one.
    let last = as_user(M::PUT, api("users/ada@example.com"), "ada@example.com").json(&json!({"group": "user"}));
    assert_eq!(status(last).await, 409);
    let wizard = as_user(M::PUT, api("users/bo@example.com"), "ada@example.com").json(&json!({"group": "wizard"}));
    assert_eq!(status(wizard).await, 422);
    let nobody = as_user(M::PUT, api("users/nobody@example.com"), "ada@example.com").json(&json!({"group": "user"}));
    assert_eq!(status(nobody).await, 404);
}

#[tokio::test]
async fn admins_named_by_the_deployment_are_locked_and_nobody_else_is_first() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(["Root@Example.com".to_owned()]);
    let ui = common::spawn(api::router(state)).await;
    let api = |p: &str| format!("{ui}/api/v1/{p}");

    // Arriving first makes nobody admin.
    assert_eq!(json(as_user(M::GET, api("me"), "ada@example.com")).await["group"], "user");
    assert_eq!(json(as_user(M::GET, api("me"), "root@example.com")).await["group"], "admin");
    let users = json(as_user(M::GET, api("users"), "root@example.com")).await;
    let root = users["users"].as_array().unwrap().iter().find(|u| u["id"] == "root@example.com").unwrap();
    assert_eq!(root["locked"], true);
    let demote = as_user(M::PUT, api("users/root@example.com"), "root@example.com").json(&json!({"group": "user"}));
    assert_eq!(status(demote).await, 409);
}

/// Remembers what the server said the caller may do.
struct Watcher(Arc<Mutex<Vec<String>>>);

#[async_trait]
impl Plugin for Watcher {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "watcher".into(),
            name: "Watcher".into(),
            version: "0".into(),
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }
    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        *self.0.lock().unwrap() = caller().map(|c| c.permissions).unwrap_or_default();
        Ok(vec![])
    }
}

#[tokio::test]
async fn plugins_are_told_what_the_user_may_do() {
    let s = common::Server::start(None, true).await;
    let seen = Arc::new(Mutex::new(vec![]));
    assert!(s.register(Watcher(seen.clone()), None).await.status().is_success());
    let calendar = |who: &'static str| as_user(reqwest::Method::GET, format!("{}/api/v1/calendar", s.ui), who).send();
    calendar("ada@example.com").await.unwrap();
    assert!(seen.lock().unwrap().contains(&"manage_users".to_owned()));
    calendar("bo@example.com").await.unwrap();
    assert_eq!(*seen.lock().unwrap(), ["browse", "request", "own_settings", "download_media", "keep_offline"]);
}

#[tokio::test]
async fn only_someone_who_manages_plugins_sees_where_they_run() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Watcher(Arc::default()), None).await.status().is_success());
    let plugins = |who: &'static str| json(as_user(reqwest::Method::GET, format!("{}/api/v1/plugins", s.ui), who));
    let ada = plugins("ada@example.com").await;
    assert!(ada[0]["url"].is_string() && ada[0]["trust"].is_object(), "{ada}");
    let bo = plugins("bo@example.com").await;
    assert_eq!((bo[0]["id"].as_str(), bo[0].get("url"), bo[0].get("trust")), (ada[0]["id"].as_str(), None, None));
}
