//! Opt-in public anonymous access for Custom frontends:
//! - Nothing is public by default (`public: false`).
//! - Public frontends boot anonymously even with `PALANTARR_REQUIRE_AUTH=true`.
//! - Forged `X-Auth-Request-Email: ada@example.com` headers on `/api/v1/public/...`
//!   are completely ignored — requests always execute as the fixed read-only
//!   `anonymous` principal (`group: "anonymous"`, `permissions: ["browse"]`).
//! - Non-public frontends return `404`; out-of-scope plugins/fills return `403`;
//!   mutations (`POST`/`PUT`/`DELETE`) on `/api/v1/public/...` are refused.
//! - Doctor emits a warning check (`public-frontends`) listing every exposed
//!   `/p/<slug>` and clears when public access is turned back off.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, Fill, FillContent, FillContext, FillData, Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    PolicyAnswer, PolicyQuery, Section, Ui, View,
    runtime::{Plugin, PluginError, UiFile, caller},
    service,
};
use serde_json::{Value, json};

fn make_view(id: &str, label: &str, module: &str, element: &str) -> View {
    View {
        id: id.into(),
        label: label.into(),
        icon: None,
        section: Section::Main,
        order: 0,
        ui: Ui { module: module.into(), element: element.into() },
        needs: None,
        by_media_type: false,
        unlisted: false,
        search_results: false,
        plugins_page: false,
        reads: vec![],
    }
}

struct ShowcasePlugin {
    plugin_api: String,
    key: std::sync::Mutex<String>,
    last_grant: std::sync::Mutex<String>,
}

#[async_trait]
impl Plugin for ShowcasePlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "showcase".into(),
            name: "Showcase".into(),
            version: "1.0.0".into(),
            views: vec![make_view("board", "Board", "board.js", "palantarr-showcase")],
            fills: vec![
                Fill {
                    id: "count".into(),
                    slot: "home.widget".into(),
                    label: "Public count".into(),
                    content: FillContent::Stat,
                    ..Default::default()
                },
                Fill {
                    id: "admin-only".into(),
                    slot: "home.widget".into(),
                    label: "Admin only".into(),
                    content: FillContent::Stat,
                    needs: Some("manage_plugins".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "board.js").then_some(UiFile {
            content_type: "text/javascript",
            body: std::borrow::Cow::Borrowed(b"export default function() {}"),
            tag: None,
        })
    }

    async fn app(&self, req: AppRequest) -> Result<Value, PluginError> {
        if req.path == "callback" {
            let key = self.key.lock().unwrap().clone();
            let grant = self.last_grant.lock().unwrap().clone();
            let http = reqwest::Client::new();

            let lib: Value = http
                .get(format!("{}/api/v1/library/page", self.plugin_api))
                .bearer_auth(&key)
                .header(palantarr_sdk::GRANT_HEADER, &grant)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();

            let users_status = http
                .get(format!("{}/api/v1/users", self.plugin_api))
                .bearer_auth(&key)
                .header(palantarr_sdk::GRANT_HEADER, &grant)
                .send()
                .await
                .unwrap()
                .status()
                .as_u16();

            let store_put_status = http
                .put(format!("{}/api/v1/store/user/notes/k1", self.plugin_api))
                .bearer_auth(&key)
                .header(palantarr_sdk::GRANT_HEADER, &grant)
                .json(&json!({ "note": "should fail" }))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16();

            return Ok(json!({
                "library_ids": lib["rows"].as_array().unwrap().iter().map(|i| i["id"].clone()).collect::<Vec<_>>(),
                "users_status": users_status,
                "store_put_status": store_put_status,
            }));
        }
        let who = caller();
        Ok(json!({
            "method": req.method,
            "path": req.path,
            "user": who.as_ref().map(|c| c.user.as_str()),
            "group": who.as_ref().map(|c| c.group.as_str()),
            "permissions": who.as_ref().map(|c| c.permissions.clone()).unwrap_or_default(),
        }))
    }

    async fn fill(&self, id: &str, _: FillContext) -> Result<FillData, PluginError> {
        if id == "count" {
            return Ok(FillData::Stat { value: "42".into(), caption: Some("items".into()), tone: None, link: None });
        }
        if id == "admin-only" {
            return Ok(FillData::Stat { value: "secret".into(), caption: None, tone: None, link: None });
        }
        Err(PluginError::BadRequest("unknown fill".into()))
    }
}

struct CatalogPlugin;

#[async_trait]
impl Plugin for CatalogPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "catalog".into(),
            name: "Catalog".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![
            Item {
                id: "family-1".into(),
                media_type: "movie".into(),
                title: "Family".into(),
                content_rating: palantarr_sdk::ContentRating::of(None, Some(0)),
                ..Default::default()
            },
            Item {
                id: "adult-1".into(),
                media_type: "movie".into(),
                title: "Adult".into(),
                content_rating: palantarr_sdk::ContentRating::of(None, Some(18)),
                ..Default::default()
            },
        ])
    }
}

struct AnonPolicyPlugin;

#[async_trait]
impl Plugin for AnonPolicyPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "anon-policy".into(),
            name: "Anon Policy".into(),
            version: "1.0.0".into(),
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        let is_anon = q.user.id == "anonymous" || q.user.group == "anonymous";
        Ok(PolicyAnswer {
            allowed: q.items.into_iter().map(|i| !(is_anon && i.min_age().unwrap_or(0) >= 18)).collect(),
        })
    }
}

struct ThemePlugin;

#[async_trait]
impl Plugin for ThemePlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "theme".into(),
            name: "Theme".into(),
            version: "1.0.0".into(),
            fills: vec![Fill {
                id: "dark".into(),
                slot: "shell.theme".into(),
                label: "Dark".into(),
                content: FillContent::Stylesheet { stylesheet: "theme.css".into() },
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "theme.css" => Some(UiFile {
                content_type: "text/css",
                body: std::borrow::Cow::Borrowed(b":root { --bg-canvas: #000; }"),
                tag: None,
            }),
            "evil.js" => Some(UiFile {
                content_type: "text/javascript",
                body: std::borrow::Cow::Borrowed(b"alert(1)"),
                tag: None,
            }),
            _ => None,
        }
    }
}

struct SecretPlugin;

#[async_trait]
impl Plugin for SecretPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "secret".into(),
            name: "Secret".into(),
            version: "1.0.0".into(),
            views: vec![make_view("vault", "Vault", "vault.js", "palantarr-secret")],
            fills: vec![Fill {
                id: "private-stat".into(),
                slot: "home.widget".into(),
                label: "Private stat".into(),
                content: FillContent::Stat,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "vault.js").then_some(UiFile {
            content_type: "text/javascript",
            body: std::borrow::Cow::Borrowed(b"export default 1;"),
            tag: None,
        })
    }

    async fn app(&self, _: AppRequest) -> Result<Value, PluginError> {
        Ok(json!({ "classified": true }))
    }

    async fn fill(&self, _: &str, _: FillContext) -> Result<FillData, PluginError> {
        Ok(FillData::Stat { value: "999".into(), caption: None, tone: None, link: None })
    }
}

/// A server requiring login, with the showcase (holding its key, and the
/// last grant it was called with), secret, catalog, policy and theme
/// plugins; ada, its first user, is admin.
async fn public_server() -> (common::Server, reqwest::Client) {
    let server = common::Server::start(None, true).await;
    let showcase = std::sync::Arc::new(ShowcasePlugin {
        plugin_api: server.plugins.clone(),
        key: std::sync::Mutex::new(String::new()),
        last_grant: std::sync::Mutex::new(String::new()),
    });
    let showcase_for_mw = showcase.clone();
    let showcase_router = palantarr_sdk::runtime::router(showcase.clone()).layer(axum::middleware::from_fn(
        move |req: axum::extract::Request, next: axum::middleware::Next| {
            let sc = showcase_for_mw.clone();
            async move {
                if let Some(g) = req.headers().get(palantarr_sdk::GRANT_HEADER).and_then(|v| v.to_str().ok()) {
                    *sc.last_grant.lock().unwrap() = g.to_owned();
                }
                next.run(req).await
            }
        },
    ));
    let showcase_url = common::spawn(showcase_router).await;
    let reg_res = server.register_url(&showcase_url, None).await;
    assert!(reg_res.status().is_success());
    let reg_json: Value = reg_res.json().await.unwrap();
    *showcase.key.lock().unwrap() = reg_json["key"].as_str().unwrap().to_owned();

    assert!(server.register(SecretPlugin, None).await.status().is_success());
    assert!(server.register(CatalogPlugin, None).await.status().is_success());
    assert!(server.register(AnonPolicyPlugin, None).await.status().is_success());
    assert!(server.register(ThemePlugin, None).await.status().is_success());

    let http = reqwest::Client::new();

    // First user becomes admin (`ada@example.com`).
    let me = http
        .get(format!("{}/api/v1/me", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), 200);
    (server, http)
}

/// `status-portal`: public, scoped to the showcase's board and its count.
async fn create_status_portal(server: &common::Server, http: &reqwest::Client) {
    let created = http
        .post(format!("{}/api/v1/frontends", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({
            "slug": "status-portal",
            "name": "Public Status",
            "public": true,
            "allow_search": true,
            "views": [{ "plugin": "showcase", "view": "board" }],
            "widgets": [{ "plugin": "showcase", "widget": "count", "x": 0, "y": 0, "w": 6, "h": 4 }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
}

#[tokio::test]
async fn frontends_are_private_unless_made_public() {
    let (server, http) = public_server().await;

    // Unauthenticated call to `/api/v1/me` is refused because `require_auth = true`.
    let anon_me = http.get(format!("{}/api/v1/me", server.ui)).send().await.unwrap();
    assert_eq!(anon_me.status(), 401);

    // A frontend is private (`public: false`) unless made public.
    let create_priv = http
        .post(format!("{}/api/v1/frontends", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({
            "slug": "private-portal",
            "name": "Private Portal",
            "views": [{ "plugin": "secret", "view": "vault" }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_priv.status(), 201);
    let priv_fe: Value = create_priv.json().await.unwrap();
    assert_eq!(priv_fe["public"], false, "frontends must default to public=false");

    // Doctor `public-frontends` check is green when no frontends are public.
    let doc_before = common::lines(
        http.get(format!("{}/api/v1/doctor", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap(),
    )
    .await;
    let check_before = doc_before.iter().find(|c| c["id"] == "public-frontends").unwrap();
    assert_eq!(check_before["ok"], true, "{check_before}");

    // Non-public frontend returns 404 on `/api/v1/public/...`, even with forged admin header.
    let priv_pub = http
        .get(format!("{}/api/v1/public/frontends/private-portal/bootstrap", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(priv_pub.status(), 404);
}

#[tokio::test]
async fn a_public_frontend_boots_anonymously_with_only_what_anyone_may_see() {
    let (server, http) = public_server().await;
    create_status_portal(&server, &http).await;

    // Public frontend boots anonymously without auth headers even when `require_auth = true`.
    let boot_res =
        http.get(format!("{}/api/v1/public/frontends/status-portal/bootstrap", server.ui)).send().await.unwrap();
    assert_eq!(boot_res.status(), 200);
    let boot: Value = boot_res.json().await.unwrap();
    assert_eq!(boot["slug"], "status-portal");
    assert_eq!(boot["public"], true);
    assert_eq!(boot["allow_search"], false);
    assert_eq!(boot["views"].as_array().unwrap().len(), 1);
    assert_eq!(boot["views"][0]["plugin"], "showcase");

    // In-scope UI file, GET app, and GET fill succeed anonymously.
    let ui_res = http
        .get(format!("{}/api/v1/public/frontends/status-portal/ui/showcase/board.js", server.ui))
        .send()
        .await
        .unwrap();
    assert_eq!(ui_res.status(), 200);

    let fill_res = http
        .get(format!("{}/api/v1/public/frontends/status-portal/fills/showcase/count", server.ui))
        .send()
        .await
        .unwrap();
    assert_eq!(fill_res.status(), 200);
    let fill_json: Value = fill_res.json().await.unwrap();
    assert_eq!(fill_json["value"], "42");

    // Permission-gated fill (`needs: manage_plugins`) is stripped from bootstrap and refused on public fill route.
    assert!(
        !boot["fills"].as_array().unwrap().iter().any(|f| f["id"] == "admin-only"),
        "admin-only fill must not appear in public bootstrap"
    );
    let admin_fill = http
        .get(format!("{}/api/v1/public/frontends/status-portal/fills/showcase/admin-only", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(admin_fill.status(), 404);
}

#[tokio::test]
async fn forged_login_headers_are_ignored_on_public_routes() {
    let (server, http) = public_server().await;
    create_status_portal(&server, &http).await;

    // Forged admin `X-Auth-Request-Email` header on `/api/v1/public/...` is ALWAYS ignored!
    let forged_app = http
        .get(format!("{}/api/v1/public/frontends/status-portal/app/showcase/whoami", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .header("X-Auth-Request-Preferred-Username", "ada")
        .send()
        .await
        .unwrap();
    assert_eq!(forged_app.status(), 200);
    let whoami: Value = forged_app.json().await.unwrap();
    assert_eq!(whoami["user"], "anonymous", "forged X-Auth-Request-Email must be ignored: {whoami}");
    assert_eq!(whoami["group"], "anonymous", "group must stay anonymous: {whoami}");
    assert_eq!(whoami["permissions"], json!(["browse"]), "anonymous must only have browse: {whoami}");
}

#[tokio::test]
async fn a_public_frontend_refuses_other_plugins_and_any_write() {
    let (server, http) = public_server().await;
    create_status_portal(&server, &http).await;

    // Out-of-scope plugin (`secret`) is refused with 403 on UI, app, and fills (even with forged admin header).
    for path in [
        "public/frontends/status-portal/ui/secret/vault.js",
        "public/frontends/status-portal/app/secret/data",
        "public/frontends/status-portal/fills/secret/private-stat",
    ] {
        let r = http
            .get(format!("{}/api/v1/{path}", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "out-of-scope {path} must be 403");
    }

    // Mutations (`POST`, `PUT`, `DELETE`) on `/api/v1/public/...` are refused.
    let post_pub = http
        .post(format!("{}/api/v1/public/frontends/status-portal/app/showcase/whoami", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "mutate": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(post_pub.status(), 405, "POST on public app route must be refused");

    let del_pub = http
        .delete(format!("{}/api/v1/public/frontends/status-portal/app/showcase/whoami", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(del_pub.status(), 405, "DELETE on public app route must be refused");
}

#[tokio::test]
async fn an_anonymous_grant_is_held_to_the_policies_and_never_becomes_a_user() {
    let (server, http) = public_server().await;
    create_status_portal(&server, &http).await;

    // Plugin callback using anonymous grant: policy filters out `adult-1`,
    // `/api/v1/users` is 403, `store/user` PUT is 403, and `anonymous` is never persisted in users.
    let cb_res = http
        .get(format!("{}/api/v1/public/frontends/status-portal/app/showcase/callback", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(cb_res.status(), 200);
    let cb: Value = cb_res.json().await.unwrap();
    assert_eq!(cb["library_ids"], json!(["family-1"]), "policy must filter adult items for anonymous: {cb}");
    assert_eq!(cb["users_status"], 403, "anonymous grant must never access /api/v1/users: {cb}");
    assert_eq!(cb["store_put_status"], 403, "anonymous grant must never write per-user storage: {cb}");

    let users_list: Value = http
        .get(format!("{}/api/v1/users", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        !users_list["users"].as_array().unwrap().iter().any(|u| u["id"] == "anonymous"),
        "anonymous must never be recorded in users table: {users_list}"
    );
}

#[tokio::test]
async fn a_theme_styles_a_public_frontend_but_runs_no_script_there() {
    let (server, http) = public_server().await;
    create_status_portal(&server, &http).await;

    // Theme plugin `.css` is served for public theming, while its `.js` is refused with 403.
    let theme_css = http
        .get(format!("{}/api/v1/public/frontends/status-portal/ui/theme/theme.css", server.ui))
        .send()
        .await
        .unwrap();
    assert_eq!(theme_css.status(), 200);
    let theme_js =
        http.get(format!("{}/api/v1/public/frontends/status-portal/ui/theme/evil.js", server.ui)).send().await.unwrap();
    assert_eq!(theme_js.status(), 403);
}

#[tokio::test]
async fn the_doctor_warns_while_a_frontend_is_public() {
    let (server, http) = public_server().await;
    create_status_portal(&server, &http).await;

    // Doctor reports the warning check listing `/p/status-portal`, then clears when turned back off or disabled.
    let doc_warn = common::lines(
        http.get(format!("{}/api/v1/doctor", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap(),
    )
    .await;
    let check_warn = doc_warn.iter().find(|c| c["id"] == "public-frontends").unwrap();
    assert_eq!(check_warn["ok"], false, "{check_warn}");
    assert_eq!(check_warn["severity"], "warning");
    assert!(check_warn["message"].as_str().unwrap().contains("/p/status-portal"), "{check_warn}");

    let disable_pub = http
        .put(format!("{}/api/v1/frontends/status-portal", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .json(&json!({ "public": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(disable_pub.status(), 200);

    let after_off =
        http.get(format!("{}/api/v1/public/frontends/status-portal/bootstrap", server.ui)).send().await.unwrap();
    assert_eq!(after_off.status(), 404);

    let doc_after = common::lines(
        http.get(format!("{}/api/v1/doctor", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
            .await
            .unwrap(),
    )
    .await;
    let check_after = doc_after.iter().find(|c| c["id"] == "public-frontends").unwrap();
    assert_eq!(check_after["ok"], true, "{check_after}");
}
