//! Custom frontends (portals) end-to-end: premade discovery from plugins,
//! one-click enable/clone, CRUD & RBAC, `allowed_groups`, per-group lock-in,
//! server-enforced scope on out-of-scope routes, and branding/theme overrides.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    Manifest, MediaType, OfferedCapability, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

struct OtherPlugin;

#[async_trait]
impl Plugin for OtherPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "other".into(),
            name: "Other".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::SEARCH)],
            ..Default::default()
        }
    }
    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(vec![])
    }
    async fn app(&self, _: palantarr_sdk::AppRequest) -> Result<Value, PluginError> {
        Ok(json!({ "secret": true }))
    }
}

/// A plugin offering a premade frontend of its one screen, for those who may
/// request.
struct Desk;

#[async_trait]
impl Plugin for Desk {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "requests".into(),
            name: "Requests".into(),
            version: "1.0.0".into(),
            views: vec![palantarr_sdk::View {
                id: "requests".into(),
                label: "Requests".into(),
                ui: palantarr_sdk::Ui { module: "requests.js".into(), element: "desk-requests".into() },
                icon: None,
                section: palantarr_sdk::Section::Main,
                order: 0,
                needs: Some("request".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            frontends: vec![palantarr_sdk::PremadeFrontend {
                id: "requests-portal".into(),
                name: "Requests".into(),
                description: None,
                default_slug: "requests".into(),
                views: vec![palantarr_sdk::FrontendViewRef { plugin: "requests".into(), view: "requests".into() }],
                widgets: vec![],
                allow_search: true,
                hide_sidebar: true,
                large: true,
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    async fn app(&self, _: palantarr_sdk::AppRequest) -> Result<Value, PluginError> {
        Ok(json!({ "requests": [] }))
    }
}

/// The UI's API, as a user: each call's status and any JSON answer.
#[derive(Clone)]
struct Api {
    ui: String,
    http: reqwest::Client,
}

impl Api {
    async fn send(req: reqwest::RequestBuilder) -> (u16, Value) {
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
    }

    /// `fe`: the frontend it's asked from.
    async fn get(&self, path: &str, who: &str, fe: Option<&str>) -> (u16, Value) {
        let mut req = self.http.get(format!("{}/api/v1/{path}", self.ui)).header("X-Auth-Request-Email", who);
        if let Some(slug) = fe {
            req = req.header("X-Palantarr-Frontend", slug);
        }
        Self::send(req).await
    }

    async fn post(&self, path: &str, who: &str, body: Value) -> (u16, Value) {
        Self::send(self.http.post(format!("{}/api/v1/{path}", self.ui)).header("X-Auth-Request-Email", who).json(&body))
            .await
    }

    async fn put(&self, path: &str, who: &str, body: Value) -> (u16, Value) {
        Self::send(self.http.put(format!("{}/api/v1/{path}", self.ui)).header("X-Auth-Request-Email", who).json(&body))
            .await
    }

    async fn delete(&self, path: &str, who: &str) -> (u16, Value) {
        Self::send(self.http.delete(format!("{}/api/v1/{path}", self.ui)).header("X-Auth-Request-Email", who)).await
    }

    /// The slugs of the frontends kept, as the admin `who` lists them.
    async fn slugs(&self, who: &str) -> Vec<String> {
        let (st, list) = self.get("frontends", who, None).await;
        assert_eq!(st, 200, "{list}");
        list["frontends"].as_array().unwrap().iter().map(|f| f["slug"].as_str().unwrap().to_owned()).collect()
    }
}

#[tokio::test]
async fn custom_frontends_premade_crud_locks_scope_and_branding_overrides() {
    let server = common::Server::start(None, true).await;
    assert!(server.register(Desk, None).await.status().is_success());
    assert!(server.register(OtherPlugin, None).await.status().is_success());

    let http = reqwest::Client::new();
    let api = Api { ui: server.ui.clone(), http: http.clone() };

    // ada = admin, bo = user.
    api.get("me", "ada@example.com", None).await;
    api.get("me", "bo@example.com", None).await;

    // Wait for the desk's premade frontend.
    palantarr_sdk::testing::eventually(
        || api.get("frontends", "ada@example.com", None),
        |(st, list)| {
            *st == 200
                && list["premade"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|p| p["plugin"] == "requests" && p["id"] == "requests-portal"))
        },
    )
    .await;

    // 1. RBAC: non-admin gets 403 on admin endpoints.
    assert_eq!(api.get("frontends", "bo@example.com", None).await.0, 403);
    assert_eq!(api.post("frontends/premade/requests/requests-portal", "bo@example.com", json!({})).await.0, 403);

    // 2. One-click enable & clone of the premade Requests frontend.
    let (st_en, enabled) = api.post("frontends/premade/requests/requests-portal", "ada@example.com", json!({})).await;
    assert_eq!(st_en, 201, "{enabled}");
    assert_eq!(enabled["slug"], "requests");
    assert_eq!(enabled["allow_search"], true);
    assert_eq!(enabled["large"], true, "a premade's large type comes with it");

    // Idempotent enable returns the existing frontend.
    let (st_idem, same) = api.post("frontends/premade/requests/requests-portal", "ada@example.com", json!({})).await;
    assert_eq!(st_idem, 200, "{same}");
    assert_eq!(same["slug"], "requests");

    // Clone creates a second independent copy (`requests-2`), then delete it.
    let (st_cl, cloned) =
        api.post("frontends/premade/requests/requests-portal", "ada@example.com", json!({ "clone": true })).await;
    assert_eq!(st_cl, 201, "{cloned}");
    assert_eq!(cloned["slug"], "requests-2");
    let del_res = http
        .delete(format!("{}/api/v1/frontends/requests-2", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(del_res.status().as_u16(), 204);

    // 3. Reserved & duplicate slug validation.
    assert_eq!(api.post("frontends", "ada@example.com", json!({ "slug": "api", "name": "Bad" })).await.0, 400);
    assert_eq!(api.post("frontends", "ada@example.com", json!({ "slug": "requests", "name": "Dup" })).await.0, 409);

    // 4. `allowed_groups` + branding/theme overrides on `requests` frontend.
    let (st_upd, _) = api
        .put(
            "frontends/requests",
            "ada@example.com",
            json!({
                "allowed_groups": ["guest"],
                "branding": { "app_name": "Requests Desk", "theme": "dark" }
            }),
        )
        .await;
    assert_eq!(st_upd, 200);
    // `bo` (in `user` group) is forbidden while `allowed_groups` is `["guest"]`.
    assert_eq!(api.get("frontends/requests/bootstrap", "bo@example.com", None).await.0, 403);

    // Allow `user` group and lock `user` group into `requests`.
    assert_eq!(api.put("frontends/requests", "ada@example.com", json!({ "allowed_groups": ["user"] })).await.0, 200);
    // Cannot lock the admin group.
    assert_eq!(
        api.put(
            "frontends/locks",
            "ada@example.com",
            json!({ "locks": [{ "group": "admin", "frontend_slug": "requests" }] })
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api.put(
            "frontends/locks",
            "ada@example.com",
            json!({ "locks": [{ "group": "user", "frontend_slug": "requests" }] })
        )
        .await
        .0,
        200
    );

    // 5. `GET /api/v1/me` reports `locked_frontend` for locked non-admin, never for admin.
    let (_, bo_me) = api.get("me", "bo@example.com", None).await;
    assert_eq!(bo_me["locked_frontend"], "requests");
    let (_, ada_me) = api.get("me", "ada@example.com", None).await;
    assert!(ada_me.get("locked_frontend").is_none());

    // 6. Bootstrap returns only permitted views + resolved branding & theme overrides.
    let (st_boot, boot) = api.get("frontends/requests/bootstrap", "bo@example.com", None).await;
    assert_eq!(st_boot, 200, "{boot}");
    assert_eq!(boot["branding"]["app_name"], "Requests Desk");
    assert_eq!(boot["theme"], "dark");
    assert_eq!(boot["allow_search"], true);
    assert_eq!(boot["large"], true);
    let views = boot["views"].as_array().unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0]["plugin"], "requests");
    assert_eq!(views[0]["id"], "requests");

    // 7. Server-enforced scope: locked user `bo` can use search & requests,
    //    but is refused (403) on library, calendar, doctor, and out-of-scope plugins.
    assert_eq!(api.get("search?q=test", "bo@example.com", None).await.0, 200);
    assert_eq!(api.get("plugins/requests/app/mine", "bo@example.com", None).await.0, 200);
    assert_eq!(api.get("library/page", "bo@example.com", None).await.0, 403);
    assert_eq!(api.get("calendar", "bo@example.com", None).await.0, 403);
    assert_eq!(api.get("doctor", "bo@example.com", None).await.0, 403);
    assert_eq!(api.get("plugins/other/app/secret", "bo@example.com", None).await.0, 403);

    // Explicit `X-Palantarr-Frontend: requests` header enforces scope even for unlocked users.
    assert_eq!(api.get("library/page", "ada@example.com", Some("requests")).await.0, 403);
    assert_eq!(api.get("doctor", "ada@example.com", Some("requests")).await.0, 403);
    assert_eq!(api.get("search?q=test", "ada@example.com", Some("requests")).await.0, 200);
    // Without the header, admin still has full access.
    assert_eq!(api.get("library/page", "ada@example.com", None).await.0, 200);
}

/// A plugin with one screen, reading what it says.
struct Screen {
    id: &'static str,
    reads: Vec<String>,
}

#[async_trait]
impl Plugin for Screen {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "1.0.0".into(),
            views: vec![palantarr_sdk::View {
                id: "main".into(),
                label: "Main".into(),
                ui: palantarr_sdk::Ui { module: "main.js".into(), element: format!("{}-main", self.id) },
                icon: None,
                section: palantarr_sdk::Section::Main,
                order: 0,
                needs: None,
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: self.reads.clone(),
            }],
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn a_frontend_reaches_what_its_screens_say_they_read() {
    let server = common::Server::start(None, true).await;
    for (id, reads) in [("shelf", vec!["library".to_owned()]), ("notes", vec![])] {
        assert!(server.register(Screen { id, reads }, None).await.status().is_success());
    }
    let http = reqwest::Client::new();
    for (slug, plugin) in [("shelf-desk", "shelf"), ("notes-desk", "notes")] {
        let r = http
            .post(format!("{}/api/v1/frontends", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .json(&json!({ "slug": slug, "name": slug, "views": [{ "plugin": plugin, "view": "main" }] }))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    }
    let get = |path: &'static str, slug: &'static str| {
        http.get(format!("{}/api/v1/{path}", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .header("X-Palantarr-Frontend", slug)
            .send()
    };
    assert_eq!(get("library/page", "shelf-desk").await.unwrap().status(), 200);
    for path in ["library/page", "calendar", "datasets", "downloads/shelf/x"] {
        assert_eq!(get(path, "notes-desk").await.unwrap().status(), 403, "{path}");
    }
}

#[tokio::test]
async fn an_update_changes_what_it_names_and_refuses_what_it_cant_keep() {
    let server = common::Server::start(None, true).await;
    let api = Api { ui: server.ui.clone(), http: reqwest::Client::new() };
    api.get("me", "ada@example.com", None).await;
    api.get("me", "bo@example.com", None).await;
    let made = json!({ "slug": "desk", "name": "Desk", "description": "The desk",
                       "branding": { "app_name": "Desk" } });
    assert_eq!(api.post("frontends", "ada@example.com", made).await.0, 201);

    assert_eq!(api.put("frontends/desk", "bo@example.com", json!({ "enabled": false })).await.0, 403);
    assert_eq!(api.put("frontends/nowhere", "ada@example.com", json!({ "enabled": false })).await.0, 404);
    let (st, e) = api.put("frontends/desk", "ada@example.com", json!({ "name": "  ", "enabled": false })).await;
    assert_eq!(st, 400, "{e}");
    assert!(e.to_string().contains("name must not be empty"), "{e}");
    let bad_branding = json!({ "branding": { "app_name": "a\u{7}b" } });
    assert_eq!(api.put("frontends/desk", "ada@example.com", bad_branding).await.0, 400);
    let (_, list) = api.get("frontends", "ada@example.com", None).await;
    let desk = list["frontends"].as_array().unwrap().iter().find(|f| f["slug"] == "desk").unwrap().clone();
    assert_eq!(
        (desk["name"].as_str(), desk["enabled"].as_bool()),
        (Some("Desk"), Some(true)),
        "a refusal keeps nothing"
    );

    let (st, all) = api
        .put(
            "frontends/desk",
            "ada@example.com",
            json!({
                "name": " Front desk ", "enabled": false, "public": true, "allowed_groups": ["user"],
                "views": [{ "plugin": "p", "view": "v" }],
                "widgets": [{ "plugin": "p", "widget": "w", "w": 2, "h": 1 }],
                "allow_search": true, "hide_sidebar": false, "large": false,
                "branding": { "app_name": "Front", "theme": "dark" }
            }),
        )
        .await;
    assert_eq!(st, 200, "{all}");
    assert_eq!(all["name"], "Front desk");
    assert_eq!(all["description"], "The desk", "left out: left as it was");
    assert_eq!((all["enabled"].as_bool(), all["public"].as_bool()), (Some(false), Some(true)));
    assert_eq!(all["allowed_groups"], json!(["user"]));
    assert_eq!(all["views"], json!([{ "plugin": "p", "view": "v" }]));
    assert_eq!(all["widgets"][0]["widget"], "w");
    assert_eq!((all["allow_search"].as_bool(), all["hide_sidebar"].as_bool()), (Some(true), Some(false)));
    assert_eq!(all["large"], false);
    assert_eq!(all["branding"], json!({ "app_name": "Front", "theme": "dark" }));

    let cleared = json!({ "description": "   ", "branding": { "app_name": " ", "logo_url": "", "theme": null } });
    let (st, after) = api.put("frontends/desk", "ada@example.com", cleared).await;
    assert_eq!(st, 200, "{after}");
    assert!(after.get("description").is_none(), "blank clears it: {after}");
    assert!(after.get("branding").is_none(), "branding with nothing in it clears it: {after}");
    assert_eq!(after["name"], "Front desk");
}

#[tokio::test]
async fn a_lock_that_cant_be_read_refuses_rather_than_unlocks() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state =
        palantarr_server::api::AppState::new(palantarr_server::registry::Registry::new(), store.clone(), None, true)
            .with_login_secret(common::LOGIN_SECRET);
    let server = common::Server::serve(state).await;
    let api = Api { ui: server.ui.clone(), http: reqwest::Client::new() };
    api.get("me", "ada@example.com", None).await;
    api.get("me", "bo@example.com", None).await;
    let desk = json!({ "slug": "desk", "name": "Desk", "allowed_groups": ["user"] });
    assert_eq!(api.post("frontends", "ada@example.com", desk).await.0, 201);
    let lock = json!({ "locks": [{ "group": "user", "frontend_slug": "desk" }] });
    assert_eq!(api.put("frontends/locks", "ada@example.com", lock).await.0, 200);
    assert_eq!(api.get("me", "bo@example.com", None).await.1["locked_frontend"], "desk");

    // bo's group is still known (cached); the lock can't be read.
    store.close().await;
    for path in ["me", "search?q=x", "events", "frontends/other/bootstrap"] {
        assert_eq!(api.get(path, "bo@example.com", None).await.0, 503, "{path}");
    }
}

/// A call to the API, to send alongside others.
type Call = std::pin::Pin<Box<dyn Future<Output = (u16, Value)> + Send>>;

/// Each call, sent at once: every status it answered.
async fn all_at_once(calls: Vec<Call>) -> Vec<u16> {
    let mut sent = tokio::task::JoinSet::new();
    for call in calls {
        sent.spawn(call);
    }
    let mut statuses = Vec::new();
    while let Some(done) = sent.join_next().await {
        statuses.push(done.unwrap().0);
    }
    statuses
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn creates_and_deletes_sent_at_once_all_land() {
    let server = common::Server::start(None, true).await;
    let api = Api { ui: server.ui.clone(), http: reqwest::Client::new() };
    api.get("me", "ada@example.com", None).await;
    for i in 0..12 {
        assert_eq!(
            api.post("frontends", "ada@example.com", json!({ "slug": format!("old-{i}"), "name": "Old" })).await.0,
            201
        );
    }
    let mut calls: Vec<Call> = Vec::new();
    for i in 0..12 {
        let (a, b) = (api.clone(), api.clone());
        let made = json!({ "slug": format!("new-{i}"), "name": "New", "public": true });
        calls.push(Box::pin(async move { a.post("frontends", "ada@example.com", made).await }));
        calls.push(Box::pin(async move { b.delete(&format!("frontends/old-{i}"), "ada@example.com").await }));
    }
    let statuses = all_at_once(calls).await;
    assert!(statuses.iter().all(|st| [201, 204].contains(st)), "{statuses:?}");

    let mut slugs = api.slugs("ada@example.com").await;
    slugs.sort();
    let mut want: Vec<String> = (0..12).map(|i| format!("new-{i}")).collect();
    want.sort();
    assert_eq!(slugs, want, "each created kept, each deleted gone");
    for i in 0..12 {
        let (st, e) = api.get(&format!("public/frontends/new-{i}/bootstrap"), "ada@example.com", None).await;
        assert_eq!(st, 200, "new-{i}: {e}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_update_and_creates_sent_at_once_all_land() {
    let server = common::Server::start(None, true).await;
    let api = Api { ui: server.ui.clone(), http: reqwest::Client::new() };
    api.get("me", "ada@example.com", None).await;
    assert_eq!(api.post("frontends", "ada@example.com", json!({ "slug": "desk", "name": "Desk" })).await.0, 201);
    let mut calls: Vec<Call> = Vec::new();
    for i in 0..12 {
        let (a, b) = (api.clone(), api.clone());
        let made = json!({ "slug": format!("new-{i}"), "name": "New" });
        calls.push(Box::pin(async move { a.post("frontends", "ada@example.com", made).await }));
        let named = json!({ "name": format!("Desk {i}"), "public": true });
        calls.push(Box::pin(async move { b.put("frontends/desk", "ada@example.com", named).await }));
    }
    let statuses = all_at_once(calls).await;
    assert!(statuses.iter().all(|st| [200, 201].contains(st)), "{statuses:?}");

    let (_, list) = api.get("frontends", "ada@example.com", None).await;
    let kept = list["frontends"].as_array().unwrap();
    assert_eq!(kept.len(), 13, "desk and each created: {list}");
    let desk = kept.iter().find(|f| f["slug"] == "desk").unwrap();
    assert_eq!(desk["public"], true, "the update kept: {desk}");
    assert!(desk["name"].as_str().unwrap().starts_with("Desk "), "{desk}");
}
