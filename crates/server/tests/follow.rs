//! A device's server following another: its user's documents kept in step
//! both ways, through two real servers.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use common::{Fixed, LOGIN_SECRET, Server};
use palantarr_api::SyncWrite;
use palantarr_sdk::{
    Manifest, MergeRequest, Merged, OnConflict, UserCollection, conflict_key,
    runtime::{Plugin, PluginError},
};
use palantarr_server::{
    api::{self, AppState},
    follow::{self, Follow, PassReport, SignedIn},
    registry::Registry,
};
use palantarr_store::{Store, plugin_data::Scope};
use serde_json::{Value, json};

/// Whose documents: the one user of servers without login.
const USER: &str = "default";

fn of(plugin: &str) -> Scope<'_> {
    Scope { plugin, owner: USER }
}

fn state(store: Store) -> AppState {
    AppState::new(Registry::new(), store, None, false).with_login_secret(LOGIN_SECRET)
}

/// The server followed: served, and its store.
async fn server() -> (Server, Store) {
    let store = Store::in_memory().await.unwrap();
    (Server::serve(state(store.clone())).await, store)
}

/// A device's server following `url`: served (for its plugins), and its state.
async fn device(url: &str) -> (Server, AppState) {
    let state = state(Store::in_memory().await.unwrap()).following(Follow::new(url, USER));
    (Server::serve(state.clone()).await, state)
}

fn plugin(id: &str, collections: Vec<UserCollection>) -> Fixed {
    Fixed(Manifest { user_collections: collections, ..Manifest::new(id, id, "1") })
}

async fn pass(device: &AppState) -> PassReport {
    let report = follow::pass(device).await;
    assert_eq!(report.error, None, "{report:?}");
    report
}

async fn put(store: &Store, plugin: &str, collection: &str, key: &str, value: Value) {
    store.put_doc(of(plugin), collection, key, &value, None).await.unwrap().unwrap();
}

/// A document written at `at`.
async fn put_at(store: &Store, plugin: &str, collection: &str, key: &str, value: Value, at: DateTime<Utc>) {
    store.put_text(of(plugin), collection, key, &value.to_string(), at, None).await.unwrap().unwrap();
}

async fn get(store: &Store, plugin: &str, collection: &str, key: &str) -> Option<Value> {
    store.doc(of(plugin), collection, key).await.unwrap().map(|d| d.value)
}

fn at(rfc3339: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(rfc3339).unwrap().to_utc()
}

#[tokio::test]
async fn a_document_written_offline_reaches_the_server_when_back_online() {
    // An address nothing answers on, yet.
    let reserved = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = reserved.local_addr().unwrap();
    drop(reserved);
    let (dev, device) = device(&format!("http://{addr}")).await;
    dev.register(plugin("notes", vec![]), None).await;

    put(&device.store, "notes", "notes", "a", json!({ "text": "on the train" })).await;
    let offline = follow::pass(&device).await;
    assert!(offline.error.as_deref().is_some_and(|e| e.contains("unreachable")), "{offline:?}");
    assert_eq!(offline.pushed, 0);
    put(&device.store, "notes", "notes", "b", json!({ "text": "still offline" })).await;

    let store = Store::in_memory().await.unwrap();
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    common::spawn_on(listener, api::router(state(store.clone()))).await;
    let online = pass(&device).await;
    assert_eq!(online.pushed, 2, "{online:?}");
    assert_eq!(get(&store, "notes", "notes", "a").await, Some(json!({ "text": "on the train" })));
    assert_eq!(get(&store, "notes", "notes", "b").await, Some(json!({ "text": "still offline" })));
    // In step: nothing more to send.
    assert_eq!(pass(&device).await, PassReport::default());
}

#[tokio::test]
async fn a_device_only_collection_never_leaves_the_device() {
    let (srv, store) = server().await;
    let (dev, device) = device(&srv.ui).await;
    let declared = || plugin("emulator", vec![UserCollection::new("paths").device_only()]);
    srv.register(declared(), None).await;
    dev.register(declared(), None).await;

    put(&device.store, "emulator", "paths", "cores", json!("C:/cores")).await;
    put(&device.store, "emulator", "saves", "game", json!({ "slot": 1 })).await;
    put(&store, "emulator", "paths", "cores", json!("/srv/cores")).await;
    pass(&device).await;

    assert_eq!(get(&store, "emulator", "saves", "game").await, Some(json!({ "slot": 1 })), "the rest follows");
    assert_eq!(get(&store, "emulator", "paths", "cores").await, Some(json!("/srv/cores")), "the server's own");
    assert_eq!(get(&device.store, "emulator", "paths", "cores").await, Some(json!("C:/cores")), "the device's own");

    // Nor is one taken when sent.
    let refused = reqwest::Client::new()
        .put(format!("{}/api/v1/sync/docs/emulator/paths/cores", srv.ui))
        .json(&SyncWrite { body: "\"D:/cores\"".into(), written_at: Utc::now() })
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 422);
    assert_eq!(get(&store, "emulator", "paths", "cores").await, Some(json!("/srv/cores")));
}

#[tokio::test]
async fn a_conflict_keeps_both_by_default() {
    let (srv, store) = server().await;
    let (dev, device) = device(&srv.ui).await;
    dev.register(plugin("notes", vec![]), None).await;
    put(&device.store, "notes", "notes", "k", json!("first")).await;
    pass(&device).await;

    put(&store, "notes", "notes", "k", json!("the server's")).await;
    let written = at("2026-12-14T09:00:00.250Z");
    put_at(&device.store, "notes", "notes", "k", json!("the device's"), written).await;
    let report = pass(&device).await;
    assert_eq!(report.conflicts, 1, "{report:?}");

    let kept = conflict_key("k", written);
    for side in [&store, &device.store] {
        assert_eq!(get(side, "notes", "notes", "k").await, Some(json!("the server's")));
        assert_eq!(get(side, "notes", "notes", &kept).await, Some(json!("the device's")), "beside it, as {kept}");
    }
    assert_eq!(pass(&device).await, PassReport::default(), "settled");
}

#[tokio::test]
async fn newest_wins_where_declared() {
    let (srv, store) = server().await;
    let (dev, device) = device(&srv.ui).await;
    dev.register(plugin("reader", vec![UserCollection::new("at").on_conflict(OnConflict::NewestWins)]), None).await;
    for key in ["read-there-last", "read-here-last"] {
        put(&device.store, "reader", "at", key, json!({ "page": 1 })).await;
    }
    pass(&device).await;

    let (early, middle, late) = (at("2026-12-14T08:00:00Z"), at("2026-12-14T09:00:00Z"), at("2026-12-14T10:00:00Z"));
    put_at(&store, "reader", "at", "read-there-last", json!({ "page": 30 }), late).await;
    put_at(&device.store, "reader", "at", "read-there-last", json!({ "page": 20 }), early).await;
    put_at(&store, "reader", "at", "read-here-last", json!({ "page": 40 }), early).await;
    put_at(&device.store, "reader", "at", "read-here-last", json!({ "page": 50 }), middle).await;
    assert_eq!(pass(&device).await.conflicts, 2);

    for side in [&store, &device.store] {
        assert_eq!(get(side, "reader", "at", "read-there-last").await, Some(json!({ "page": 30 })));
        assert_eq!(get(side, "reader", "at", "read-here-last").await, Some(json!({ "page": 50 })));
        let copies = side.docs(of("reader"), "at", "", None, 10).await.unwrap();
        assert_eq!(copies.len(), 2, "the older dropped, not kept beside: {copies:?}");
    }
}

/// Merges two copies into one holding both, noting what it was given.
#[derive(Clone, Default)]
struct Merger(Arc<Mutex<Vec<(String, MergeRequest)>>>);

#[async_trait::async_trait]
impl Plugin for Merger {
    fn manifest(&self) -> Manifest {
        let slots = UserCollection::new("slots").on_conflict(OnConflict::AskPlugin);
        Manifest { user_collections: vec![slots], ..Manifest::new("saves", "Saves", "1") }
    }

    async fn merge(&self, collection: &str, request: MergeRequest) -> Result<Merged, PluginError> {
        let both = json!({ "device": request.device.value::<Value>().unwrap(), "server": request.server.value::<Value>().unwrap() });
        self.0.lock().unwrap().push((collection.to_owned(), request));
        Ok(Merged::value(&both).unwrap())
    }
}

#[tokio::test]
async fn a_merge_rule_asks_the_plugin_with_both_copies() {
    let (srv, store) = server().await;
    let (dev, device) = device(&srv.ui).await;
    let merger = Merger::default();
    dev.register(merger.clone(), None).await;
    put(&device.store, "saves", "slots", "1", json!({ "level": 1 })).await;
    pass(&device).await;

    put(&store, "saves", "slots", "1", json!({ "level": 2 })).await;
    put(&device.store, "saves", "slots", "1", json!({ "level": 3 })).await;
    assert_eq!(pass(&device).await.conflicts, 1);

    let asked = merger.0.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let (collection, request) = &asked[0];
    assert_eq!((collection.as_str(), request.key.as_str()), ("slots", "1"));
    assert_eq!(request.device.body.as_deref(), Some(r#"{"level":3}"#));
    assert_eq!(request.server.body.as_deref(), Some(r#"{"level":2}"#));
    let merged = json!({ "device": { "level": 3 }, "server": { "level": 2 } });
    for side in [&store, &device.store] {
        assert_eq!(get(side, "saves", "slots", "1").await, Some(merged.clone()));
    }
    assert_eq!(pass(&device).await, PassReport::default(), "settled");
}

#[tokio::test]
async fn the_server_never_reads_a_synced_document() {
    let (srv, store) = server().await;
    let (dev, device) = device(&srv.ui).await;
    dev.register(plugin("notes", vec![]), None).await;
    let odd = "not JSON {\"half\": \u{1F600}\n\ttrailing  ";
    device.store.put_text(of("notes"), "notes", "mine", odd, Utc::now(), None).await.unwrap().unwrap();
    pass(&device).await;
    let there = store.last_change(of("notes"), "notes", "mine").await.unwrap().unwrap();
    assert_eq!(there.body.as_deref(), Some(odd), "kept as it came");

    // Sent by another device, it comes back the same, byte for byte.
    let theirs = "<?xml version=\"1.0\"?><save slot=\"2\"/>\r\n";
    let http = reqwest::Client::new();
    let sent = http
        .put(format!("{}/api/v1/sync/docs/notes/notes/theirs", srv.ui))
        .json(&SyncWrite { body: theirs.into(), written_at: Utc::now() })
        .send()
        .await
        .unwrap();
    assert_eq!(sent.status(), 200);
    let listed: Value = http.get(format!("{}/api/v1/sync/changes", srv.ui)).send().await.unwrap().json().await.unwrap();
    let bodies: Vec<&str> = listed["changes"].as_array().unwrap().iter().filter_map(|c| c["body"].as_str()).collect();
    assert_eq!(bodies, [odd, theirs]);
    pass(&device).await;
    let here = device.store.last_change(of("notes"), "notes", "theirs").await.unwrap().unwrap();
    assert_eq!(here.body.as_deref(), Some(theirs));
}

#[tokio::test]
async fn a_deletion_follows_the_user_both_ways() {
    let (srv, store) = server().await;
    let (dev, device) = device(&srv.ui).await;
    dev.register(plugin("notes", vec![]), None).await;
    for key in ["gone-here", "gone-there"] {
        put(&device.store, "notes", "notes", key, json!(key)).await;
    }
    pass(&device).await;

    device.store.delete_doc(of("notes"), "notes", "gone-here", None).await.unwrap().unwrap();
    store.delete_doc(of("notes"), "notes", "gone-there", None).await.unwrap().unwrap();
    pass(&device).await;
    for side in [&store, &device.store] {
        assert!(side.docs(of("notes"), "notes", "", None, 10).await.unwrap().is_empty());
    }
    // Written again after, it goes on from there.
    put(&device.store, "notes", "notes", "gone-here", json!("back")).await;
    assert_eq!(pass(&device).await.conflicts, 0, "its own deletion coming back isn't one");
    assert_eq!(get(&store, "notes", "notes", "gone-here").await, Some(json!("back")));
}

#[tokio::test]
async fn a_follower_signs_in_as_its_user_and_moves_only_theirs() {
    let store = Store::in_memory().await.unwrap();
    let srv = Server::serve(
        AppState::new(Registry::new(), store.clone(), None, true)
            .with_login_secret(LOGIN_SECRET)
            .with_admins(["ada@example.com".to_owned()]),
    )
    .await;
    let ada = Scope { plugin: "notes", owner: "ada@example.com" };
    store
        .put_doc(Scope { owner: "bo@example.com", ..ada }, "notes", "bos", &json!("bo's"), None)
        .await
        .unwrap()
        .unwrap();

    let (dev, nobody) = device(&srv.ui).await;
    dev.register(plugin("notes", vec![]), None).await;
    let refused = follow::pass(&nobody).await;
    assert!(refused.error.as_deref().is_some_and(|e| e.contains("401")), "{refused:?}");

    let signed_in = Follow::new(&srv.ui, USER).passing_on("x-auth-request-email", "Ada@Example.com").unwrap();
    let device = state(Store::in_memory().await.unwrap()).following(signed_in);
    let dev = Server::serve(device.clone()).await;
    dev.register(plugin("notes", vec![]), None).await;
    put(&device.store, "notes", "notes", "adas", json!("ada's")).await;
    pass(&device).await;
    assert_eq!(store.doc(ada, "notes", "adas").await.unwrap().map(|d| d.value), Some(json!("ada's")));
    assert_eq!(get(&device.store, "notes", "notes", "bos").await, None, "another user's stays theirs");
}

/// Settings they may not keep there stay on the device; the rest goes on,
/// and once they may, the settings go too.
#[tokio::test]
async fn a_user_who_may_not_keep_settings_still_syncs_their_documents() {
    const ADA: &str = "ada@example.com";
    const BO: &str = "bo@example.com";
    let store = Store::in_memory().await.unwrap();
    let app = AppState::new(Registry::new(), store.clone(), None, true).with_login_secret(LOGIN_SECRET);
    let srv = Server::serve(app.with_admins([ADA.to_owned()])).await;
    let call = |method: reqwest::Method, path: &str, who: &str, body: Value| {
        let url = format!("{}/api/v1/{path}", srv.ui);
        let req = reqwest::Client::new().request(method, url).header("x-auth-request-email", who).json(&body);
        async move {
            let r = req.send().await.unwrap();
            assert!(r.status().is_success(), "{}", r.status());
            r.json::<Value>().await.unwrap()
        }
    };
    call(reqwest::Method::GET, "me", BO, Value::Null).await;
    let group = json!({ "label": "Lookers", "permissions": ["browse"] });
    let made = call(reqwest::Method::POST, "groups", ADA, group).await;
    let lookers = made["id"].as_str().unwrap();
    call(reqwest::Method::PUT, &format!("users/{BO}"), ADA, json!({ "group": lookers })).await;

    let follow = Follow::new(&srv.ui, USER).passing_on("x-auth-request-email", BO).unwrap();
    let device = state(Store::in_memory().await.unwrap()).following(follow);
    let dev = Server::serve(device.clone()).await;
    dev.register(plugin("notes", vec![]), None).await;
    patch_settings(&dev.ui, json!({ "theme": "dark" })).await;
    put(&device.store, "notes", "notes", "bos", json!("bo's")).await;

    pass(&device).await;
    let bos = Scope { plugin: "notes", owner: BO };
    assert_eq!(store.doc(bos, "notes", "bos").await.unwrap().map(|d| d.value), Some(json!("bo's")));
    assert_eq!(settings(&device.store).await, json!({ "theme": "dark" }), "kept here");
    assert!(store.settings(BO).await.unwrap().is_empty(), "and not there");
    assert!(follow::status(&device).await.unwrap().last_synced.is_some());

    call(reqwest::Method::PUT, &format!("users/{BO}"), ADA, json!({ "group": "user" })).await;
    pass(&device).await;
    assert_eq!(Value::Object(store.settings(BO).await.unwrap()), json!({ "theme": "dark" }));
}

/// What the user is shown of the following: when it last got through, what
/// waits to go, and why the last pass stopped short; and a pass run now
/// (before a game starts, after it closes), answering with the same.
#[tokio::test]
async fn the_status_says_when_it_last_synced_what_waits_and_why_it_stopped() {
    let reserved = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = reserved.local_addr().unwrap();
    drop(reserved);
    let (dev, device) = device(&format!("http://{addr}")).await;
    dev.register(plugin("notes", vec![UserCollection::new("paths").device_only()]), None).await;
    let http = reqwest::Client::new();
    let status = || async { http.get(format!("{}/api/v1/sync/status", dev.ui)).send().await.unwrap() };
    let now = || async {
        let r = http.post(format!("{}/api/v1/sync/now", dev.ui)).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.status());
        r.json::<Value>().await.unwrap()
    };

    let before: Value = status().await.json().await.unwrap();
    assert_eq!(before["following"], format!("http://{addr}"), "{before}");
    assert_eq!(
        (&before["last_tried"], &before["last_synced"], &before["error"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );

    put(&device.store, "notes", "notes", "a", json!("on the train")).await;
    put(&device.store, "notes", "paths", "cores", json!("kept here")).await;
    let offline = now().await;
    assert!(offline["error"].as_str().is_some_and(|e| e.contains("unreachable")), "{offline}");
    assert_eq!(offline["pending"], 1, "a device-only document never waits to go: {offline}");
    assert_eq!(offline["pending_by_plugin"], json!({ "notes": 1 }), "whose it is: {offline}");
    assert!(offline["last_tried"].is_string() && offline["last_synced"].is_null(), "{offline}");
    assert_eq!(status().await.json::<Value>().await.unwrap(), offline, "kept between calls");

    let store = Store::in_memory().await.unwrap();
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    common::spawn_on(listener, api::router(state(store.clone()))).await;
    let online = now().await;
    assert_eq!((&online["pending"], &online["error"]), (&json!(0), &Value::Null), "{online}");
    assert!(online["last_synced"].is_string(), "{online}");
    assert_eq!(get(&store, "notes", "notes", "a").await, Some(json!("on the train")));

    // A server following none says so, and a pass there does nothing.
    let (srv, _) = server().await;
    let none: Value = http.get(format!("{}/api/v1/sync/status", srv.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(none["following"], Value::Null, "{none}");
    let ran = http.post(format!("{}/api/v1/sync/now", srv.ui)).send().await.unwrap();
    assert_eq!(ran.json::<Value>().await.unwrap(), none);
}

/// Changes the user's settings on `server` (its UI's address): only the keys sent.
async fn patch_settings(server: &str, patch: Value) {
    let r = reqwest::Client::new().patch(format!("{server}/api/v1/settings")).json(&patch).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.status());
}

async fn settings(store: &Store) -> Value {
    Value::Object(store.settings(USER).await.unwrap())
}

#[tokio::test]
async fn a_viewer_order_set_on_one_device_follows_the_user() {
    let (srv, store) = server().await;
    let (laptop, at_laptop) = device(&srv.ui).await;
    let (phone, at_phone) = device(&srv.ui).await;

    let laptops = json!({ "laptop": { "game": ["emulator/browser", "streamer/host"] } });
    patch_settings(&laptop.ui, json!({ "viewer_order": laptops, "theme": "dark" })).await;
    pass(&at_laptop).await;
    assert_eq!(settings(&store).await, json!({ "viewer_order": laptops, "theme": "dark" }), "on the server");
    pass(&at_phone).await;
    assert_eq!(settings(&at_phone.store).await, settings(&store).await, "and on the user's other device");

    // Newest wins per top-level key: each device's own change kept.
    let both = json!({
        "laptop": { "game": ["emulator/browser", "streamer/host"] },
        "phone": { "game": ["streamer/host"] },
    });
    patch_settings(&laptop.ui, json!({ "theme": "light" })).await;
    patch_settings(&phone.ui, json!({ "viewer_order": both })).await;
    pass(&at_phone).await;
    pass(&at_laptop).await;
    pass(&at_phone).await;
    let merged = json!({ "viewer_order": both, "theme": "light" });
    for (side, at) in [("server", &store), ("laptop", &at_laptop.store), ("phone", &at_phone.store)] {
        assert_eq!(settings(at).await, merged, "{side}");
    }

    // A key removed is removed everywhere; then nothing more to do.
    patch_settings(&phone.ui, json!({ "theme": null })).await;
    pass(&at_phone).await;
    pass(&at_laptop).await;
    assert_eq!(settings(&at_laptop.store).await, json!({ "viewer_order": both }));
    assert_eq!(pass(&at_laptop).await, PassReport::default());
}

/// A login the test gives and takes away.
#[derive(Clone, Default)]
struct Lent(Arc<Mutex<Option<&'static str>>>);

#[async_trait::async_trait]
impl SignedIn for Lent {
    async fn token(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().map(str::to_owned))
    }
}

/// Behind a login: called with the token its login has at each call; with
/// none it takes, the server's sign-in page is never read as an answer:
/// it's said, and what waits to go still does once they're signed in.
#[tokio::test]
async fn a_server_wanting_a_login_is_said_and_what_waits_still_goes() {
    let store = Store::in_memory().await.unwrap();
    let app = palantarr_server::testing::login_proxy(api::router(state(store.clone())), None, |t| t != "revoked");
    let url = common::spawn(app).await;
    let login = Lent::default();
    let follow = Follow::new(&url, USER).signed_in_by(Arc::new(login.clone()));
    let device = state(Store::in_memory().await.unwrap()).following(follow);
    let dev = Server::serve(device.clone()).await;
    dev.register(plugin("notes", vec![]), None).await;
    put(&device.store, "notes", "notes", "a", json!("on the train")).await;

    for token in [None, Some("revoked")] {
        *login.0.lock().unwrap() = token;
        follow::pass(&device).await;
        let status = follow::status(&device).await.unwrap();
        assert!(status.sign_in, "{status:?}");
        assert!(status.error.as_deref().is_some_and(|e| e.contains("sign in again")), "{status:?}");
        assert_eq!(status.pending, 1);
    }
    for (token, value) in [("one", "on the train"), ("another", "home")] {
        *login.0.lock().unwrap() = Some(token);
        put(&device.store, "notes", "notes", "a", json!(value)).await;
        pass(&device).await;
        let status = follow::status(&device).await.unwrap();
        assert_eq!((status.sign_in, status.pending), (false, 0), "{status:?}");
        assert_eq!(get(&store, "notes", "notes", "a").await, Some(json!(value)));
    }
}
