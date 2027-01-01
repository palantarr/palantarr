//! A custom frontend of some media types alone, for a group: what its users
//! are shown everywhere, who lands in it on first signing in, and that it
//! holds on a device keeping a copy, offline too.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, CalendarEntry, CalendarQuery, Item, KeepRules, LibraryQuery, Manifest, MediaAsset,
    MediaType, OfferedCapability, PremadeFrontend, SearchQuery, SearchResult, Section, Ui, View,
    runtime::{Plugin, PluginError},
    service,
    testing::{TempDir, eventually},
};
use palantarr_server::{
    api::{self, AppState},
    follow::{self, Follow},
    offline,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};

use common::Server;

const EMAIL: &str = "X-Auth-Request-Email";

/// Pages and films, one of each, on one screen.
#[derive(Clone)]
struct Shelf;

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("page", "Pages"), MediaType::new("film", "Films")],
            offers: [service::LIBRARY, service::LOOKUP, service::ASSETS, service::CALENDAR, service::SEARCH]
                .map(|service| OfferedCapability { cache_secs: Some(0), ..OfferedCapability::new(service) })
                .into(),
            views: vec![View {
                id: "all".into(),
                label: "Shelf".into(),
                ui: Ui { module: "shelf.js".into(), element: "shelf-all".into() },
                icon: None,
                section: Section::Main,
                order: 0,
                needs: None,
                by_media_type: true,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec!["library".into(), "calendar".into()],
            }],
            frontends: vec![PremadeFrontend {
                id: "pages".into(),
                name: "Pages".into(),
                default_slug: "pages".into(),
                views: vec![palantarr_sdk::FrontendViewRef { plugin: "shelf".into(), view: "all".into() }],
                allow_search: true,
                media_types: vec!["page".into()],
                keep: Some(KeepRules { requested: true, unmetered_only: true, ..Default::default() }),
                ..Default::default()
            }],
            ..Manifest::new("shelf", "Shelf", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![item("page"), item("film")])
    }

    async fn item(&self, media_type: &str, _: &str) -> Result<Option<Item>, PluginError> {
        Ok(Some(item(media_type)))
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let tomorrow = chrono::Utc::now().date_naive() + chrono::Days::new(1);
        let entry = |media_type: &str| CalendarEntry {
            id: format!("{media_type}-soon"),
            media_type: media_type.into(),
            title: format!("A {media_type} soon"),
            ..CalendarEntry::all_day(tomorrow)
        };
        Ok(vec![entry("page"), entry("film")])
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(["page", "film"].map(|t| SearchResult { item: item(t), in_library: true }).into())
    }

    async fn assets(&self, media_type: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        let asset = MediaAsset::new(format!("{media_type}-file"), AssetRole::Primary, "a.txt", "text/plain");
        Ok(AssetsResponse { assets: vec![asset] })
    }
}

fn item(media_type: &str) -> Item {
    Item {
        id: format!("{media_type}-1"),
        media_type: media_type.into(),
        title: format!("A {media_type}"),
        available: true,
        ..Default::default()
    }
}

/// A server behind a login with the shelf; ada its admin, and its ready-made
/// frontend enabled and the only thing the group `readers` sees.
struct Desk {
    server: Server,
    readers: String,
    stop: tokio::sync::oneshot::Sender<()>,
    served: tokio::task::JoinHandle<()>,
}

impl Desk {
    async fn start() -> Desk {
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
        assert!(server.register(Shelf, None).await.status().is_success());
        let mut desk = Desk { server, readers: String::new(), stop, served };
        desk.ok("ada", Method::GET, "me", Value::Null).await;
        let group = json!({ "label": "Readers", "permissions": ["browse", "keep_offline", "own_settings"] });
        desk.readers = desk.ok("ada", Method::POST, "groups", group).await["id"].as_str().unwrap().to_owned();
        eventually(
            || desk.call("ada", Method::GET, "frontends", Value::Null),
            |(_, l)| l["premade"][0]["id"] == "pages",
        )
        .await;
        let made = desk.ok("ada", Method::POST, "frontends/premade/shelf/pages", json!({})).await;
        assert_eq!((&made["media_types"], &made["keep"]["requested"]), (&json!(["page"]), &json!(true)), "{made}");
        let locks = json!({ "locks": [{ "group": desk.readers, "frontend_slug": "pages" }] });
        desk.ok("ada", Method::PUT, "frontends/locks", locks).await;
        desk
    }

    async fn call(&self, who: &str, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let r = Client::new()
            .request(method, format!("{}/api/v1/{path}", self.server.ui))
            .header(EMAIL, format!("{who}@example.com"));
        let r = if body.is_null() { r } else { r.json(&body) }.send().await.unwrap();
        (r.status(), r.json().await.unwrap_or_default())
    }

    async fn ok(&self, who: &str, method: Method, path: &str, body: Value) -> Value {
        let (status, said) = self.call(who, method, path, body).await;
        assert!(status.is_success(), "{path}: {status} {said}");
        said
    }

    /// `who`, never seen, starts in `group`.
    async fn expect(&self, who: &str, group: &str) -> StatusCode {
        let path = format!("users/{who}@example.com/expected");
        self.call("ada", Method::PUT, &path, json!({ "group": group })).await.0
    }
}

/// The media types named anywhere in `said`, sorted.
fn types_in(said: &Value) -> Vec<String> {
    fn walk(v: &Value, found: &mut std::collections::BTreeSet<String>) {
        match v {
            Value::Object(o) => {
                found.extend(o.get("media_type").and_then(Value::as_str).map(str::to_owned));
                o.values().for_each(|v| walk(v, found));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, found)),
            _ => {}
        }
    }
    let mut found = std::collections::BTreeSet::new();
    walk(said, &mut found);
    found.into_iter().collect()
}

/// This week's calendar, as a path.
fn calendar() -> String {
    let today = chrono::Utc::now().date_naive();
    format!("calendar?start={today}&end={}", today + chrono::Days::new(7))
}

#[tokio::test]
async fn a_profile_shows_only_its_media_types() {
    let desk = Desk::start().await;
    assert_eq!(desk.expect("rae", &desk.readers).await, StatusCode::OK);
    let calendar = calendar();
    for path in ["library/page", "search?q=a", calendar.as_str(), "library/summary"] {
        let theirs = desk.ok("rae", Method::GET, path, Value::Null).await;
        assert_eq!(types_in(&theirs), ["page"], "{path}: {theirs}");
        let all = desk.ok("ada", Method::GET, path, Value::Null).await;
        assert_eq!(types_in(&all), ["film", "page"], "{path}: {all}");
    }
    let types = desk.ok("rae", Method::GET, "media-types", Value::Null).await.to_string();
    assert!(types.contains("Pages") && !types.contains("Films"), "{types}");

    // Its files are refused, not hidden.
    let held = |t: &str| format!("downloads/shelf/{t}/{t}-1/assets");
    assert_eq!(desk.call("rae", Method::GET, &held("page"), Value::Null).await.0, StatusCode::OK);
    let (status, said) = desk.call("rae", Method::GET, &held("film"), Value::Null).await;
    assert!(status.is_client_error(), "{status} {said}");
    assert_eq!(types_in(&said), Vec::<String>::new(), "{said}");

    // Asked through by someone it isn't for alone, it's that profile too.
    let through = Client::new()
        .get(format!("{}/api/v1/library/page", desk.server.ui))
        .header(EMAIL, "ada@example.com")
        .header("X-Palantarr-Frontend", "pages");
    let said: Value = through.send().await.unwrap().json().await.unwrap();
    assert_eq!(types_in(&said), ["page"], "{said}");
}

#[tokio::test]
async fn an_invited_user_lands_in_their_profile() {
    let desk = Desk::start().await;
    // The link alone gives nobody anything: who opens it unexpected starts as
    // anyone does.
    let sam = desk.ok("sam", Method::GET, "me", Value::Null).await;
    assert_eq!((&sam["group"], sam.get("locked_frontend")), (&json!("user"), None), "{sam}");

    // Said beforehand, by the address they sign in with, however it's typed.
    assert_eq!(desk.expect("Rae", &desk.readers).await, StatusCode::OK);
    let listed = desk.ok("ada", Method::GET, "users", Value::Null).await;
    assert_eq!(listed["expected"][0]["id"], "rae@example.com", "{listed}");
    let rae = desk.ok("rae", Method::GET, "me", Value::Null).await;
    assert_eq!((&rae["group"], &rae["locked_frontend"]), (&json!(desk.readers), &json!("pages")), "{rae}");
    let listed = desk.ok("ada", Method::GET, "users", Value::Null).await;
    assert_eq!(listed["expected"], json!([]), "expected no longer: {listed}");

    // Who has signed in is moved on the Users page, not by this.
    assert_eq!(desk.expect("sam", &desk.readers).await, StatusCode::CONFLICT);
    assert_eq!(desk.expect("kim", "no-such-group").await, StatusCode::UNPROCESSABLE_ENTITY);
    let kim = "users/kim@example.com/expected";
    let raised = desk.call("sam", Method::PUT, kim, json!({ "group": "admin" })).await;
    assert_eq!(raised.0, StatusCode::FORBIDDEN, "only who manages users");

    // Forgotten again: they'd start as anyone does.
    assert_eq!(desk.expect("kim", &desk.readers).await, StatusCode::OK);
    assert_eq!(desk.call("ada", Method::DELETE, kim, Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(desk.call("ada", Method::DELETE, kim, Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!(desk.ok("kim", Method::GET, "me", Value::Null).await["group"], "user");
}

/// A device's server following `desk`'s as `who`, set up to open `profile`.
async fn device(desk: &Desk, who: &str, profile: Option<&str>, dir: &std::path::Path) -> (String, AppState) {
    let follow = Follow::new(&desk.server.ui, "default")
        .passing_on(EMAIL, &format!("{who}@example.com"))
        .unwrap()
        .keeping_in(dir, offline::ART_CACHE_DEFAULT)
        .unwrap()
        .opening(profile.map(str::to_owned));
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).following(follow);
    let ui = Server::serve(state.clone()).await.ui;
    follow::pass(&state).await;
    (ui, state)
}

/// What `device` answers at `path`, asked through frontend `slug`.
async fn through(device: &str, path: &str, slug: &str) -> Value {
    let r = Client::new().get(format!("{device}/api/v1/{path}")).header("X-Palantarr-Frontend", slug);
    let r = r.send().await.unwrap();
    assert!(r.status().is_success(), "{path}: {}", r.status());
    r.json().await.unwrap()
}

#[tokio::test]
async fn a_profile_holds_on_a_device_with_a_copy_offline_too() {
    let tmp = TempDir::new("profile-copy");
    let desk = Desk::start().await;
    assert_eq!(desk.expect("rae", &desk.readers).await, StatusCode::OK);
    let (ui, _state) = device(&desk, "rae", None, tmp.path()).await;
    let me = through(&ui, "me", "pages").await;
    assert_eq!(me["locked_frontend"], "pages", "the device opens where they're locked to there: {me}");

    // The profile's rules, once: theirs from then on.
    let kept = through(&ui, "kept", "pages").await;
    assert_eq!((&kept["rules"]["requested"], &kept["rules"]["unmetered_only"]), (&json!(true), &json!(true)), "{kept}");

    let check = async || {
        let boot = through(&ui, "frontends/pages/bootstrap", "pages").await;
        assert_eq!(boot["views"][0]["id"], "all", "{boot}");
        let library = through(&ui, "library/page", "pages").await;
        assert_eq!(types_in(&library), ["page"], "{library}");
    };
    check().await;
    desk.stop.send(()).unwrap();
    desk.served.await.unwrap();
    check().await;
}

#[tokio::test]
async fn an_invites_profile_opens_on_a_device_of_someone_not_locked_to_it() {
    let tmp = TempDir::new("profile-open");
    let desk = Desk::start().await;
    let (ui, state) = device(&desk, "ada", Some("pages"), tmp.path()).await;
    assert_eq!(types_in(&through(&ui, "library/page", "pages").await), ["page"]);
    assert_eq!(through(&ui, "me", "pages").await.get("locked_frontend"), None, "the whole app is theirs still");

    // Their own choice of rules wins, whatever the profile says after.
    let own = json!({ "requested": false, "unmetered_only": false });
    let r = Client::new().put(format!("{ui}/api/v1/kept/rules")).json(&own).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.status());
    follow::pass(&state).await;
    assert_eq!(through(&ui, "kept", "pages").await["rules"]["requested"], false);
}
