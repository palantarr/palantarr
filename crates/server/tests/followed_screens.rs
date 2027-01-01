//! A device's server showing the screens of the server it follows: that
//! server's plugins' views, files, calls, searches and files to view, asked
//! there as the user signed in there; and what's said of them offline. Two
//! real servers, and for what's passed on, one that only notes its calls.

#![allow(clippy::unwrap_used)]

mod common;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use axum::{
    Json, Router,
    extract::Request,
    response::IntoResponse,
    routing::{get, post},
};
use common::Server;
use palantarr_sdk::{
    AppRequest, AssetRole, AssetsResponse, Doc, Fill, FillContent, FillContext, FillData, Item, LibraryQuery, Manifest,
    MediaAsset, MediaType, OfferedCapability, SearchQuery, SearchResult, Section, Ui, View, Viewer, ViewerOpen,
    ViewerVerb,
    runtime::{AssetBytes, Plugin, PluginError, UiFile, caller},
    service,
    testing::TempDir,
};
use palantarr_server::{
    api::{self, AppState},
    follow::{self, Follow},
    offline,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::{Client, StatusCode, header};
use serde_json::{Value, json};

const FILM: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const EMAIL: &str = "x-auth-request-email";

/// A plugin taking requests: `asked`, who asked for what of it, and `at`,
/// where it runs, in its answers.
#[derive(Clone, Default)]
struct Desk {
    at: &'static str,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
}

fn view(id: &str, section: Section, needs: Option<&str>) -> View {
    View {
        id: id.into(),
        label: id.into(),
        ui: Ui { module: "desk.js".into(), element: "x-desk".into() },
        icon: None,
        section,
        order: 0,
        needs: needs.map(str::to_owned),
        by_media_type: false,
        unlisted: false,
        search_results: false,
        plugins_page: false,
        reads: vec![],
    }
}

fn film(id: &str, title: &str, available: bool) -> Item {
    Item { id: id.into(), media_type: "film".into(), title: title.into(), available, ..Default::default() }
}

#[async_trait]
impl Plugin for Desk {
    fn manifest(&self) -> Manifest {
        let component = FillContent::Component { ui: Ui { module: "desk.js".into(), element: "x-ask".into() } };
        let fill = |id: &str, slot: &str, content: FillContent| Fill {
            id: id.into(),
            slot: slot.into(),
            label: id.into(),
            content,
            ..Default::default()
        };
        Manifest {
            media_types: vec![MediaType::new("film", "Films")],
            offers: [service::LIBRARY, service::LOOKUP, service::SEARCH, service::ASSETS]
                .map(OfferedCapability::new)
                .into(),
            views: vec![
                view("ask", Section::Main, Some("request")),
                view("shelf", Section::Main, None),
                view("rules", Section::Admin, None),
            ],
            fills: vec![
                fill("button", "item.action", component),
                fill("mine", "home.widget", FillContent::Stat),
                fill("skin", "shell.style", FillContent::Stylesheet { stylesheet: "skin.css".into() }),
                fill("updates", "plugins.badge", FillContent::Stat),
            ],
            viewers: vec![Viewer {
                open: ViewerOpen::Component { module: "desk.js".into(), element: "x-play".into() },
                ..Viewer::link("play", "Play", ViewerVerb::Play, ["video/*"])
            }],
            docs: vec![Doc { path: "README.md".into(), ..Doc::operating("Desk", "Asking.") }],
            connect: vec!["https://models.example".into()],
            ..Manifest::new("desk", "Desk", "1")
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "desk.js").then(|| UiFile::module("customElements.define('x-desk', class extends HTMLElement {});"))
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        (path == "README.md").then(|| UiFile::markdown("# Desk\n"))
    }

    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        let who = caller().ok_or_else(|| PluginError::Forbidden("for a user".into()))?;
        if r.path == "requests" && r.method == "POST" {
            if !who.permissions.iter().any(|p| p == "request") {
                return Err(PluginError::Forbidden("needs the request permission".into()));
            }
            self.asked.lock().unwrap().push((who.user, r.body.unwrap_or_default()));
            return Ok(json!({ "status": "requested" }));
        }
        Ok(json!({ "at": self.at, "user": who.user, "path": r.path, "query": r.query }))
    }

    async fn fill(&self, _: &str, c: FillContext) -> Result<FillData, PluginError> {
        Ok(FillData::Stat { value: c.item_id.unwrap_or_else(|| "3".into()), caption: None, tone: None, link: None })
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![film("1", "Held Film", true)])
    }

    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok((id == "1").then(|| film("1", "Held Film", true)))
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let all = [
            SearchResult { item: film("1", "Held Film", true), in_library: true },
            SearchResult { item: film("9", "Wanted Film", false), in_library: false },
            // Come since the device last took the listing.
            SearchResult { item: film("7", "Arrived Film", true), in_library: true },
        ];
        Ok(all.into_iter().filter(|r| r.item.title.to_lowercase().contains(&q.q)).collect())
    }

    async fn assets(&self, _: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        Ok(AssetsResponse {
            assets: vec![MediaAsset {
                size_bytes: Some(FILM.len() as u64),
                ..MediaAsset::new("file:1", AssetRole::Primary, "Held Film.mkv", "video/x-matroska")
            }],
        })
    }

    async fn asset(&self, _: &str, _: Option<&str>) -> Result<AssetBytes, PluginError> {
        Ok(AssetBytes::new("video/x-matroska", FILM.to_vec()))
    }
}

/// A server behind a login, with a desk, on a UI port that can be stopped;
/// ada its admin.
struct Followed {
    server: Server,
    desk: Desk,
    stop: tokio::sync::oneshot::Sender<()>,
    served: tokio::task::JoinHandle<()>,
}

impl Followed {
    async fn start() -> Followed {
        let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, true)
            .with_login_secret(common::LOGIN_SECRET);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ui = format!("http://{}", listener.local_addr().unwrap());
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let app = palantarr_server::testing::behind_login(api::router(state.clone()));
        let served = tokio::spawn(async move {
            let until = async move { drop(stopped.await) };
            axum::serve(listener, app).with_graceful_shutdown(until).await.unwrap();
        });
        let server = Server { ui, plugins: common::spawn(api::plugin_router(state)).await };
        let desk = Desk { at: "server", ..Desk::default() };
        assert!(server.register(desk.clone(), None).await.status().is_success());
        // The first to come is the admin.
        assert_eq!(
            as_user(&server, "ada", Client::new().get(format!("{}/api/v1/me", server.ui))).await["group"],
            "admin"
        );
        Followed { server, desk, stop, served }
    }

    /// `user` in a group that may do `permissions` alone.
    async fn put_in_a_group(&self, user: &str, permissions: &[&str]) {
        let (http, ui) = (Client::new(), &self.server.ui);
        let made = json!({ "label": "Only", "permissions": permissions });
        let group = as_user(&self.server, "ada", http.post(format!("{ui}/api/v1/groups")).json(&made)).await;
        as_user(&self.server, user, http.get(format!("{ui}/api/v1/me"))).await;
        let to = json!({ "group": group["id"] });
        as_user(&self.server, "ada", http.put(format!("{ui}/api/v1/users/{user}@example.com")).json(&to)).await;
    }

    /// Unreachable from now.
    async fn stop(self) {
        self.stop.send(()).unwrap();
        self.served.await.unwrap();
    }
}

/// `r` sent as `user`, and its answer.
async fn as_user(_: &Server, user: &str, r: reqwest::RequestBuilder) -> Value {
    let r = r.header(EMAIL, format!("{user}@example.com")).send().await.unwrap();
    let status = r.status();
    let said = r.text().await.unwrap();
    assert!(status.is_success(), "{status}: {said}");
    serde_json::from_str(&said).unwrap_or_default()
}

/// A device's server following `server` as `user` there, its copy in `dir`.
async fn device(server: &str, user: &str, dir: &Path) -> (Server, AppState) {
    let follow = Follow::new(server, "default")
        .passing_on(EMAIL, &format!("{user}@example.com"))
        .unwrap()
        .keeping_in(dir, offline::ART_CACHE_DEFAULT)
        .unwrap();
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).following(follow);
    (Server::serve(state.clone()).await, state)
}

async fn get_json(url: &str) -> Value {
    let r = reqwest::get(url).await.unwrap();
    assert!(r.status().is_success(), "{url}: {}", r.status());
    r.json().await.unwrap()
}

/// The ids of `kind` (views, fills...) of plugin `desk` among `dev`'s.
async fn contributed(dev: &Server, kind: &str) -> Vec<String> {
    let c = get_json(&format!("{}/api/v1/contributions", dev.ui)).await;
    let desks = c[kind].as_array().unwrap().iter().filter(|x| x["plugin"] == "desk");
    let mut ids: Vec<String> = desks.map(|x| x["id"].as_str().unwrap().to_owned()).collect();
    ids.sort();
    ids
}

/// The status of a request to `desk`'s app on `dev`, and its answer.
async fn ask(dev: &Server, body: &Value) -> (StatusCode, Value) {
    let url = format!("{}/api/v1/plugins/desk/app/requests", dev.ui);
    let r = Client::new().post(url).json(body).send().await.unwrap();
    (r.status(), r.json().await.unwrap())
}

#[tokio::test]
async fn a_request_is_made_from_a_device_with_a_copy() {
    let tmp = TempDir::new("screens-request");
    let followed = Followed::start().await;
    followed.put_in_a_group("bo", &["browse", "request"]).await;
    let (dev, state) = device(&followed.server.ui, "bo", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);

    // Its screens are there, and its file comes as a plugin's does.
    assert_eq!(contributed(&dev, "views").await, ["ask", "shelf"]);
    assert_eq!(contributed(&dev, "fills").await, ["button", "mine"]);
    let js = reqwest::get(format!("{}/api/v1/plugins/desk/ui/desk.js", dev.ui)).await.unwrap();
    assert_eq!(js.status(), StatusCode::OK);
    assert_eq!(js.headers()[header::CONTENT_TYPE], "text/plain; charset=utf-8", "never run from its address");
    assert_eq!(js.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(js.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().contains("sandbox"));
    let tag = js.headers()[header::ETAG].clone();
    assert!(js.text().await.unwrap().contains("x-desk"));
    let again = Client::new().get(format!("{}/api/v1/plugins/desk/ui/desk.js", dev.ui));
    assert_eq!(again.header(header::IF_NONE_MATCH, tag).send().await.unwrap().status(), StatusCode::NOT_MODIFIED);
    let doc = reqwest::get(format!("{}/api/v1/plugins/desk/docs/README.md", dev.ui)).await.unwrap();
    assert_eq!(doc.text().await.unwrap(), "# Desk\n");

    // A title held nowhere is found, by the app's search and by the screen's.
    for search in ["search", "followed/search"] {
        let found = get_json(&format!("{}/api/v1/{search}?q=wanted&media_types=film", dev.ui)).await;
        assert_eq!(found["results"][0]["id"], "9", "{search}: {found}");
        assert_eq!(found["results"][0]["in_library"], false, "{found}");
    }
    // One held there isn't playable from here, however it was found.
    let arrived = get_json(&format!("{}/api/v1/search?q=arrived", dev.ui)).await;
    let arrived = &arrived["results"][0];
    assert_eq!((&arrived["available"], &arrived["in_library"]), (&json!(false), &json!(true)), "{arrived}");
    let held = get_json(&format!("{}/api/v1/search?q=held", dev.ui)).await;
    let held = held["results"].as_array().unwrap();
    assert_eq!(held.len(), 1, "found once: {held:?}");
    assert_eq!((&held[0]["available"], &held[0]["in_library"]), (&json!(false), &json!(true)));

    let fill = get_json(&format!("{}/api/v1/fills/desk/mine?item_id=9", dev.ui)).await;
    assert_eq!(fill["value"], "9", "{fill}");
    assert_eq!(ask(&dev, &json!({ "item_id": "9" })).await, (StatusCode::OK, json!({ "status": "requested" })));
    let asked = followed.desk.asked.lock().unwrap().clone();
    assert_eq!(asked, [("bo@example.com".to_owned(), json!({ "item_id": "9" }))], "as the user there");
}

#[tokio::test]
async fn a_screen_that_needs_the_server_says_so_offline() {
    let tmp = TempDir::new("screens-offline");
    let followed = Followed::start().await;
    let ui = followed.server.ui.clone();
    let desk = followed.desk.clone();
    let (dev, state) = device(&ui, "ada", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    followed.stop().await;
    // Started again offline: what it was last told.
    let (again, _) = device(&ui, "ada", tmp.path()).await;

    for dev in [&dev, &again] {
        assert_eq!(contributed(dev, "views").await, ["ask", "shelf"], "none disappears");
        let r = reqwest::get(format!("{}/api/v1/plugins/desk/ui/desk.js", dev.ui)).await.unwrap();
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
        let said: Value = r.json().await.unwrap();
        assert_eq!((&said["needs_server"], &said["sign_in"]), (&json!(ui), &json!(false)), "{said}");
        let words = said["error"].as_str().unwrap();
        assert!(
            words.contains("can't be reached") && words.contains("still opens in what runs on this device"),
            "{words}"
        );

        let (status, said) = ask(dev, &json!({ "item_id": "9" })).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(said["error"].as_str().unwrap().contains("nothing was sent"), "{said}");

        // The library as last seen is still searched, and what wasn't is said.
        let found = get_json(&format!("{}/api/v1/search?q=held", dev.ui)).await;
        assert_eq!(found["results"][0]["title"], "Held Film", "{found}");
        assert_eq!(found["failures"].as_array().unwrap().len(), 1, "{found}");
        let their = reqwest::get(format!("{}/api/v1/followed/search?q=held", dev.ui)).await.unwrap();
        assert_eq!(their.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
    assert!(desk.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_server_wanting_a_login_again_is_said_as_that() {
    let tmp = TempDir::new("screens-signed-out");
    let followed = Followed::start().await;
    let ui = followed.server.ui.clone();
    let (dev, state) = device(&ui, "ada", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    followed.stop().await;
    let at = tokio::net::TcpListener::bind(ui.trim_start_matches("http://")).await.unwrap();
    common::spawn_on(at, palantarr_server::testing::login_proxy(Router::new(), None, |_| false)).await;

    let (status, said) = ask(&dev, &json!({})).await;
    assert_eq!((status, &said["sign_in"]), (StatusCode::SERVICE_UNAVAILABLE, &json!(true)), "{said}");
    let words = said["error"].as_str().unwrap();
    assert!(words.contains("sign in again") && words.contains("nothing was sent"), "{words}");
}

#[tokio::test]
async fn a_plugin_on_both_answers_from_the_device() {
    let tmp = TempDir::new("screens-both");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.server.ui, "ada", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    let app = format!("{}/api/v1/plugins/desk/app/hello", dev.ui);
    assert_eq!(get_json(&app).await["at"], "server");
    let listed = get_json(&format!("{}/api/v1/plugins", dev.ui)).await;
    assert_eq!(listed[0]["runs_on"], json!(followed.server.ui), "{listed}");

    let here = Desk { at: "device", ..Desk::default() };
    assert!(dev.register(here.clone(), None).await.status().is_success());
    assert_eq!(get_json(&app).await["at"], "device");
    assert_eq!(contributed(&dev, "views").await, ["ask", "rules", "shelf"], "its own, once each");
    let listed = get_json(&format!("{}/api/v1/plugins", dev.ui)).await;
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert!(listed[0].get("runs_on").is_none(), "{listed}");
    let (status, _) = ask(&dev, &json!({ "item_id": "1" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(here.asked.lock().unwrap().len(), 1);

    // Stopped here, it's still this device's: the server's code never
    // takes the place of one the page may trust as its own.
    state.registry.stopped("desk");
    let r = reqwest::get(&app).await.unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    assert_eq!(contributed(&dev, "views").await, Vec::<String>::new());
    assert!(followed.desk.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_servers_permissions_hold_through_the_copy() {
    let tmp = TempDir::new("screens-permissions");
    let followed = Followed::start().await;
    followed.put_in_a_group("bo", &["browse"]).await;
    let (dev, state) = device(&followed.server.ui, "bo", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);

    assert_eq!(get_json(&format!("{}/api/v1/me", dev.ui)).await["group"], "admin", "of this device");
    assert_eq!(contributed(&dev, "views").await, ["shelf"], "not the one bo may not see");
    let (status, said) = ask(&dev, &json!({ "item_id": "9" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{said}");
    let assets = reqwest::get(format!("{}/api/v1/downloads/desk/film/1/assets", dev.ui)).await.unwrap();
    assert_eq!(assets.status(), StatusCode::FORBIDDEN);
    assert!(followed.desk.asked.lock().unwrap().is_empty());
    let there = get_json(&format!("{}/api/v1/followed", dev.ui)).await;
    assert_eq!(there["user"]["id"], "bo@example.com", "{there}");
    assert_eq!(there["permissions"], json!(["browse"]), "{there}");
}

/// Even for an admin there: installing, settings and trust are for the
/// server's own page, and nothing of the server's is trusted here.
#[tokio::test]
async fn what_an_admin_does_there_stays_there_and_its_code_gains_nothing_here() {
    let tmp = TempDir::new("screens-admin");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.server.ui, "ada", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);

    let c = get_json(&format!("{}/api/v1/contributions", dev.ui)).await;
    assert_eq!((&c["in_app"], &c["connect"]), (&json!([]), &json!({})), "never run as the app, nor given a network");
    let listed = get_json(&format!("{}/api/v1/plugins", dev.ui)).await;
    assert_eq!((&listed[0]["id"], &listed[0]["trust"]), (&json!("desk"), &Value::Null), "{listed}");
    let js = reqwest::get(format!("{}/api/v1/plugins/desk/ui/desk.js", dev.ui)).await.unwrap();
    assert_eq!(js.headers()["x-palantarr-runs-on"], followed.server.ui.as_str(), "said to be the server's");
    assert_eq!(js.headers()[header::CONTENT_TYPE], "text/plain; charset=utf-8", "a script only as text");
    let settings = reqwest::get(format!("{}/api/v1/plugins/desk/settings", dev.ui)).await.unwrap();
    assert_eq!(settings.status(), StatusCode::NOT_FOUND);
    let trust =
        Client::new().put(format!("{}/api/v1/plugins/desk/trust", dev.ui)).json(&json!({ "ui_mode": "in_app" }));
    assert_eq!(trust.send().await.unwrap().status(), StatusCode::NOT_FOUND);
    // Its plugins' port offers a plugin here nothing of the server's.
    assert!(dev.register(common::Fixed(Manifest::new("other", "Other", "1")), None).await.status().is_success());
    let js = reqwest::get(format!("{}/api/v1/plugins/desk/ui/desk.js", dev.plugins)).await.unwrap();
    assert_eq!(js.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_viewer_reads_the_servers_file_by_the_servers_grant_alone() {
    let tmp = TempDir::new("screens-grant");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.server.ui, "ada", tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    let http = Client::new();
    let item = "downloads/desk/film/1";
    let assets = get_json(&format!("{}/api/v1/{item}/assets", dev.ui)).await;
    assert_eq!(assets["assets"][0]["id"], "file:1", "{assets}");

    let mint = |ui: &str| http.post(format!("{ui}/api/v1/{item}/grant/file%3A1"));
    let grant: Value = mint(&dev.ui).send().await.unwrap().json().await.unwrap();
    let at = grant["url"].as_str().unwrap();
    // A sandboxed frame asks with no login and no origin.
    let r = http.get(format!("{}{at}", dev.ui)).header("origin", "null").header("range", "bytes=2-5");
    let part = r.send().await.unwrap();
    assert_eq!(part.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    assert_eq!(part.headers()[header::CONTENT_TYPE], "video/x-matroska");
    assert!(part.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().contains("sandbox"));
    let whole = http.get(format!("{}{at}", dev.ui)).send().await.unwrap();
    assert_eq!(whole.bytes().await.unwrap(), FILM);
    // A part of it is the server's to answer for too.
    let part = http.get(format!("{}{at}/s1/0.ts", dev.ui)).send().await.unwrap();
    assert!(part.text().await.unwrap().contains("file:1 has no part s1/0.ts"));

    // One minted there but not through here isn't this device's to use.
    let theirs = as_user(&followed.server, "ada", mint(&followed.server.ui)).await;
    let r = reqwest::get(format!("{}{}", dev.ui, theirs["url"].as_str().unwrap())).await.unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    let file = reqwest::get(format!("{}/api/v1/{item}/file/file%3A1", dev.ui)).await.unwrap();
    let named = file.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().to_owned();
    assert!(named.starts_with("attachment") && named.contains("Held Film.mkv"), "{named}");
    assert_eq!(file.bytes().await.unwrap(), FILM);
}

/// The headers of each call a server that only notes them was sent.
type Noted = Arc<Mutex<Vec<(String, axum::http::HeaderMap)>>>;

/// A server with a desk, noting what it's sent and setting a cookie.
async fn noting() -> (String, Noted) {
    let noted = Noted::default();
    let to = noted.clone();
    let desk = json!([{ "id": "desk", "name": "Desk", "version": "1", "api_version": "v1",
        "media_types": [], "last_seen_secs": 1 }]);
    let page = json!({ "views": [{ "plugin": "desk", "id": "ask", "label": "Ask",
        "ui": { "module": "desk.js", "element": "x-desk" } }] });
    let me = json!({ "id": "bo@example.com", "name": "bo", "permissions": ["browse"] });
    let answer = |v: Value| get(move || async move { Json(v) });
    let said = || async {
        let headers = [("set-cookie", "session=theirs"), ("authorization", "Bearer sealed"), ("x-inner", "1")];
        (headers, Json(json!({ "ok": true }))).into_response()
    };
    let app = Router::new()
        .route("/api/v1/plugins", answer(desk))
        .route("/api/v1/contributions", answer(page))
        .route("/api/v1/me", answer(me))
        .route("/api/v1/media-types", answer(json!([])))
        .route("/api/v1/plugins/desk/app/requests", post(said))
        .layer(axum::middleware::from_fn(move |req: Request, next: axum::middleware::Next| {
            to.lock().unwrap().push((req.uri().path().to_owned(), req.headers().clone()));
            next.run(req)
        }));
    (common::spawn(app).await, noted)
}

#[tokio::test]
async fn nothing_of_the_browsers_goes_there_and_nothing_of_the_logins_comes_back() {
    let (server, noted) = noting().await;
    let follow = Follow::new(&server, "default").passing_on("authorization", "Bearer sealed").unwrap();
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).following(follow);
    let dev = Server::serve(state).await;

    let r = Client::new()
        .post(format!("{}/api/v1/plugins/desk/app/requests?at=1", dev.ui))
        .header("cookie", "app=mine")
        .json(&json!({ "a": 1 }))
        .header(EMAIL, "eve@example.com")
        .header("x-auth-request-preferred-username", "eve")
        .header("x-forwarded-for", "203.0.113.9")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    for theirs in ["set-cookie", "authorization", "x-inner"] {
        assert!(r.headers().get(theirs).is_none(), "{theirs}");
    }
    assert_eq!(r.json::<Value>().await.unwrap(), json!({ "ok": true }));

    let noted = noted.lock().unwrap().clone();
    let (_, sent) = noted.iter().find(|(path, _)| path.ends_with("/app/requests")).unwrap();
    assert_eq!(sent["authorization"], "Bearer sealed", "as the user signed in there");
    for mine in ["cookie", EMAIL, "x-auth-request-preferred-username", "x-forwarded-for"] {
        assert!(sent.get(mine).is_none(), "{mine} was passed on");
    }
}

/// It's followed for one user: with several here, the rest get nothing of
/// what that one may do there.
#[tokio::test]
async fn nobody_elses_call_goes_there() {
    let (server, noted) = noting().await;
    let follow = Follow::new(&server, "ada@example.com").passing_on("authorization", "Bearer sealed").unwrap();
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .following(follow);
    let ui = common::spawn(palantarr_server::testing::behind_login(api::router(state))).await;
    let asks = |user: &str| {
        let r = Client::new().post(format!("{ui}/api/v1/plugins/desk/app/requests")).json(&json!({}));
        r.header(EMAIL, format!("{user}@example.com")).send()
    };
    assert_eq!(asks("ada").await.unwrap().status(), StatusCode::OK);
    let sent = || noted.lock().unwrap().iter().filter(|(path, _)| path.contains("/app/")).count();
    assert_eq!(sent(), 1);
    assert_eq!(asks("eve").await.unwrap().status(), StatusCode::NOT_FOUND);
    let views = Client::new().get(format!("{ui}/api/v1/contributions")).header(EMAIL, "eve@example.com").send();
    assert_eq!(views.await.unwrap().json::<Value>().await.unwrap()["views"], json!([]));
    assert_eq!(sent(), 1);
}
