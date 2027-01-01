//! The library and search through a real server, from fake plugins: merged
//! across plugins, a failing plugin reported beside the rest. (Requests: see
//! requests.rs.)

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use palantarr_sdk::{
    Field, FieldKind, FieldOption, Item, ItemRef, ItemStatus, JobOutcome, LibraryQuery, Manifest, MediaType,
    OfferedCapability, RequestOutcome, RequestStatus, ScheduledJob, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
mod common;

use serde_json::{Value, json};

fn item(id: &str, media_type: &str, title: &str, fields: Value) -> Item {
    Item {
        content_rating: None,
        id: id.into(),
        media_type: media_type.into(),
        title: title.into(),
        subtitle: None,
        overview: None,
        image: None,
        link: None,
        available: true,
        fields: serde_json::from_value::<BTreeMap<String, Value>>(fields).unwrap(),
        ..Default::default()
    }
}

/// Things and widgets; takes requests and remembers them.
#[derive(Default)]
struct Shop {
    asked: Mutex<HashMap<String, RequestStatus>>,
}

#[async_trait]
impl Plugin for Shop {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shop".into(),
            name: "Shop".into(),
            version: "0".into(),
            media_types: vec![
                MediaType::new("thing", "Things")
                    .icon("data:image/svg+xml,thing")
                    .field(Field::year())
                    .field(Field::tag()),
                MediaType::new("widget", "Widgets"),
            ],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::REQUEST),
            ],
            ..Default::default()
        }
    }

    async fn library(&self, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let all = vec![
            item("2", "thing", "zebra", json!({"year": 2001})),
            item("1", "thing", "Aardvark", json!({"year": 1999, "tag": ["x"]})),
            item("9", "widget", "Widget", json!({})),
        ];
        Ok(all.into_iter().filter(|i| q.media_type.as_ref().is_none_or(|t| *t == i.media_type)).collect())
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        assert_eq!(q.q, "aard");
        Ok(vec![
            SearchResult { item: item("1", "thing", "Aardvark", json!({})), in_library: true },
            SearchResult { item: item("3", "thing", "Aardwolf", json!({})), in_library: false },
        ])
    }

    async fn request(&self, i: ItemRef) -> Result<RequestOutcome, PluginError> {
        if i.item_id == "bad" {
            return Err(PluginError::BadRequest("no such thing".into()));
        }
        self.asked.lock().unwrap().insert(i.item_id, RequestStatus::Approved);
        Ok(RequestOutcome { status: RequestStatus::Approved, message: None })
    }

    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        // Whatever was asked for has arrived by now.
        let asked = self.asked.lock().unwrap();
        Ok(items
            .into_iter()
            .filter(|i| asked.contains_key(&i.item_id))
            .map(|item| ItemStatus { item, status: RequestStatus::Available, ..Default::default() })
            .collect())
    }
}

/// Offers things too, with a field of its own, and its library is down.
struct Broken;

#[async_trait]
impl Plugin for Broken {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "broken".into(),
            name: "Broken".into(),
            version: "0".into(),
            media_types: vec![
                MediaType::new("thing", "Things")
                    .field(Field::new("year", "Year of release", FieldKind::Number))
                    .field(Field::rating()),
            ],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Err(PluginError::Upstream("down".into()))
    }
}

/// A server with both plugins registered; its `/api/v1` base.
async fn server() -> String {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Shop::default(), None).await.status().is_success());
    assert!(s.register(Broken, None).await.status().is_success());
    format!("{}/api/v1", s.ui)
}

fn http(method: reqwest::Method, url: String, user: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().request(method, url).header("X-Auth-Request-Email", user)
}

async fn get(url: String, user: &str) -> Value {
    http(reqwest::Method::GET, url, user).send().await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn media_types_merge_icons_fields_and_capabilities() {
    let base = server().await;
    let types = get(format!("{base}/media-types"), "ada@example.com").await;
    let thing = types.as_array().unwrap().iter().find(|t| t["id"] == "thing").unwrap();
    assert_eq!(thing["plugins"], json!(["broken", "shop"]));
    // Broken comes first by id but has no icon: Shop's is used.
    assert_eq!(thing["icon"], "data:image/svg+xml,thing");
    // Fields by id, first plugin's definition winning.
    let fields: Vec<_> = thing["fields"].as_array().unwrap().iter().map(|f| f["label"].clone()).collect();
    assert_eq!(fields, vec![json!("Year of release"), json!("Rating"), json!("Tags")]);
    assert_eq!(thing["services"], json!(["library", "search", "request"]));
}

/// `id`, offering games whose platform it knows `options` of.
fn platforms(id: &str, options: Vec<FieldOption>) -> common::Fixed {
    common::Fixed(Manifest {
        id: id.into(),
        name: id.into(),
        version: "0".into(),
        media_types: vec![MediaType::new("game", "Games").field(Field::platform().with_options(options))],
        ..Default::default()
    })
}

/// The game type's fields, with `first` registered before `second`.
async fn game_fields(first: common::Fixed, second: common::Fixed) -> Value {
    let s = common::Server::start(None, true).await;
    for p in [first, second] {
        assert!(s.register(p, None).await.status().is_success());
    }
    let types = get(format!("{}/api/v1/media-types", s.ui), "ada@example.com").await;
    types.as_array().unwrap().iter().find(|t| t["id"] == "game").unwrap()["fields"].clone()
}

#[tokio::test]
async fn a_fields_options_add_up_whoever_registers_first() {
    // An icon on one plugin's option, a label on the other's.
    let some = || platforms("a-some", vec![FieldOption::new("snes").icon("data:image/svg+xml,snes")]);
    let more =
        || platforms("b-more", vec![FieldOption::new("nes").label("NES"), FieldOption::new("snes").label("SNES")]);
    let fields = game_fields(some(), more()).await;
    assert_eq!(fields, game_fields(more(), some()).await, "the same, either way round");
    assert_eq!(
        fields[0]["options"],
        json!([{"value": "snes", "label": "SNES", "icon": "data:image/svg+xml,snes"}, {"value": "nes", "label": "NES"}])
    );
    // And one that knows none takes none away.
    assert_eq!(game_fields(platforms("a-none", vec![]), more()).await[0]["options"].as_array().unwrap().len(), 2);
}

/// `id`, offering zines of a language and a mood, browsed by `by`.
fn zines(id: &str, by: Option<&str>) -> common::Fixed {
    let zine = MediaType::new("zine", "Zines")
        .field(Field::new("language", "Language", FieldKind::Enum))
        .field(Field::new("mood", "Mood", FieldKind::Enum));
    common::Fixed(Manifest {
        media_types: vec![MediaType { browse_by: by.map(str::to_owned), ..zine }],
        ..Manifest::new(id, id, "0")
    })
}

#[tokio::test]
async fn a_type_is_browsed_by_the_field_most_plugins_name() {
    let s = common::Server::start(None, true).await;
    for p in [zines("c", Some("language")), zines("b", Some("mood")), zines("a", None)] {
        assert!(s.register(p, None).await.status().is_success());
    }
    let by = async || get(format!("{}/api/v1/media-types", s.ui), "ada@example.com").await[0]["browse_by"].clone();
    assert_eq!(by().await, "mood", "of as many, the first's by id");
    assert!(s.register(zines("d", Some("language")), None).await.status().is_success());
    assert_eq!(by().await, "language");
}

#[tokio::test]
async fn the_library_merges_and_reports_who_failed() {
    let base = server().await;
    let lib = get(format!("{base}/library/page?media_types=thing"), "ada@example.com").await;
    let titles: Vec<_> = lib["rows"].as_array().unwrap().iter().map(|i| i["title"].clone()).collect();
    assert_eq!(titles, vec![json!("Aardvark"), json!("zebra")]);
    assert_eq!(lib["rows"][0]["plugin"], "shop");
    assert_eq!(lib["rows"][0]["fields"]["tag"], json!(["x"]));
    assert_eq!(lib["failures"][0]["plugin"], "broken");
    assert!(lib["failures"][0]["error"].as_str().unwrap().contains("down"));
    assert_eq!(lib["fields"].as_array().unwrap().len(), 3);

    let all = get(format!("{base}/library/page"), "ada@example.com").await;
    assert_eq!(all["rows"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn search_asks_only_plugins_that_search() {
    let base = server().await;
    let found = get(format!("{base}/search?q=%20aard%20"), "ada@example.com").await;
    assert_eq!(found["results"].as_array().unwrap().len(), 2);
    assert_eq!(found["results"][1]["in_library"], false);
    assert_eq!(found["failures"], json!([]));
    let empty = http(reqwest::Method::GET, format!("{base}/search?q=%20"), "ada@example.com").send().await.unwrap();
    assert_eq!(empty.status(), 400);
}

#[tokio::test]
async fn the_library_summary_counts_per_media_type() {
    let base = server().await;
    let s = get(format!("{base}/library/summary"), "ada@example.com").await;
    assert_eq!(
        s["counts"],
        json!([
            {"media_type": "thing", "total": 2, "available": 2},
            {"media_type": "widget", "total": 1, "available": 1},
        ])
    );
    // Broken offers things too: its share is missing, and it says so.
    assert_eq!(s["failures"][0]["plugin"], "broken");
}

#[tokio::test]
async fn the_library_comes_a_page_at_a_time_with_counts_per_type_and_plugin() {
    let base = server().await;
    let p = get(format!("{base}/library/page?media_types=thing&sort=year&dir=desc&limit=1"), "ada@example.com").await;
    assert_eq!(p["total"], 2);
    assert_eq!(p["rows"][0]["title"], "zebra");
    assert_eq!(p["rows"][0]["plugin"], "shop");
    assert_eq!(p["facets"]["media_types"], json!({"thing": 2, "widget": 1}));
    assert_eq!(p["facets"]["plugins"], json!({"shop": 2}));
    let fields: Vec<&str> = p["fields"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(fields, ["year", "rating", "tag"]);
    assert_eq!(p["failures"][0]["plugin"], "broken");
    let next =
        get(format!("{base}/library/page?media_types=thing&sort=year&dir=desc&limit=1&offset=1"), "ada@example.com")
            .await;
    assert_eq!(next["rows"][0]["title"], "Aardvark");
}

#[tokio::test]
async fn a_library_page_by_key_is_that_one_item() {
    let base = server().await;
    let p = get(format!("{base}/library/page?key=shop:thing:1"), "ada@example.com").await;
    assert_eq!(p["total"], 1);
    assert_eq!(p["rows"][0]["title"], "Aardvark");
    assert_eq!(p["rows"][0]["plugin"], "shop");
    // Of its own type, so no other type's fields.
    let fields: Vec<&str> = p["fields"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(fields, ["year", "rating", "tag"]);
    for missing in ["shop:widget:1", "broken:thing:1", "shop:thing:3"] {
        let none = get(format!("{base}/library/page?key={missing}"), "ada@example.com").await;
        assert_eq!(none["total"], 0, "{missing}");
    }
}

/// Counts its library and request-status calls.
struct Counting {
    lib_calls: Arc<AtomicUsize>,
    status_calls: Arc<AtomicUsize>,
    asked: Mutex<HashMap<String, RequestStatus>>,
}

#[async_trait]
impl Plugin for Counting {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "counting".into(),
            name: "Counting".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::REQUEST)],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.lib_calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![item("1", "thing", "One", json!({}))])
    }
    async fn request(&self, i: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.asked.lock().unwrap().insert(i.item_id, RequestStatus::Approved);
        Ok(RequestOutcome { status: RequestStatus::Approved, message: None })
    }
    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        self.status_calls.fetch_add(1, Ordering::SeqCst);
        let asked = self.asked.lock().unwrap();
        Ok(items
            .into_iter()
            .filter_map(|item| Some(ItemStatus { status: *asked.get(&item.item_id)?, item, ..Default::default() }))
            .collect())
    }
}

/// A plugin registered as `caller`: its key, and its grant to act for Ada.
async fn second_plugin(state: &palantarr_server::api::AppState, s: &common::Server) -> (String, String) {
    let caller_url = common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(|| async {
            axum::Json(json!({"id": "caller", "name": "Caller", "version": "0", "api_version": "v1",
                              "media_types": []}))
        }),
    ))
    .await;
    let reg: Value = s.register_url(&caller_url, None).await.json().await.unwrap();
    let key = reg["key"].as_str().unwrap().to_owned();
    let _ = get(format!("{}/api/v1/me", s.ui), "ada@example.com").await;
    let user = palantarr_server::auth::User {
        id: "ada@example.com".into(),
        name: "ada".into(),
        signed_in: true,
        picture: None,
        group: "admin".into(),
        permissions: vec![palantarr_server::users::Permission::Browse, palantarr_server::users::Permission::Request],
        types: palantarr_server::broker::Types::All,
        via: Some("caller".into()),
    };
    let grant = state.grants.issue("caller", &user);
    (key, grant)
}

#[tokio::test]
async fn libraries_and_request_statuses_are_cached_and_invalidated_on_write() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        true,
    )
    .with_login_secret(common::LOGIN_SECRET);
    let clock = state.clock();
    let s = common::Server {
        ui: common::spawn(palantarr_server::api::router(state.clone())).await,
        plugins: common::spawn(palantarr_server::api::plugin_router(state.clone())).await,
    };
    let lib_calls = Arc::new(AtomicUsize::new(0));
    let status_calls = Arc::new(AtomicUsize::new(0));
    let plugin =
        Counting { lib_calls: lib_calls.clone(), status_calls: status_calls.clone(), asked: Default::default() };
    assert!(s.register(plugin, None).await.status().is_success());

    // library/summary and library/page share the cached fetch.
    let _ = get(format!("{}/api/v1/library/summary", s.ui), "ada@example.com").await;
    let _ = get(format!("{}/api/v1/library/page", s.ui), "ada@example.com").await;
    assert_eq!(lib_calls.load(Ordering::SeqCst), 1);

    // Calling through the plugin port as a second plugin (with a user grant).
    let (key, grant) = second_plugin(&state, &s).await;
    let ask_status = || {
        reqwest::Client::new()
            .post(format!("{}/api/v1/plugins/counting/requests/status", s.plugins))
            .bearer_auth(&key)
            .header(palantarr_sdk::GRANT_HEADER, &grant)
            .json(&json!([{"media_type": "thing", "item_id": "2"}]))
            .send()
    };
    assert!(ask_status().await.unwrap().status().is_success());
    assert!(ask_status().await.unwrap().status().is_success());
    assert_eq!(status_calls.load(Ordering::SeqCst), 1);

    // Submitting a request invalidates both the library and status cache.
    let req_resp = reqwest::Client::new()
        .post(format!("{}/api/v1/plugins/counting/requests", s.plugins))
        .bearer_auth(&key)
        .header(palantarr_sdk::GRANT_HEADER, &grant)
        .json(&json!({"media_type": "thing", "item_id": "2"}))
        .send()
        .await
        .unwrap();
    assert!(req_resp.status().is_success());

    let _ = get(format!("{}/api/v1/library/page", s.ui), "ada@example.com").await;
    assert_eq!(lib_calls.load(Ordering::SeqCst), 2);
    let st: Value = ask_status().await.unwrap().json().await.unwrap();
    assert_eq!(st[0]["status"], "approved");
    assert_eq!(status_calls.load(Ordering::SeqCst), 2);

    // After the TTL lapses, the next library read refreshes it behind.
    clock.advance(palantarr_server::media::CACHE_TTL + Duration::from_secs(1));
    let _ = get(format!("{}/api/v1/library/page", s.ui), "ada@example.com").await;
    assert_eq!(palantarr_sdk::testing::eventually(|| async { lib_calls.load(Ordering::SeqCst) }, |n| *n == 3).await, 3);
}

/// Lists what its job found.
struct Scanning {
    found: AtomicUsize,
}

#[async_trait]
impl Plugin for Scanning {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            jobs: vec![ScheduledJob::every("scan", "Scan", 3600)],
            ..Manifest::new("scanning", "Scanning", "0")
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok((0..self.found.load(Ordering::SeqCst)).map(|n| item(&n.to_string(), "thing", "One", json!({}))).collect())
    }
    async fn run_job(&self, _: &str) -> Result<JobOutcome, PluginError> {
        self.found.fetch_add(1, Ordering::SeqCst);
        Ok(JobOutcome::ok("one more"))
    }
    async fn app(&self, r: palantarr_sdk::AppRequest) -> Result<Value, PluginError> {
        self.found.fetch_add(1, Ordering::SeqCst);
        if r.path == "refused" { Err(PluginError::BadRequest("no".into())) } else { Ok(json!({})) }
    }
}

#[tokio::test]
async fn what_a_job_run_by_hand_found_is_in_the_library_at_once() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Scanning { found: AtomicUsize::new(0) }, None).await.status().is_success());
    let page = format!("{}/api/v1/library/page", s.ui);
    assert_eq!(get(page.clone(), "ada@example.com").await["total"], 0);
    let ran = reqwest::Client::new()
        .post(format!("{}/api/v1/jobs/scanning/scan/run", s.ui))
        .header("x-auth-request-email", "ada@example.com")
        .send()
        .await
        .unwrap();
    assert!(ran.status().is_success());
    assert_eq!(get(page, "ada@example.com").await["total"], 1);
}

/// A title corrected on its page, by its plugin's own part of it, shows so
/// wherever it's listed; one only read, or a call refused, asks nothing again.
#[tokio::test]
async fn what_a_plugins_page_changed_is_in_the_library_at_once() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Scanning { found: AtomicUsize::new(0) }, None).await.status().is_success());
    let page = format!("{}/api/v1/library/page", s.ui);
    assert_eq!(get(page.clone(), "ada@example.com").await["total"], 0);
    let call = async |method: reqwest::Method, path: &str| {
        let asked = reqwest::Client::new().request(method, format!("{}/api/v1/plugins/scanning/app/{path}", s.ui));
        asked.header("x-auth-request-email", "ada@example.com").send().await.unwrap().status().is_success()
    };
    assert!(call(reqwest::Method::GET, "shelf").await);
    assert!(!call(reqwest::Method::POST, "refused").await);
    assert_eq!(get(page.clone(), "ada@example.com").await["total"], 0, "as it's kept");
    assert!(call(reqwest::Method::POST, "shelf").await);
    assert_eq!(get(page, "ada@example.com").await["total"], 3);
}

/// Says what it held when it was asked, once it's let go on.
#[derive(Clone, Default)]
struct Slow {
    held: Arc<AtomicUsize>,
    asked: Arc<AtomicUsize>,
    waits: Arc<std::sync::atomic::AtomicBool>,
    go: Arc<tokio::sync::Notify>,
}

impl Slow {
    async fn as_asked(&self) -> usize {
        let held = self.held.load(Ordering::SeqCst);
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.waits.swap(false, Ordering::SeqCst) {
            self.go.notified().await;
        }
        held
    }
}

#[async_trait]
impl Plugin for Slow {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("thing", "Things")],
            offers: [service::LIBRARY, service::REQUEST, service::REQUEST_STATUS].map(OfferedCapability::new).into(),
            ..Manifest::new("slow", "Slow", "0")
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![item("1", "thing", &format!("Title {}", self.as_asked().await), json!({}))])
    }
    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let status = if self.as_asked().await == 0 { RequestStatus::Requested } else { RequestStatus::Approved };
        Ok(items.into_iter().map(|item| ItemStatus { status, item, ..Default::default() }).collect())
    }
    async fn app(&self, _: palantarr_sdk::AppRequest) -> Result<Value, PluginError> {
        self.held.fetch_add(1, Ordering::SeqCst);
        Ok(json!({}))
    }
}

/// A library, or a request's status, being read as its title is corrected
/// is as it was before: it's not kept, and the next to ask is told anew.
#[tokio::test]
async fn an_answer_on_its_way_as_a_title_is_corrected_isnt_kept() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        true,
    )
    .with_login_secret(common::LOGIN_SECRET);
    let s = common::Server::serve(state.clone()).await;
    let slow = Slow::default();
    assert!(s.register(slow.clone(), None).await.status().is_success());
    let (key, grant) = second_plugin(&state, &s).await;
    let http = reqwest::Client::new();
    let user = ("x-auth-request-email", "ada@example.com");
    let library = || http.get(format!("{}/api/v1/library/page", s.ui)).header(user.0, user.1);
    let status = || {
        let of = json!([{ "media_type": "thing", "item_id": "1" }]);
        let asked = http.post(format!("{}/api/v1/plugins/slow/requests/status", s.plugins)).bearer_auth(&key);
        asked.header(palantarr_sdk::GRANT_HEADER, &grant).json(&of)
    };
    let told = async |ask: reqwest::RequestBuilder| ask.send().await.unwrap().text().await.unwrap();
    for (ask, was, is) in
        [(&library as &dyn Fn() -> reqwest::RequestBuilder, "Title 0", "Title 1"), (&status, "requested", "approved")]
    {
        slow.held.store(0, Ordering::SeqCst);
        slow.waits.store(true, Ordering::SeqCst);
        let before = slow.asked.load(Ordering::SeqCst);
        let first = tokio::spawn(ask().send());
        palantarr_sdk::testing::eventually(|| async { slow.asked.load(Ordering::SeqCst) }, |n| *n > before).await;
        let corrected = http.post(format!("{}/api/v1/plugins/slow/app/correct", s.ui)).header(user.0, user.1);
        assert!(corrected.send().await.unwrap().status().is_success());
        slow.go.notify_one();
        let first = first.await.unwrap().unwrap().text().await.unwrap();
        assert!(first.contains(was), "{first}");
        let next = told(ask()).await;
        assert!(next.contains(is), "{next}");
    }
}

/// A job run by hand goes on when whoever asked for it is gone: it's
/// recorded, and can be run again.
#[tokio::test]
async fn a_job_run_by_hand_outlives_the_page_that_asked_for_it() {
    /// Its job waits to be let finish.
    struct Slow {
        started: Arc<tokio::sync::Notify>,
        finish: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl Plugin for Slow {
        fn manifest(&self) -> Manifest {
            Manifest { jobs: vec![ScheduledJob::every("scan", "Scan", 3600)], ..Manifest::new("slow", "Slow", "0") }
        }
        async fn run_job(&self, _: &str) -> Result<JobOutcome, PluginError> {
            self.started.notify_one();
            self.finish.notified().await;
            Ok(JobOutcome::ok("done"))
        }
    }

    let s = common::Server::start(None, true).await;
    let (started, finish) = (Arc::new(tokio::sync::Notify::new()), Arc::new(tokio::sync::Notify::new()));
    let slow = Slow { started: started.clone(), finish: finish.clone() };
    assert!(s.register(slow, None).await.status().is_success());
    let run = || {
        let run = reqwest::Client::new().post(format!("{}/api/v1/jobs/slow/scan/run", s.ui));
        run.header("x-auth-request-email", "ada@example.com").send()
    };

    let asked = tokio::spawn(run());
    started.notified().await;
    asked.abort();
    assert!(asked.await.is_err_and(|e| e.is_cancelled()));
    finish.notify_one();
    let jobs = || get(format!("{}/api/v1/jobs", s.ui), "ada@example.com");
    let ran = palantarr_sdk::testing::eventually(jobs, |j| j["runs"][0]["message"] == "done").await;
    assert_eq!(ran["runs"][0]["ok"], true, "{ran}");

    finish.notify_one();
    assert_eq!(run().await.unwrap().status(), 200);
}

#[tokio::test]
async fn each_user_gets_their_own_cached_library_and_request_statuses() {
    /// Each user has their own shelf, and has asked for their own things.
    struct Shelves {
        lib_calls: Arc<AtomicUsize>,
    }

    fn who() -> String {
        palantarr_sdk::runtime::caller().map(|c| c.user).unwrap_or_default()
    }

    #[async_trait]
    impl Plugin for Shelves {
        fn manifest(&self) -> Manifest {
            Manifest {
                id: "shelves".into(),
                name: "Shelves".into(),
                version: "0".into(),
                media_types: vec![MediaType::new("thing", "Things")],
                offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::REQUEST)],
                ..Default::default()
            }
        }
        async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
            self.lib_calls.fetch_add(1, Ordering::SeqCst);
            Ok(vec![item(&who(), "thing", &format!("{}'s thing", who()), json!({}))])
        }
        async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
            let status = if who() == "ada@example.com" { RequestStatus::Available } else { RequestStatus::Approved };
            Ok(items
                .into_iter()
                .map(|item| ItemStatus { item, status, announces: true, ..Default::default() })
                .collect())
        }
    }

    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        true,
    )
    .with_login_secret(common::LOGIN_SECRET)
    .with_cache_ttl(Duration::from_secs(60));
    let s = common::Server {
        ui: common::spawn(palantarr_server::api::router(state.clone())).await,
        plugins: common::spawn(palantarr_server::api::plugin_router(state.clone())).await,
    };
    let lib_calls = Arc::new(AtomicUsize::new(0));
    assert!(s.register(Shelves { lib_calls: lib_calls.clone() }, None).await.status().is_success());

    for _ in 0..2 {
        for user in ["ada@example.com", "bob@example.com"] {
            let lib = get(format!("{}/api/v1/library/page", s.ui), user).await;
            assert_eq!(lib["rows"][0]["id"], user, "{lib}");
        }
    }
    // Once per user, then from the cache.
    assert_eq!(lib_calls.load(Ordering::SeqCst), 2);

    let thing = ItemRef { media_type: "thing".into(), item_id: "x".into(), ..Default::default() };
    let asked = [("ada@example.com", "available"), ("bob@example.com", "approved")];
    for (user, status) in asked.into_iter().chain(asked) {
        let who = palantarr_server::auth::User {
            id: user.into(),
            name: user.into(),
            signed_in: true,
            picture: None,
            group: "admin".into(),
            permissions: vec![palantarr_server::users::Permission::Browse],
            types: palantarr_server::broker::Types::All,
            via: None,
        };
        let got = state
            .media_cache
            .request_status(
                palantarr_server::media::Who { http: &reqwest::Client::new(), user: &who, grants: &state.grants },
                &state.registry.find("shelves").unwrap(),
                std::slice::from_ref(&thing),
            )
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(got[0].status).unwrap(), status, "{user}");
        assert!(got[0].announces, "from the cache as it was answered");
    }
}

#[tokio::test]
async fn a_cache_hit_shares_the_library_instead_of_copying_it() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        true,
    )
    .with_login_secret(common::LOGIN_SECRET)
    .with_cache_ttl(Duration::from_secs(60));
    let s = common::Server {
        ui: common::spawn(palantarr_server::api::router(state.clone())).await,
        plugins: common::spawn(palantarr_server::api::plugin_router(state.clone())).await,
    };
    assert!(s.register(Shop::default(), None).await.status().is_success());
    let shop = state.registry.find("shop").unwrap();
    let ada = palantarr_server::auth::User {
        id: "ada@example.com".into(),
        name: "ada".into(),
        signed_in: true,
        picture: None,
        group: "admin".into(),
        permissions: vec![palantarr_server::users::Permission::Browse],
        types: palantarr_server::broker::Types::All,
        via: None,
    };
    let http = reqwest::Client::new();
    let who = palantarr_server::media::Who { http: &http, user: &ada, grants: &state.grants };
    let deadline = palantarr_server::media::Deadline::after(palantarr_server::media::VIEW_DEADLINE);
    let first = state.media_cache.library(who, &shop, Default::default(), deadline).await.unwrap();
    let again = state.media_cache.library(who, &shop, Default::default(), deadline).await.unwrap();
    assert_eq!(first.items.len(), 3);
    assert!(std::sync::Arc::ptr_eq(&first.items, &again.items));
}

#[tokio::test]
async fn a_plugin_asking_for_itself_is_no_user_never_a_made_up_admin() {
    /// Who asked, if anyone: their id and group.
    type Seen = Arc<Mutex<Vec<Option<(String, String)>>>>;

    /// Takes requests, and remembers who asked about them.
    #[derive(Default)]
    struct Witness {
        seen: Seen,
    }

    #[async_trait]
    impl Plugin for Witness {
        fn manifest(&self) -> Manifest {
            Manifest {
                id: "witness".into(),
                name: "Witness".into(),
                version: "0".into(),
                media_types: vec![MediaType::new("thing", "Things")],
                offers: vec![OfferedCapability::new(service::REQUEST)],
                ..Default::default()
            }
        }
        async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
            let caller = palantarr_sdk::runtime::caller().map(|c| (c.user, c.group));
            self.seen.lock().unwrap().push(caller);
            Ok(items
                .into_iter()
                .map(|item| ItemStatus { item, status: RequestStatus::Approved, ..Default::default() })
                .collect())
        }
    }

    let s = common::Server::start(None, true).await;
    let seen: Seen = Arc::new(Mutex::new(vec![]));
    assert!(s.register(Witness { seen: seen.clone() }, None).await.status().is_success());
    let caller_url = common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(|| async {
            axum::Json(json!({"id": "asker", "name": "Asker", "version": "0", "api_version": "v1",
                              "media_types": [], "needs": [{"capability": "request.status"}]}))
        }),
    ))
    .await;
    let reg: Value = s.register_url(&caller_url, None).await.json().await.unwrap();
    let key = reg["key"].as_str().unwrap();
    let ask_about = |items: Value| {
        reqwest::Client::new()
            .post(format!("{}/api/v1/plugins/witness/requests/status", s.plugins))
            .bearer_auth(key)
            .json(&items)
            .send()
    };
    let ask = || ask_about(json!([{ "media_type": "thing", "item_id": "1" }]));

    // For itself, as any broker call: only with its need approved.
    assert_eq!(ask().await.unwrap().status(), 403, "not approved yet");
    let nothing = ask_about(json!([])).await.unwrap();
    assert_eq!((nothing.status().as_u16(), nothing.text().await.unwrap()), (200, "[]".to_owned()), "nothing asked");
    assert!(seen.lock().unwrap().is_empty(), "nor the target asked");
    let approved = reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/asker/request.status", s.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .json(&json!({ "approved": true }))
        .send()
        .await
        .unwrap();
    assert!(approved.status().is_success(), "{}", approved.status());
    assert_eq!(ask().await.unwrap().status(), 200);
    assert_eq!(*seen.lock().unwrap(), vec![None], "the target was told of a user nobody signed in as");

    // Switched off for requests, it isn't asked.
    let off = reqwest::Client::new()
        .put(format!("{}/api/v1/providers/request", s.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .json(&json!([{ "plugin": "witness", "enabled": false }]))
        .send()
        .await
        .unwrap();
    assert!(off.status().is_success(), "{}", off.status());
    assert_eq!(ask().await.unwrap().status(), 422);
    assert_eq!(seen.lock().unwrap().len(), 1, "not asked once off");
}

/// Offers widgets, and needs an address it hasn't been given; counts the
/// calls it's asked.
#[derive(Clone, Default)]
struct Unset(Arc<AtomicUsize>);

#[async_trait]
impl Plugin for Unset {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "unset".into(),
            name: "Unset".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("widget", "Widgets")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            settings: vec![palantarr_sdk::Setting::new("url", "URL", palantarr_sdk::SettingKind::Url).required()],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(vec![])
    }
}

#[tokio::test]
async fn a_page_says_only_what_failed_of_its_own_types() {
    let s = common::Server::start(None, true).await;
    for registered in [s.register(Shop::default(), None).await, s.register(Broken, None).await] {
        assert!(registered.status().is_success());
    }
    let base = format!("{}/api/v1", s.ui);
    // Broken has no widgets: its failure isn't the widget page's.
    let p = get(format!("{base}/library/page?media_types=widget"), "ada@example.com").await;
    assert_eq!(p["failures"], json!([]), "{p}");
    // Every type: Broken's is.
    let p = get(format!("{base}/library/page"), "ada@example.com").await;
    let failed: Vec<&str> = p["failures"].as_array().unwrap().iter().map(|f| f["plugin"].as_str().unwrap()).collect();
    assert_eq!(failed, ["broken"], "{p}");
}

#[tokio::test]
async fn a_plugin_not_set_up_is_neither_asked_nor_a_failure() {
    // That's a setup state, the Doctor's to report with its settings.
    let s = common::Server::start(None, false).await;
    let unset = Unset::default();
    assert!(s.register_reporting(unset.clone(), json!({ "url": "missing" })).await.status().is_success());
    let library: Value = reqwest::get(format!("{}/api/v1/library/page", s.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(library["failures"], json!([]), "{library}");
    assert_eq!(unset.0.load(Ordering::SeqCst), 0);
}
