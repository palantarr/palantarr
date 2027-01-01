//! What the emulator keeps through the plugin's app, called as the server
//! calls it: in-game saves, save-state slots and settings, each kept as the
//! signed-in user's own.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use palantarr_plugin_emulatorjs_integration::EmulatorJs;
use palantarr_sdk::{
    DOC_MAX_BYTES, GRANT_HEADER, KEY_HEADER, USER_FILE_MAX_BYTES, USER_HEADER, USER_PERMISSIONS_HEADER, http,
    runtime::{Expect, Served},
    testing::FakeServer,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The plugin, registered with a fake server.
async fn plugin() -> (FakeServer, String, Served) {
    let server = FakeServer::start().await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let url = bound.url.clone();
    let served = bound.serve(EmulatorJs, server.url(), None);
    served.host.register().await.unwrap();
    (server, url, served)
}

/// Calls `method {path}` on the plugin's app at `plugin` as `user`.
async fn call(plugin: &str, method: &str, path: &str, user: &str, body: Option<Value>) -> (u16, Value) {
    let url = format!("{plugin}/v1/app/{path}");
    let client = http::Client::new();
    let mut req = if method == "POST" { client.post(url) } else { client.get(url) };
    // The fake server takes a grant to be its user's id.
    req = req
        .header(KEY_HEADER, "fake-key")
        .header(USER_HEADER, user)
        .header(USER_PERMISSIONS_HEADER, "browse")
        .header(GRANT_HEADER, user);
    if let Some(b) = body {
        req = req.json(&b).unwrap();
    }
    let r = req.send().await.unwrap();
    (r.status(), r.json().unwrap_or(Value::Null))
}

/// The most of a file the screen sends, or is given, at a time: as base64 in
/// a body, within what the server passes on (`DOC_MAX_BYTES`).
const PART: usize = 700 * 1024;

/// Sends `bytes` to the plugin in parts as `user`: the file a state names.
async fn sent(plugin: &str, user: &str, bytes: &[u8]) -> Value {
    let sha256 = hex::encode(Sha256::digest(bytes));
    let mut at = 0;
    for part in bytes.chunks(PART) {
        let body = json!({ "size": bytes.len(), "at": at, "data": BASE64.encode(part) });
        assert!(body.to_string().len() <= DOC_MAX_BYTES, "a part passes the server");
        let (status, state) = call(plugin, "POST", &format!("parts/{sha256}"), user, Some(body)).await;
        assert_eq!(status, 200, "{state}");
        at += part.len();
        assert_eq!(state, json!({ "held": at == bytes.len(), "got": at }));
    }
    json!({ "sha256": sha256, "size": bytes.len() })
}

/// What a document of `collection` holds `data` (base64) by: itself, or for
/// a state the file it names, sent first.
async fn holding(plugin: &str, user: &str, collection: &str, data: &str) -> Value {
    match collection {
        "saves" => json!({ "file": sent(plugin, user, &BASE64.decode(data).unwrap()).await }),
        _ => json!({ "data": data }),
    }
}

#[tokio::test]
async fn an_in_game_save_is_kept_as_the_users_own() {
    let (server, plugin, _served) = plugin().await;

    let (status, saved) =
        call(&plugin, "POST", "sram/games:g1", "alice", Some(json!({ "data": "AA==", "title": "Game One" }))).await;
    assert_eq!(status, 200, "{saved}");
    let (_, hers) = call(&plugin, "GET", "sram/games:g1", "alice", None).await;
    assert_eq!(hers, json!({ "found": true, "version": 1, "data": "AA==" }));

    // Listed for her, by key and title, and deleted by its key.
    let (_, listed) = call(&plugin, "GET", "sram", "alice", None).await;
    assert_eq!(listed["items"][0]["key"], "games:g1", "{listed}");
    assert_eq!(listed["items"][0]["title"], "Game One", "{listed}");
    assert_eq!(listed["items"][0]["bytes"], 6, "{listed}");

    // Kept in her store under the game's key, nothing in the plugin's own.
    let host = server.host();
    assert!(host.store_of("alice").get::<Value>("sram", "games:g1").await.unwrap().is_some());
    assert!(host.store().list_all::<Value>("sram", "", None).await.unwrap().is_empty());

    let (status, deleted) = call(&plugin, "POST", "sram/games:g1/delete", "alice", None).await;
    assert_eq!((status, deleted), (200, json!({ "deleted": true })));
    let (_, gone) = call(&plugin, "GET", "sram/games:g1", "alice", None).await;
    assert_eq!(gone["found"], false, "{gone}");
}

#[tokio::test]
async fn one_users_saves_are_not_anothers() {
    let (_server, plugin, _served) = plugin().await;
    for (path, data) in [
        ("sram/games:g1", json!({ "data": "AA==" })),
        ("saves/games:g1:1", holding(&plugin, "alice", "saves", "AQ==").await),
        ("settings/emulatorjs", json!({ "data": { "ejs-settings": "{}" } })),
    ] {
        let (status, saved) = call(&plugin, "POST", path, "alice", Some(data)).await;
        assert_eq!(status, 200, "{path}: {saved}");
        let (_, his) = call(&plugin, "GET", path, "bob", None).await;
        assert_eq!(his["found"], false, "{path}, another user's: {his}");
        let (_, deleted) = call(&plugin, "POST", &format!("{path}/delete"), "bob", None).await;
        assert_eq!(deleted, json!({ "deleted": false }), "{path}: his delete reaches only his own");
        let (_, hers) = call(&plugin, "GET", path, "alice", None).await;
        assert_eq!(hers["found"], true, "{path}: {hers}");
    }
    for collection in ["sram", "saves", "settings"] {
        let (_, listed) = call(&plugin, "GET", collection, "bob", None).await;
        assert_eq!(listed, json!({ "items": [] }), "{collection}");
    }
}

#[tokio::test]
async fn a_save_over_its_cap_is_refused() {
    let (server, plugin, _served) = plugin().await;
    let over = "A".repeat(600 * 1024);
    let (status, refused) = call(&plugin, "POST", "sram/games:g1", "alice", Some(json!({ "data": over }))).await;
    assert_eq!(status, 422, "{refused}");
    assert!(refused.to_string().contains("512 KiB"), "says its cap: {refused}");
    assert!(server.host().store_of("alice").get::<Value>("sram", "games:g1").await.unwrap().is_none());
}

#[tokio::test]
async fn a_state_larger_than_a_document_is_kept_and_read_back() {
    let (server, plugin, _served) = plugin().await;
    let state: Vec<u8> = (0..2 * DOC_MAX_BYTES + 5).map(|i| (i % 251) as u8).collect();
    let file = sent(&plugin, "alice", &state).await;
    let body = json!({ "file": file, "title": "Game One" });
    let (status, saved) = call(&plugin, "POST", "saves/games:g1:1", "alice", Some(body)).await;
    assert_eq!((status, &saved["bytes"]), (200, &json!(state.len())), "{saved}");
    assert_eq!(server.user_file("alice", file["sha256"].as_str().unwrap()).unwrap(), state);

    let (_, kept) = call(&plugin, "GET", "saves/games:g1:1", "alice", None).await;
    assert_eq!((&kept["found"], &kept["file"]), (&json!(true), &file), "{kept}");
    let mut read = vec![];
    while read.len() < state.len() {
        let path = format!("parts/{}?from={}", file["sha256"].as_str().unwrap(), read.len());
        let (status, part) = call(&plugin, "GET", &path, "alice", None).await;
        assert_eq!(status, 200, "{part}");
        let part = BASE64.decode(part["data"].as_str().unwrap()).unwrap();
        assert!(!part.is_empty() && part.len() <= PART);
        read.extend(part);
    }
    assert!(read == state, "the bytes sent");

    // Listed by its own size, and nobody else's to read.
    let (_, listed) = call(&plugin, "GET", "saves", "alice", None).await;
    assert_eq!(listed["items"][0]["bytes"], json!(state.len()), "{listed}");
    let (status, _) = call(&plugin, "GET", &format!("parts/{}", file["sha256"].as_str().unwrap()), "bob", None).await;
    assert_eq!(status, 422);
}

#[tokio::test]
async fn a_state_cut_off_goes_on_from_where_it_got() {
    let (_server, plugin, _served) = plugin().await;
    let state = vec![7u8; PART + 9];
    let path = format!("parts/{}", hex::encode(Sha256::digest(&state)));
    let size = format!("{path}?size={}", state.len());
    assert_eq!(call(&plugin, "GET", &size, "alice", None).await, (200, json!({ "held": false, "got": 0 })));
    let first = json!({ "size": state.len(), "at": 0, "data": BASE64.encode(&state[..PART]) });
    call(&plugin, "POST", &path, "alice", Some(first)).await;
    assert_eq!(call(&plugin, "GET", &size, "alice", None).await, (200, json!({ "held": false, "got": PART })));
}

#[tokio::test]
async fn a_state_is_refused_without_its_bytes_or_past_the_most_a_file_holds() {
    let (server, plugin, _served) = plugin().await;
    let sha256 = "0f".repeat(32);
    for body in [json!({ "file": { "sha256": sha256, "size": 3 } }), json!({ "data": "AQ==" })] {
        let (status, refused) = call(&plugin, "POST", "saves/games:g1:1", "alice", Some(body)).await;
        assert_ne!(status, 200, "{refused}");
    }
    assert!(server.host().store_of("alice").get::<Value>("saves", "games:g1:1").await.unwrap().is_none());
    let over = json!({ "size": USER_FILE_MAX_BYTES + 1, "at": 0, "data": "AQ==" });
    let (status, refused) = call(&plugin, "POST", &format!("parts/{sha256}"), "alice", Some(over)).await;
    assert_eq!(status, 422, "{refused}");
    assert!(refused.to_string().contains("larger"), "says why: {refused}");
    let (status, _) = call(&plugin, "GET", "parts/..%2Fx", "alice", None).await;
    assert_ne!(status, 200);
}

#[tokio::test]
async fn a_slot_keeps_its_own_state() {
    let (_server, plugin, _served) = plugin().await;
    let states = [holding(&plugin, "alice", "saves", "AQ==").await, holding(&plugin, "alice", "saves", "Ag==").await];
    for (slot, state) in [1, 2].into_iter().zip(&states) {
        let (status, saved) =
            call(&plugin, "POST", &format!("saves/games:g1:{slot}"), "alice", Some(state.clone())).await;
        assert_eq!(status, 200, "{saved}");
    }
    let (_, one) = call(&plugin, "GET", "saves/games:g1:1", "alice", None).await;
    let (_, two) = call(&plugin, "GET", "saves/games:g1:2", "alice", None).await;
    assert_eq!((&one["file"], &two["file"]), (&states[0]["file"], &states[1]["file"]));
    let (_, listed) = call(&plugin, "GET", "saves", "alice", None).await;
    let keys: Vec<&str> = listed["items"].as_array().unwrap().iter().map(|i| i["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["games:g1:1", "games:g1:2"]);
}

/// `key`'s copy from another device, as the sync keeps it on a conflict
/// (`keep_both`), written at 2026-12-14 10:11:12.345 UTC.
fn copy_of(key: &str) -> String {
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-14T10:11:12.345Z").unwrap().to_utc();
    palantarr_sdk::conflict_key(key, at)
}

/// The path of `key` in `collection`, for a URL: a copy's `#` encoded.
fn path_of(collection: &str, key: &str) -> String {
    format!("{collection}/{}", key.replace('#', "%23"))
}

#[tokio::test]
async fn a_save_changed_on_both_sides_keeps_both() {
    let (server, plugin, _served) = plugin().await;
    let store = server.host().store_of("alice");
    // The server's copy keeps the key; the device's is beside it, as the
    // sync left them.
    for (collection, key, here, there) in [
        ("sram", "games:g1", json!({ "data": "AA==" }), json!({ "data": "AQ==" })),
        (
            "saves",
            "games:g1:2",
            holding(&plugin, "alice", "saves", "Ag==").await,
            holding(&plugin, "alice", "saves", "Aw==").await,
        ),
        ("settings", "emulatorjs", json!({ "data": { "volume": "0.5" } }), json!({ "data": { "volume": "0.1" } })),
    ] {
        let field = if collection == "saves" { "file" } else { "data" };
        let doc = |held: &Value| json!({ field: held[field], "title": "Game One" });
        store.put(collection, key, &doc(&here), Expect::Any).await.unwrap().unwrap();
        store.put(collection, &copy_of(key), &doc(&there), Expect::Any).await.unwrap().unwrap();

        // Listed as its own entry, labelled whose and when.
        let (_, listed) = call(&plugin, "GET", collection, "alice", None).await;
        let items = listed["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{collection}: {listed}");
        assert_eq!(items[0]["key"], key, "{listed}");
        assert!(items[0].get("conflict").is_none(), "the server's is the document: {listed}");
        assert_eq!(items[1]["key"], copy_of(key), "{listed}");
        assert_eq!(
            items[1]["conflict"],
            json!({ "of": key, "at": "2026-12-14T10:11:12.345Z" }),
            "{collection}: {listed}"
        );

        // Read by its key, like any other; never written over by the plugin.
        let (status, read) = call(&plugin, "GET", &path_of(collection, &copy_of(key)), "alice", None).await;
        assert_eq!((status, &read[field]), (200, &there[field]), "{collection}: {read}");
        let (status, refused) =
            call(&plugin, "POST", &path_of(collection, &copy_of(key)), "alice", Some(doc(&here))).await;
        assert_eq!(status, 422, "{collection}: a copy is kept or deleted, not written: {refused}");
        // Nothing dropped: the server's is still the document.
        let (_, server_copy) = call(&plugin, "GET", &format!("{collection}/{key}"), "alice", None).await;
        assert_eq!(server_copy[field], here[field], "{collection}");
    }
}

#[tokio::test]
async fn keeping_a_copy_makes_it_the_document() {
    let (server, plugin, _served) = plugin().await;
    let store = server.host().store_of("alice");
    store.put("sram", "games:g1", &json!({ "data": "AA==" }), Expect::Any).await.unwrap().unwrap();
    let copy = copy_of("games:g1");
    store.put("sram", &copy, &json!({ "data": "AQ==", "title": "Game One" }), Expect::Any).await.unwrap().unwrap();

    let (status, kept) = call(&plugin, "POST", &format!("{}/keep", path_of("sram", &copy)), "alice", None).await;
    assert_eq!((status, kept.clone()), (200, json!({ "kept": "games:g1" })), "{kept}");
    let (_, game) = call(&plugin, "GET", "sram/games:g1", "alice", None).await;
    assert_eq!(game["data"], "AQ==", "the game's save is the copy's: {game}");
    let (_, listed) = call(&plugin, "GET", "sram", "alice", None).await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "the copy is gone: {listed}");

    // Only a copy is kept over its document, and only one that's there.
    let (status, _) = call(&plugin, "POST", "sram/games:g1/keep", "alice", None).await;
    assert_eq!(status, 422);
    let (status, _) = call(&plugin, "POST", &format!("{}/keep", path_of("sram", &copy)), "alice", None).await;
    assert_eq!(status, 422, "kept already");

    // Deleted like any other.
    let state = holding(&plugin, "alice", "saves", "AQ==").await;
    store.put("saves", &copy_of("games:g1:1"), &state, Expect::Any).await.unwrap().unwrap();
    let (_, deleted) =
        call(&plugin, "POST", &format!("{}/delete", path_of("saves", &copy_of("games:g1:1"))), "alice", None).await;
    assert_eq!(deleted, json!({ "deleted": true }));
}

/// Saves `data` at `path` for alice as the browser `writer`, which last
/// read or wrote `version` of it (0: none).
async fn save(plugin: &str, path: &str, writer: &str, version: i64, data: &str) -> Value {
    let mut body = holding(plugin, "alice", path.split('/').next().unwrap(), data).await;
    body["title"] = json!("Game One");
    body["version"] = json!(version);
    body["writer"] = json!(writer);
    let (status, saved) = call(plugin, "POST", path, "alice", Some(body)).await;
    assert_eq!(status, 200, "{path}: {saved}");
    saved
}

/// Alice's documents in `collection`: each one's data, and whether it's a
/// second copy.
async fn kept_in(server: &FakeServer, collection: &str) -> Vec<(String, bool)> {
    let docs = server.host().store_of("alice").list_all::<Value>(collection, "", None).await.unwrap();
    let held = |doc: &Value| match doc["file"]["sha256"].as_str() {
        Some(sha256) => BASE64.encode(server.user_file("alice", sha256).unwrap()),
        None => doc["data"].as_str().unwrap().to_owned(),
    };
    docs.iter().map(|d| (held(&d.value), d.key.contains("#conflict-"))).collect()
}

fn doc(data: &str) -> (String, bool) {
    (data.to_owned(), false)
}

fn copy(data: &str) -> (String, bool) {
    (data.to_owned(), true)
}

#[tokio::test]
async fn a_game_saved_in_two_browsers_keeps_both_saves() {
    let (server, plugin, _served) = plugin().await;
    for (collection, key) in [("sram", "games:g1"), ("saves", "games:g1:1")] {
        let path = format!("{collection}/{key}");
        // Both open the game with the same save, then each saves its own.
        let first = save(&plugin, &path, "before", 0, "AA==").await["version"].as_i64().unwrap_or(0);
        save(&plugin, &path, "a", first, "AQ==").await;
        let second = save(&plugin, &path, "b", first, "Ag==").await;
        assert_eq!(kept_in(&server, collection).await, [doc("AQ=="), copy("Ag==")], "{collection}: neither is lost");

        // The second is told where its save is, and it's listed as a copy.
        let (_, listed) = call(&plugin, "GET", collection, "alice", None).await;
        assert_eq!(listed["items"][1]["key"], second["copy"], "{listed}");
        assert_eq!(listed["items"][1]["conflict"]["of"], key, "{listed}");

        // Going on in the second is one copy, its latest, not one a save.
        save(&plugin, &path, "b", first, "Aw==").await;
        assert_eq!(kept_in(&server, collection).await, [doc("AQ=="), copy("Aw==")], "{collection}");
        // A third is a copy of its own.
        save(&plugin, &path, "c", first, "BA==").await;
        assert_eq!(kept_in(&server, collection).await, [doc("AQ=="), copy("Aw=="), copy("BA==")], "{collection}");
    }
}

#[tokio::test]
async fn two_browsers_first_saves_are_both_kept() {
    let (server, plugin, _served) = plugin().await;
    save(&plugin, "sram/games:g1", "a", 0, "AQ==").await;
    save(&plugin, "sram/games:g1", "b", 0, "Ag==").await;
    assert_eq!(kept_in(&server, "sram").await, [doc("AQ=="), copy("Ag==")]);
}

#[tokio::test]
async fn a_browser_never_conflicts_with_itself() {
    let (server, plugin, _served) = plugin().await;
    let path = "sram/games:g1";
    let one = save(&plugin, path, "a", 0, "AQ==").await;
    let two = save(&plugin, path, "a", one["version"].as_i64().unwrap(), "Ag==").await;
    let at = two["version"].as_i64().unwrap();
    // The answer lost: sent again as it was, then with the game gone on.
    let again = save(&plugin, path, "a", at - 1, "Ag==").await;
    assert_eq!(again["version"], at, "nothing written: {again}");
    let on = save(&plugin, path, "a", at - 1, "Aw==").await;
    assert_eq!(on["version"], at + 1, "{on}");
    // Another browser with the same bytes has nothing to keep twice.
    save(&plugin, path, "b", 0, "Aw==").await;
    assert_eq!(kept_in(&server, "sram").await, [doc("Aw==")]);
}

#[tokio::test]
async fn a_save_deleted_elsewhere_is_written_anew() {
    let (server, plugin, _served) = plugin().await;
    let one = save(&plugin, "sram/games:g1", "a", 0, "AQ==").await;
    call(&plugin, "POST", "sram/games:g1/delete", "alice", None).await;
    save(&plugin, "sram/games:g1", "a", one["version"].as_i64().unwrap(), "Ag==").await;
    assert_eq!(kept_in(&server, "sram").await, [doc("Ag==")]);
}

#[tokio::test]
async fn settings_are_the_last_written() {
    let (_server, plugin, _served) = plugin().await;
    for volume in ["0.5", "0.1"] {
        let body = json!({ "data": { "volume": volume } });
        assert_eq!(call(&plugin, "POST", "settings/emulatorjs", "alice", Some(body)).await.0, 200);
    }
    let (_, listed) = call(&plugin, "GET", "settings", "alice", None).await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
    let (_, read) = call(&plugin, "GET", "settings/emulatorjs", "alice", None).await;
    assert_eq!(read["data"]["volume"], "0.1", "{read}");
}

#[tokio::test]
async fn a_games_states_are_listed_by_its_prefix_with_their_versions() {
    let (_server, plugin, _served) = plugin().await;
    save(&plugin, "saves/games:g1:1", "a", 0, "AQ==").await;
    save(&plugin, "saves/games:g10:1", "a", 0, "Ag==").await;
    let (_, listed) = call(&plugin, "GET", "saves?prefix=games:g1:", "alice", None).await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!((items.len(), &items[0]["key"], &items[0]["version"]), (1, &json!("games:g1:1"), &json!(1)), "{listed}");
}

#[tokio::test]
async fn a_user_takes_their_saves_as_files_another_emulator_opens() {
    let (_server, plugin, _serving) = plugin().await;
    let ada = "ada@example.com";
    let save = json!({ "data": "U1JBTQ==", "title": "Micro City", "file": "ucity.gbc" });
    call(&plugin, "POST", "sram/games:ucity", ada, Some(save)).await;
    let file = sent(&plugin, ada, b"a state").await;
    call(&plugin, "POST", "saves/games:ucity:2", ada, Some(json!({ "file": file, "title": "Micro City" }))).await;
    let take = async |user: &str| {
        let req = http::Client::new().post(format!("{plugin}/v1/user-data/take")).header(KEY_HEADER, "fake-key");
        let req = req.header(USER_HEADER, user).header(GRANT_HEADER, user).json(&json!({})).unwrap();
        req.send().await.unwrap().json::<Value>().unwrap()
    };
    let item = json!({ "plugin": "games", "item_id": "ucity" });
    let said = json!({ "docs": [
        { "collection": "sram", "key": "games:ucity", "title": "Micro City", "item": item,
          "plain": { "name": "ucity.srm", "field": "data" } },
        { "collection": "saves", "key": "games:ucity:2", "title": "Micro City", "item": item,
          "plain": { "name": "Micro City slot 2.state.gz" } },
    ] });
    assert_eq!(take(ada).await, said);
    assert_eq!(take("bo@example.com").await, json!({}));
}
