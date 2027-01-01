//! Files kept for a user, through real servers: sent and read by the plugin
//! they're for, and carried between a device and the server it follows
//! before the documents that name them.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::{Fixed, LOGIN_SECRET, Server};
use palantarr_sdk::{
    DOC_MAX_BYTES, Manifest, Registered, USER_FILE_MAX_BYTES, UserCollection, UserFile, UserFileState, conflict_key,
};
use palantarr_server::{
    api::AppState,
    follow::{self, Follow, PassReport},
    registry::Registry,
};
use palantarr_store::{Store, plugin_data::Scope, user_files::digest_of};
use serde_json::{Value, json};

/// The one user of a device, and of a server without login.
const USER: &str = "default";
const BYTES: &str = "application/octet-stream";
const FILES: &str = "files";
const HERE: Scope = Scope { plugin: "sync", owner: USER };

fn plugin() -> Fixed {
    let files = UserCollection::new(FILES).with_files();
    Fixed(Manifest { user_collections: vec![files], ..Manifest::new("sync", "Sync", "1") })
}

fn state(store: &Store, login: bool) -> AppState {
    AppState::new(Registry::new(), store.clone(), None, login).with_login_secret(LOGIN_SECRET)
}

/// A server with the plugin on it, and its store.
async fn server(login: bool) -> (Server, Store) {
    let store = Store::in_memory().await.unwrap();
    let server = Server::serve(state(&store, login)).await;
    assert!(server.register(plugin(), None).await.status().is_success());
    (server, store)
}

/// A device following `url`, as `user` there if it has a login.
async fn device(url: &str, user: Option<&str>) -> AppState {
    let follow = Follow::new(url, USER);
    let follow = match user {
        Some(user) => follow.passing_on("x-auth-request-email", user).unwrap(),
        None => follow,
    };
    let state = state(&Store::in_memory().await.unwrap(), false).following(follow);
    assert!(Server::serve(state.clone()).await.register(plugin(), None).await.status().is_success());
    state
}

fn named(bytes: &[u8]) -> UserFile {
    UserFile { sha256: digest_of(bytes), size: bytes.len() as u64 }
}

fn entry(bytes: &[u8]) -> Value {
    json!({ "path": "slot.sav", "file": named(bytes) })
}

/// Keeps `bytes`, and the document at `key` naming them.
async fn save(store: &Store, s: Scope<'_>, key: &str, bytes: &[u8]) {
    let file = named(bytes);
    let mut state = store.user_file_state(s, &file).await.unwrap();
    while !state.held {
        let from = usize::try_from(state.got).unwrap();
        let part = bytes[from..bytes.len().min(from + (8 << 20))].to_vec();
        state = store.add_to_user_file(s, &file, state.got, part).await.unwrap().unwrap();
    }
    store.put_doc(s, FILES, key, &entry(bytes), None).await.unwrap().unwrap();
}

async fn bytes(store: &Store, s: Scope<'_>, bytes: &[u8]) -> Option<Vec<u8>> {
    store.user_file_part(s, &digest_of(bytes), 0, u64::MAX).await.unwrap()
}

async fn doc(store: &Store, s: Scope<'_>, key: &str) -> Option<Value> {
    store.doc(s, FILES, key).await.unwrap().map(|d| d.value)
}

async fn pass(device: &AppState) -> PassReport {
    let report = follow::pass(device).await;
    assert_eq!(report.error, None, "{report:?}");
    report
}

fn large() -> Vec<u8> {
    let bytes: Vec<u8> = (0..2_500_000u32).map(|n| (n % 239) as u8).collect();
    assert!(bytes.len() > 2 * DOC_MAX_BYTES);
    bytes
}

/// On the UI's port: kept, asked about and read, as who may keep settings.
#[tokio::test]
async fn a_file_is_sent_in_parts_before_the_document_naming_it() {
    let (server, store) = server(true).await;
    let http = reqwest::Client::new();
    let file = named(b"a save");
    let at = format!("{}/api/v1/sync/files/sync/{}", server.ui, file.sha256);
    let ada = |r: reqwest::RequestBuilder| r.header("x-auth-request-email", "ada@example.com").send();
    let put = |body: Value| {
        let body = json!({ "body": body.to_string(), "written_at": "2026-12-27T10:00:00Z" });
        ada(http.put(format!("{}/api/v1/sync/docs/sync/files/a", server.ui)).json(&body))
    };
    assert_eq!(put(entry(b"a save")).await.unwrap().status(), 422, "its bytes come first");
    assert!(put(json!({ "path": "none" })).await.unwrap().status().is_success(), "one naming none may");

    let state: UserFileState = ada(http.put(format!("{at}?size=6&at=0")).header("content-type", BYTES).body("a s"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(state, UserFileState { held: false, got: 3 });
    assert_eq!(ada(http.get(&at)).await.unwrap().status(), 404, "not whole");
    let wrong = ada(http.put(format!("{at}?size=6&at=3")).header("content-type", BYTES).body("ale")).await.unwrap();
    assert_eq!(wrong.status(), 422);
    let state: UserFileState = ada(http.put(format!("{at}?size=6&at=0")).header("content-type", BYTES).body("a save"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(state.held);
    assert!(put(entry(b"a save")).await.unwrap().status().is_success());
    assert_eq!(ada(http.get(format!("{at}?from=2&len=3"))).await.unwrap().text().await.unwrap(), "sav");

    let over = format!("{at}?size={}&at=0", USER_FILE_MAX_BYTES + 1);
    assert_eq!(ada(http.put(&over).header("content-type", BYTES).body("a")).await.unwrap().status(), 413);
    assert_eq!(ada(http.put(&over).header("content-type", "text/plain").body("a")).await.unwrap().status(), 415);
    let elsewhere = http.put(format!("{}/api/v1/settings", server.ui)).header("content-type", BYTES).body("{}");
    assert_eq!(ada(elsewhere).await.unwrap().status(), 415, "bytes are taken only as a file");
    let bad = format!("{}/api/v1/sync/files/sync/..%2F..%2Fetc?size=1&at=0", server.ui);
    assert!(ada(http.put(bad).header("content-type", BYTES).body("a")).await.unwrap().status().is_client_error());
    // To anyone else it isn't there.
    let bo = http.get(&at).header("x-auth-request-email", "bo@example.com").send().await.unwrap();
    assert_eq!(bo.status(), 404);
    let other = format!("{}/api/v1/sync/files/other/{}", server.ui, file.sha256);
    assert_eq!(ada(http.get(other)).await.unwrap().status(), 404);
    assert!(http.get(&at).send().await.unwrap().status().is_client_error(), "no one signed in");
    assert_eq!(bytes(&store, Scope { plugin: "sync", owner: "ada@example.com" }, b"a save").await.unwrap(), b"a save");
}

#[tokio::test]
async fn a_files_bytes_arrive_before_its_entry() {
    let (server, store) = server(false).await;
    let (one, two) = (device(&server.ui, None).await, device(&server.ui, None).await);
    let large = large();
    save(&one.store, HERE, "slot", &large).await;
    assert_eq!(pass(&one).await.pushed, 1);
    assert_eq!(doc(&store, HERE, "slot").await, Some(entry(&large)));
    assert_eq!(bytes(&store, HERE, &large).await.unwrap(), large);
    assert_eq!(pass(&two).await.pulled, 1);
    assert_eq!(doc(&two.store, HERE, "slot").await, Some(entry(&large)));
    assert_eq!(bytes(&two.store, HERE, &large).await.unwrap(), large);
    assert_eq!(pass(&two).await, PassReport::default(), "in step");

    // One whose bytes aren't there to send stays, said, and holds up nothing else.
    one.store.put_doc(HERE, FILES, "gone", &entry(b"never kept"), None).await.unwrap().unwrap();
    save(&one.store, HERE, "after", b"after").await;
    let report = follow::pass(&one).await;
    assert!(report.error.unwrap().contains("isn't on this device"));
    assert_eq!((doc(&store, HERE, "gone").await, report.pushed), (None, 1));
    assert_eq!(doc(&store, HERE, "after").await, Some(entry(b"after")));
    // There again, it goes.
    save(&one.store, HERE, "gone", b"never kept").await;
    pass(&one).await;
    assert_eq!(bytes(&store, HERE, b"never kept").await.unwrap(), b"never kept");
}

/// Changed on a device and the server: both documents, and both's bytes,
/// are on both.
#[tokio::test]
async fn a_conflict_keeps_both_files() {
    let (server, store) = server(false).await;
    let (one, two) = (device(&server.ui, None).await, device(&server.ui, None).await);
    save(&one.store, HERE, "slot", b"first").await;
    pass(&one).await;
    pass(&two).await;
    save(&one.store, HERE, "slot", b"from one").await;
    save(&two.store, HERE, "slot", b"from two").await;
    let written = two.store.last_change(HERE, FILES, "slot").await.unwrap().unwrap().written_at;
    pass(&one).await;
    assert_eq!(pass(&two).await.conflicts, 1);
    pass(&one).await;
    let copy = conflict_key("slot", written);
    for side in [&store, &one.store, &two.store] {
        assert_eq!(doc(side, HERE, "slot").await, Some(entry(b"from one")));
        assert_eq!(doc(side, HERE, &copy).await, Some(entry(b"from two")));
        for file in [&b"from one"[..], b"from two"] {
            assert_eq!(bytes(side, HERE, file).await.unwrap(), file);
        }
    }
}

/// Written by its plugin, a document naming a file goes now; any other
/// waits its turn, as a place in a book does.
#[tokio::test]
async fn a_file_kept_here_goes_to_the_server_at_once() {
    const NOTES: &str = "notes";
    let (server, store) = server(false).await;
    let state = state(&Store::in_memory().await.unwrap(), false).following(Follow::new(&server.ui, USER));
    let device = Server::serve(state.clone()).await;
    let key = device.register(plugin(), None).await.json::<Registered>().await.unwrap().key;
    save(&state.store, HERE, "first", b"first").await;
    tokio::spawn(follow::run(state.clone()));
    let there = async |collection: &str, key: &str, within: u64| {
        let found = async || store.doc(HERE, collection, key).await.unwrap().is_some();
        let (within, every) = (Duration::from_secs(within), Duration::from_millis(100));
        palantarr_sdk::testing::eventually_within(within, every, found, |found| *found).await
    };
    assert!(there(FILES, "first", 60).await, "a first pass");

    let write = |collection: &str| {
        let at = format!("{}/api/v1/store/users/{USER}/{collection}/again", device.plugins);
        reqwest::Client::new().put(at).bearer_auth(&key).json(&entry(b"first")).send()
    };
    assert!(write(NOTES).await.unwrap().status().is_success());
    assert!(!there(NOTES, "again", 3).await, "its turn hasn't come");
    assert!(write(FILES).await.unwrap().status().is_success());
    // Its turn is half a minute from the first pass.
    assert!(there(FILES, "again", 20).await, "well before its turn");
}

/// Bytes the server lost come once another device has sent them again; the
/// document came without, and everything after it.
#[tokio::test]
async fn a_file_the_server_lost_is_looked_for_again() {
    let (server, store) = server(false).await;
    store.put_doc(HERE, FILES, "slot", &entry(b"lost"), None).await.unwrap().unwrap();
    save(&store, HERE, "other", b"other").await;
    let one = device(&server.ui, None).await;
    assert_eq!(pass(&one).await.pulled, 2);
    assert_eq!(bytes(&one.store, HERE, b"lost").await, None);
    assert_eq!(bytes(&one.store, HERE, b"other").await.unwrap(), b"other");
    save(&store, HERE, "slot again", b"lost").await;
    store.delete_doc(HERE, FILES, "slot again", None).await.unwrap().unwrap();
    pass(&one).await;
    assert_eq!(bytes(&one.store, HERE, b"lost").await.unwrap(), b"lost");
}

#[tokio::test]
async fn another_servers_user_gets_none_of_these_files() {
    let (home, _) = server(true).await;
    let (away, away_store) = server(true).await;
    let (ada, bo) = ("ada@example.com", "bo@example.com");
    let of = |owner| Scope { plugin: "sync", owner };
    let one = device(&home.ui, Some(ada)).await;
    save(&one.store, HERE, "slot", b"ada's").await;
    pass(&one).await;
    // Bo's device, on the same server: none of ada's, by document or digest.
    let two = device(&home.ui, Some(bo)).await;
    assert_eq!(pass(&two).await, PassReport::default());
    two.store.put_doc(HERE, FILES, "guess", &entry(b"ada's"), None).await.unwrap().unwrap();
    assert!(follow::pass(&two).await.error.is_some(), "no bytes of it to send");
    assert_eq!(bytes(&two.store, HERE, b"ada's").await, None, "nor fetched by its digest");
    // Ada on another server: nothing of this one's is there.
    let three = device(&away.ui, Some(ada)).await;
    assert_eq!(pass(&three).await, PassReport::default());
    assert_eq!(bytes(&away_store, of(ada), b"ada's").await, None);
}

/// A guest, who may keep no settings, fills no server with files.
#[tokio::test]
async fn one_who_may_keep_no_settings_sends_no_files() {
    let (server, store) = server(true).await;
    let http = reqwest::Client::new();
    let as_ada = |r: reqwest::RequestBuilder| r.header("x-auth-request-email", "ada@example.com").send();
    assert!(as_ada(http.get(format!("{}/api/v1/me", server.ui))).await.unwrap().status().is_success());
    let guest = json!({ "group": "guest" });
    let added =
        as_ada(http.put(format!("{}/api/v1/users/gil@example.com/expected", server.ui)).json(&guest)).await.unwrap();
    assert!(added.status().is_success(), "{}", added.text().await.unwrap());
    let one = device(&server.ui, Some("gil@example.com")).await;
    save(&one.store, HERE, "slot", b"gil's").await;
    assert!(follow::pass(&one).await.error.is_some());
    assert_eq!(doc(&store, Scope { plugin: "sync", owner: "gil@example.com" }, "slot").await, None);
    assert_eq!(bytes(&one.store, HERE, b"gil's").await.unwrap(), b"gil's", "it stays on the device");
}

/// By its own key a plugin writes a file only for a user it keeps something for.
#[tokio::test]
async fn a_plugin_sends_a_file_only_for_a_user_it_keeps_something_for() {
    let store = Store::in_memory().await.unwrap();
    let server = Server::serve(state(&store, true)).await;
    let registered: Registered = server.register(plugin(), None).await.json().await.unwrap();
    let key = registered.key;
    let ada = Scope { plugin: "sync", owner: "ada@example.com" };
    save(&store, ada, "slot", b"first").await;
    let http = reqwest::Client::new();
    let at = |user: &str| format!("{}/api/v1/files/users/{user}/{}", server.plugins, named(b"a save").sha256);
    let put = |user: &str| {
        let to = format!("{}?size=6&at=0", at(user));
        http.put(to).bearer_auth(&key).header("content-type", BYTES).body("a save").send()
    };
    assert_eq!(put("bo@example.com").await.unwrap().status(), 403);
    assert_eq!(put("a%0Ab").await.unwrap().status(), 400);
    let sent: UserFileState = put(ada.owner).await.unwrap().json().await.unwrap();
    assert!(sent.held);
    let get = |url: String| http.get(url).bearer_auth(&key).send();
    let asked: UserFileState = get(format!("{}/state?size=6", at(ada.owner))).await.unwrap().json().await.unwrap();
    assert!(asked.held);
    assert_eq!(get(at(ada.owner)).await.unwrap().text().await.unwrap(), "a save");
    assert_eq!(get(at("bo@example.com")).await.unwrap().status(), 404);
}
