//! Every place the server picks plugins asks only those offering the
//! capability for the media types at hand, set up, and not switched off:
//! a plugin of another type, or one not set up, is never called. Through a
//! real server, counting each fake plugin's calls.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use palantarr_sdk::{
    AssetsResponse, Item, ItemRef, ItemStatus, LibraryQuery, Manifest, MediaType, NeededCapability, OfferedCapability,
    PolicyAnswer, PolicyQuery, RequestStatus, Setting, SettingKind,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

/// A plugin of `types` offering `offers`, counting every call it's asked;
/// with a required setting when `settings`, so it can be left unset.
#[derive(Clone)]
struct Typed {
    id: &'static str,
    types: Vec<&'static str>,
    offers: Vec<OfferedCapability>,
    settings: bool,
    calls: Arc<AtomicUsize>,
}

impl Typed {
    fn new(id: &'static str, types: &[&'static str], offers: Vec<OfferedCapability>) -> Self {
        Typed { id, types: types.to_vec(), offers, settings: false, calls: Arc::default() }
    }

    /// With a required setting (`url`).
    fn with_settings(self) -> Self {
        Typed { settings: true, ..self }
    }

    fn called(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn count(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl Plugin for Typed {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "0".into(),
            media_types: self.types.iter().map(|t| MediaType::new(*t, *t)).collect(),
            offers: self.offers.clone(),
            settings: match self.settings {
                true => vec![Setting::new("url", "URL", SettingKind::Text).required()],
                false => vec![],
            },
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.count();
        let media_type = self.types[0];
        Ok(vec![Item { id: "1".into(), media_type: media_type.into(), title: media_type.into(), ..Default::default() }])
    }

    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        self.count();
        Ok(items
            .into_iter()
            .map(|item| ItemStatus { item, status: RequestStatus::Approved, ..Default::default() })
            .collect())
    }

    async fn assets(&self, _: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        self.count();
        Ok(AssetsResponse::default())
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        self.count();
        Ok(PolicyAnswer { allowed: vec![false; q.items.len()] })
    }
}

/// A policy for movies alone, refusing every one it's asked about, and
/// noting the media types it's asked about.
#[derive(Clone, Default)]
struct MoviesPolicy {
    asked: Arc<Mutex<Vec<String>>>,
    settings: bool,
}

#[async_trait]
impl Plugin for MoviesPolicy {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "movies-policy".into(),
            name: "Movies policy".into(),
            version: "0".into(),
            offers: vec![OfferedCapability::new(service::POLICY).media_type("movie")],
            settings: match self.settings {
                true => vec![Setting::new("url", "URL", SettingKind::Text).required()],
                false => vec![],
            },
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        self.asked.lock().unwrap().extend(q.items.iter().map(|i| i.media_type.clone()));
        Ok(PolicyAnswer { allowed: vec![false; q.items.len()] })
    }
}

fn library(id: &'static str, media_type: &'static str) -> Typed {
    Typed::new(id, &[media_type], OfferedCapability::each(&[service::LIBRARY]))
}

async fn get(s: &common::Server, path: &str) -> Value {
    reqwest::get(format!("{}/api/v1/{path}", s.ui)).await.unwrap().json().await.unwrap()
}

fn titles(view: &Value) -> Vec<&str> {
    let mut t: Vec<&str> = view["rows"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    t.sort_unstable();
    t
}

fn failed(view: &Value) -> Vec<&str> {
    view["failures"].as_array().unwrap().iter().map(|f| f["plugin"].as_str().unwrap()).collect()
}

/// Switches `plugin` off as a provider of `service`, as the admin.
async fn switch_off(s: &common::Server, service: &str, plugin: &str) {
    switch(s, service, plugin, false).await;
}

/// Switches `plugin` on or off as a provider of `service`, as the admin.
async fn switch(s: &common::Server, service: &str, plugin: &str, enabled: bool) {
    let r = reqwest::Client::new()
        .put(format!("{}/api/v1/providers/{service}", s.ui))
        .json(&json!([{ "plugin": plugin, "enabled": enabled }]))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.status());
}

/// A plugin, registered as `id`, needing `needs`: its key.
async fn consumer(s: &common::Server, id: &str, needs: Value) -> String {
    let manifest =
        json!({ "id": id, "name": id, "version": "0", "api_version": "v1", "media_types": [], "needs": needs });
    let url = common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(move || {
            let manifest = manifest.clone();
            async move { axum::Json(manifest) }
        }),
    ))
    .await;
    let registered: Value = s.register_url(&url, None).await.json().await.unwrap();
    registered["key"].as_str().unwrap().to_owned()
}

// --- Policies ---

#[tokio::test]
async fn a_policy_is_asked_only_about_items_of_its_media_types() {
    let s = common::Server::start(None, false).await;
    let policy = MoviesPolicy::default();
    assert!(s.register(library("books", "book"), None).await.status().is_success());
    assert!(s.register(library("films", "movie"), None).await.status().is_success());
    assert!(s.register(policy.clone(), None).await.status().is_success());

    let books = get(&s, "library/page?media_types=book").await;
    assert_eq!((titles(&books), failed(&books)), (vec!["book"], vec![]), "{books}");
    assert!(policy.asked.lock().unwrap().is_empty(), "a books view never asks a movies policy");

    let all = get(&s, "library/page").await;
    assert_eq!((titles(&all), failed(&all)), (vec!["book"], vec![]), "movies refused, books not: {all}");
    assert_eq!(*policy.asked.lock().unwrap(), ["movie"], "asked about the movie alone");
}

#[tokio::test]
async fn a_policy_not_set_up_refuses_its_own_media_types_and_no_others() {
    let s = common::Server::start(None, false).await;
    let policy = MoviesPolicy { settings: true, ..Default::default() };
    assert!(s.register(library("books", "book"), None).await.status().is_success());
    assert!(s.register(library("films", "movie"), None).await.status().is_success());
    assert!(s.register_reporting(policy.clone(), json!({ "url": "missing" })).await.status().is_success());

    let all = get(&s, "library/page").await;
    assert_eq!((titles(&all), failed(&all)), (vec!["book"], vec!["movies-policy"]), "{all}");
    assert_eq!(all["failures"][0]["kind"], "not_set_up", "said so, for any view to word: {all}");
    let books = get(&s, "library/page?media_types=book").await;
    assert_eq!((titles(&books), failed(&books)), (vec!["book"], vec![]), "{books}");
    assert!(policy.asked.lock().unwrap().is_empty(), "never asked");
}

#[tokio::test]
async fn a_policy_switched_off_is_not_asked() {
    let s = common::Server::start(None, false).await;
    let policy = MoviesPolicy::default();
    assert!(s.register(library("films", "movie"), None).await.status().is_success());
    assert!(s.register(policy.clone(), None).await.status().is_success());
    switch_off(&s, service::POLICY, "movies-policy").await;

    let all = get(&s, "library/page").await;
    assert_eq!((titles(&all), failed(&all)), (vec!["movie"], vec![]), "{all}");
    assert!(policy.asked.lock().unwrap().is_empty());
}

// --- Requests ---

#[tokio::test]
async fn request_status_is_asked_only_of_a_set_up_plugin_taking_requests_for_those_types() {
    let s = common::Server::start(None, false).await;
    let films = Typed::new("films", &["movie"], OfferedCapability::each(&[service::REQUEST]));
    let unset = Typed::new("unset", &["movie"], OfferedCapability::each(&[service::REQUEST])).with_settings();
    assert!(s.register(films.clone(), None).await.status().is_success());
    assert!(s.register_reporting(unset.clone(), json!({ "url": "missing" })).await.status().is_success());
    let key = consumer(&s, "asker", json!([{ "capability": service::REQUEST_STATUS }])).await;
    s.approve("asker", service::REQUEST_STATUS).await;
    let ask = |plugin: &str, media_type: &str| {
        reqwest::Client::new()
            .post(format!("{}/api/v1/plugins/{plugin}/requests/status", s.plugins))
            .bearer_auth(&key)
            .json(&json!([{ "media_type": media_type, "item_id": "1" }]))
            .send()
    };

    assert_eq!(ask("films", "book").await.unwrap().status(), 422, "films takes no book requests");
    assert_eq!(films.called(), 0);
    assert_eq!(ask("films", "movie").await.unwrap().status(), 200);
    assert_eq!(films.called(), 1);
    assert_eq!(ask("unset", "movie").await.unwrap().status(), 409, "not set up");
    assert_eq!(unset.called(), 0);
}

// --- Downloads ---

#[tokio::test]
async fn assets_are_listed_only_by_a_set_up_plugin_offering_them_for_the_type() {
    let s = common::Server::start(None, false).await;
    let vault = Typed::new("vault", &["movie"], OfferedCapability::each(&[service::ASSETS]));
    let unset = Typed::new("unset", &["movie"], OfferedCapability::each(&[service::ASSETS])).with_settings();
    assert!(s.register(vault.clone(), None).await.status().is_success());
    assert!(s.register_reporting(unset.clone(), json!({ "url": "missing" })).await.status().is_success());
    let assets = |plugin: &str, media_type: &str| {
        reqwest::get(format!("{}/api/v1/downloads/{plugin}/{media_type}/1/assets", s.ui))
    };

    assert_eq!(assets("vault", "book").await.unwrap().status(), 501, "no assets of books");
    assert_eq!(vault.called(), 0);
    assert_eq!(assets("vault", "movie").await.unwrap().status(), 200);
    assert_eq!(vault.called(), 1);
    assert_eq!(assets("unset", "movie").await.unwrap().status(), 409, "not set up");
    assert_eq!(unset.called(), 0);
}

// --- Events ---

#[tokio::test]
async fn a_download_client_ends_downloads_only_of_its_media_types() {
    let s = common::Server::start(None, false).await;
    let client = Typed::new("client", &[], vec![OfferedCapability::new(service::DOWNLOAD_SUBMIT).media_type("movie")]);
    let registered: Value = s.register(client, None).await.json().await.unwrap();
    let key = registered["key"].as_str().unwrap();
    let emit = |media_type: &str| {
        reqwest::Client::new()
            .post(format!("{}/api/v1/events", s.plugins))
            .bearer_auth(key)
            .json(&json!({ "kind": "download.completed", "media_type": media_type, "item_id": "1" }))
            .send()
    };

    assert_eq!(emit("book").await.unwrap().status(), 403, "it takes no book downloads");
    assert_eq!(emit("movie").await.unwrap().status(), 200);
}

#[tokio::test]
async fn a_download_client_that_is_off_ends_no_download() {
    const KEY: &str = "0123456789abcdef0123456789abcdef";
    let s = common::Server::start(Some(KEY), false).await;
    let client = Typed::new("client", &[], OfferedCapability::each(&[service::DOWNLOAD_SUBMIT]));
    let token = palantarr_server::plugin_tokens::PluginTokens::new(KEY).token("client");
    let registered: Value = s.register(client, Some(&token)).await.json().await.unwrap();
    let (s, key) = (&s, registered["key"].as_str().unwrap());
    let ended = |kind: &'static str| async move {
        let r = reqwest::Client::new()
            .post(format!("{}/api/v1/events", s.plugins))
            .bearer_auth(key)
            .json(&json!({ "kind": kind, "item_id": "1" }))
            .send()
            .await
            .unwrap();
        r.status().as_u16()
    };
    let kinds = ["download.completed", "download.failed", "download.stalled"];

    for kind in kinds {
        assert_eq!(ended(kind).await, 403, "{kind}: a new plugin starts off");
    }
    switch(s, service::DOWNLOAD_SUBMIT, "client", true).await;
    for kind in kinds {
        assert_eq!(ended(kind).await, 200, "{kind}: switched on");
    }
    switch_off(s, service::DOWNLOAD_SUBMIT, "client").await;
    for kind in kinds {
        assert_eq!(ended(kind).await, 403, "{kind}: switched off");
    }
}

// --- Library summary and media types ---

#[tokio::test]
async fn the_library_summary_counts_only_the_types_a_set_up_library_offers() {
    let s = common::Server::start(None, false).await;
    // Of books and movies, with a library of books alone.
    let shelf =
        Typed::new("shelf", &["book", "movie"], vec![OfferedCapability::new(service::LIBRARY).media_type("book")]);
    let comics = Typed::new("comics", &["comic"], OfferedCapability::each(&[service::LIBRARY])).with_settings();
    assert!(s.register(shelf, None).await.status().is_success());
    assert!(s.register_reporting(comics.clone(), json!({ "url": "missing" })).await.status().is_success());

    let summary = get(&s, "library/summary").await;
    let counted: Vec<&str> =
        summary["counts"].as_array().unwrap().iter().map(|c| c["media_type"].as_str().unwrap()).collect();
    assert_eq!(counted, ["book"], "{summary}");
    assert_eq!(comics.called(), 0);
}

#[tokio::test]
async fn a_media_types_services_are_those_its_set_up_plugins_offer() {
    let s = common::Server::start(None, false).await;
    let comics = Typed::new("comics", &["comic"], OfferedCapability::each(&[service::LIBRARY])).with_settings();
    assert!(s.register_reporting(comics, json!({ "url": "missing" })).await.status().is_success());

    let types = get(&s, "media-types").await;
    let comic = types.as_array().unwrap().iter().find(|t| t["id"] == "comic").unwrap();
    assert_eq!(comic["services"], json!([]), "{comic}");
}

// --- The Doctor ---

/// The Doctor's check of `needy`'s need of `thing.lookup`.
async fn need_met(s: &common::Server) -> bool {
    let lines = common::lines(reqwest::get(format!("{}/api/v1/doctor", s.ui)).await.unwrap()).await;
    let need = lines.iter().find(|c| c["id"] == "need:needy:thing.lookup").unwrap();
    need["ok"].as_bool().unwrap()
}

#[tokio::test]
async fn a_required_need_is_met_only_by_set_up_providers_switched_on_for_each_of_its_types() {
    let s = common::Server::start(None, false).await;
    let needs = vec![NeededCapability::new("thing.lookup").media_type("movie").media_type("series").required()];
    let needy = common::Fixed(Manifest {
        id: "needy".into(),
        name: "needy".into(),
        version: "0".into(),
        needs,
        ..Default::default()
    });
    assert!(s.register(needy, None).await.status().is_success());
    let lookup = |types: &[&str]| vec![OfferedCapability::new("thing.lookup").media_types(types)];
    assert!(s.register(Typed::new("films", &["movie"], lookup(&["movie"])), None).await.status().is_success());
    assert!(!need_met(&s).await, "no series");

    let unset = Typed::new("unset", &["series"], lookup(&["series"])).with_settings();
    assert!(s.register_reporting(unset, json!({ "url": "missing" })).await.status().is_success());
    assert!(!need_met(&s).await, "series offered only by one not set up");

    assert!(s.register(Typed::new("shows", &["series"], lookup(&["series"])), None).await.status().is_success());
    assert!(need_met(&s).await);

    switch_off(&s, "thing.lookup", "shows").await;
    assert!(!need_met(&s).await, "series offered only by one switched off");
}

// --- Who a call would go to, and what the browser is told ---

#[tokio::test]
async fn the_providers_a_call_would_go_to_are_those_serving_any_of_its_media_types() {
    let s = common::Server::start(None, false).await;
    let lookup = |types: &[&str]| vec![OfferedCapability::new("thing.lookup").media_types(types)];
    let unset = Typed::new("unset", &["movie"], lookup(&["movie"])).with_settings();
    assert!(s.register(Typed::new("films", &["movie"], lookup(&["movie"])), None).await.status().is_success());
    assert!(s.register(Typed::new("shows", &["series"], lookup(&["series"])), None).await.status().is_success());
    assert!(s.register_reporting(unset.clone(), json!({ "url": "missing" })).await.status().is_success());
    let key = consumer(&s, "asker", json!([{ "capability": "thing.lookup" }])).await;
    s.approve("asker", "thing.lookup").await;
    let providers = |types: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/broker/providers?capability=thing.lookup&media_types={types}", s.plugins))
            .bearer_auth(&key)
            .send()
    };

    let movies: Value = providers("movie").await.unwrap().json().await.unwrap();
    assert_eq!(movies, json!(["films"]), "the one not set up isn't one");
    let both: Value = providers("movie,series").await.unwrap().json().await.unwrap();
    assert_eq!(both, json!(["films", "shows"]));
    assert_eq!(unset.called(), 0);
}

#[tokio::test]
async fn a_merged_call_says_a_provider_isnt_set_up_and_never_calls_it() {
    let s = common::Server::start(None, false).await;
    let lookup = vec![OfferedCapability::new("thing.lookup")];
    let unset = Typed::new("unset", &["movie"], lookup.clone()).with_settings();
    assert!(s.register(Typed::new("films", &["movie"], lookup), None).await.status().is_success());
    assert!(s.register_reporting(unset.clone(), json!({ "url": "missing" })).await.status().is_success());
    let key = consumer(&s, "asker", json!([{ "capability": "thing.lookup" }])).await;
    s.approve("asker", "thing.lookup").await;

    let called: Value = reqwest::Client::new()
        .post(format!("{}/api/v1/broker/call", s.plugins))
        .bearer_auth(&key)
        .json(&json!({ "capability": "thing.lookup", "payload": {} }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let failures = called["failures"].as_array().unwrap();
    let of = |id: &str| failures.iter().find(|f| f["plugin"] == id).cloned().unwrap_or_default();
    assert_eq!(of("unset")["kind"], "not_set_up", "{called}");
    assert!(of("unset")["error"].as_str().unwrap().contains("URL"), "what it's missing, for an admin: {called}");
    assert!(of("films").get("kind").is_none(), "one that answered wrong didn't answer, as before: {called}");
    assert_eq!(unset.called(), 0);
}

#[tokio::test]
async fn the_plugins_list_says_which_are_not_set_up() {
    let s = common::Server::start(None, false).await;
    let comics = Typed::new("comics", &["comic"], OfferedCapability::each(&[service::LIBRARY]));
    assert!(s.register(comics.clone(), None).await.status().is_success());
    assert!(
        s.register_reporting(Typed { id: "unset", ..comics.with_settings() }, json!({ "url": "missing" }))
            .await
            .status()
            .is_success()
    );

    let plugins = get(&s, "plugins").await;
    let of = |id: &str| plugins.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
    assert!(of("comics").get("unconfigured").is_none(), "set up: nothing said");
    assert!(of("unset")["unconfigured"].as_str().unwrap().contains("URL"), "{}", of("unset"));
}

#[tokio::test]
async fn a_media_types_services_are_only_those_switched_on() {
    let s = common::Server::start(None, false).await;
    assert!(s.register(library("comics", "comic"), None).await.status().is_success());
    switch_off(&s, service::LIBRARY, "comics").await;

    let types = get(&s, "media-types").await;
    let comic = types.as_array().unwrap().iter().find(|t| t["id"] == "comic").unwrap();
    assert_eq!(comic["services"], json!([]), "{comic}");
}

#[tokio::test]
async fn a_title_available_says_its_media_type() {
    let s = common::Server::start(None, false).await;
    let registered: Value = s.register(library("films", "movie"), None).await.json().await.unwrap();
    let key = registered["key"].as_str().unwrap();
    let emit = |event: Value| {
        reqwest::Client::new().post(format!("{}/api/v1/events", s.plugins)).bearer_auth(key).json(&event).send()
    };

    let untyped = emit(json!({ "kind": palantarr_sdk::events::MEDIA_AVAILABLE, "item_id": "1" })).await.unwrap();
    assert_eq!(untyped.status(), 422);
    assert!(untyped.text().await.unwrap().contains("media type"));
    let typed = json!({ "kind": palantarr_sdk::events::MEDIA_AVAILABLE, "media_type": "movie", "item_id": "1" });
    assert_eq!(emit(typed).await.unwrap().status(), 200);
}
