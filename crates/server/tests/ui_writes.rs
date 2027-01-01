//! What the UI's API does with a write that says something it doesn't know,
//! or leaves out what it must say: refused, naming it, never taken as done.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use common::{
    arcade::ADA,
    shelf::{reaching, shelf},
};
use palantarr_sdk::Manifest;
use palantarr_server::{
    api::{self, AppState},
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::Method;
use serde_json::{Value, json};

/// The writes that don't refuse a field they don't know, and why. Any other
/// the UI's API has is held to it by
/// [`every_write_the_api_has_refuses_a_field_it_doesnt_know`]: read the body
/// with `Sent`, or say here why not.
const NOT_HELD: [(&str, &str); 22] = [
    ("/api/v1/doctor/fix/{id}", NO_BODY),
    ("/api/v1/downloads/{plugin}/{media_type}/{item_id}/grant/{*asset_id}", NO_BODY),
    ("/api/v1/jobs/{plugin}/{id}/run", NO_BODY),
    ("/api/v1/kept/{plugin}/{media_type}/{item_id}", NO_BODY),
    ("/api/v1/my-data/match", NO_BODY),
    ("/api/v1/my-data/storage/{id}/copy", NO_BODY),
    ("/api/v1/plugins/{id}/replaces/{plugin}", NO_BODY),
    ("/api/v1/sync/now", NO_BODY),
    ("/api/v1/sync/plugins/{plugin}", NO_BODY),
    ("/api/v1/viewers/{plugin}/{viewer}/sessions/{id}/alive", NO_BODY),
    ("/api/v1/file-sets/{plugin}/{set}/state/{*path}", A_FILE),
    ("/api/v1/my-data/bring", A_FILE),
    ("/api/v1/my-data/upload", A_FILE),
    ("/api/v1/settings/import", A_FILE),
    ("/api/v1/sync/files/{plugin}/{sha256}", A_FILE),
    ("/api/v1/home/default", ANY_FIELD),
    ("/api/v1/settings", ANY_FIELD),
    ("/api/v1/plugins/{plugin}/app/{*path}", "the plugin's to read"),
    ("/api/v1/sync/docs/{plugin}/{collection}/{key}", ANOTHER_PALANTARR),
    ("/api/v1/sync/settings", ANOTHER_PALANTARR),
    ("/api/v1/progress/{plugin}/{media_type}/{item_id}", ANOTHER_PALANTARR),
    ("/api/media/v1/progress/{plugin}/{media_type}/{item_id}", ANOTHER_PALANTARR),
];
const NO_BODY: &str = "its path says it all: no body is read";
const A_FILE: &str = "a file, not fields";
const ANY_FIELD: &str = "kept as sent, whatever its fields";
const ANOTHER_PALANTARR: &str = "sent by a palantarr of another version, too";

/// The writes the UI's API has, as its router lists them: `(method, path)`.
async fn writes() -> Vec<(Method, String)> {
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, true);
    let listed = format!("{:#?}", api::router(state));
    let (mut id, mut methods, mut found) = ("", Vec::new(), Vec::new());
    for line in listed.lines().map(str::trim).take_while(|l| !l.starts_with("fallback_router")) {
        if line.trim_end_matches(',').parse::<u32>().is_ok() {
            id = line;
        } else if let Some(path) = line.strip_prefix("): \"") {
            let path = path.trim_end_matches([',', '"']);
            found.extend(methods.iter().filter(|(of, _)| *of == id).map(|(_, m)| (Method::clone(m), path.to_owned())));
        } else if let Some((name, "Route,")) = line.split_once(": ") {
            let write = ["put", "post", "patch", "delete"].contains(&name);
            methods.extend(write.then(|| (id, name.to_uppercase().parse().unwrap())));
        }
    }
    assert!(found.len() > 40, "the router is listed another way now: {listed}");
    found
}

/// The status `body` is answered with at `path`, and what's said.
async fn sent(s: &common::Server, method: Method, path: &str, body: &Value) -> (u16, String) {
    let asked = reqwest::Client::new().request(method, format!("{}/api/v1/{path}", s.ui)).json(body);
    let r = asked.header("x-auth-request-email", "ada@example.com").send().await.unwrap();
    let status = r.status().as_u16();
    let said: Value = serde_json::from_str(&r.text().await.unwrap()).unwrap_or_default();
    (status, said["error"].as_str().unwrap_or_default().to_owned())
}

#[tokio::test]
async fn a_write_of_a_field_that_isnt_one_is_refused_naming_it() {
    let s = common::Server::start(None, true).await;
    for (method, path, body, names) in [
        (Method::PUT, "broker/grants/mgr/indexer.search", json!({ "allowed": true }), "allowed"),
        (Method::PUT, "broker/grants/mgr/indexer.search", json!({ "approved": true, "at": "x" }), "at"),
        (Method::PUT, "plugins/mgr/account", json!({ "user": null, "usr": "bo" }), "usr"),
        (Method::PUT, "frontends/tv", json!({ "publik": true }), "publik"),
        (Method::PUT, "frontends/tv", json!({ "branding": { "title": "TV" } }), "branding.title"),
        (Method::PUT, "providers/search", json!([{ "plugin": "mgr", "on": false }]), "0.on"),
    ] {
        let said = sent(&s, method.clone(), path, &body).await;
        assert_eq!(said, (422, format!("unknown field `{names}`")), "{method} {path} {body}");
    }
}

#[tokio::test]
async fn every_write_the_api_has_refuses_a_field_it_doesnt_know() {
    let shelf = shelf();
    let s = reaching(&shelf, false).await;
    let storage = s.linked(&json!({})).await;
    let mut writes = writes().await;
    // Last: one takes away what the others name.
    writes.sort_by_key(|(method, _)| method == Method::DELETE);
    for (path, _) in NOT_HELD {
        assert!(writes.iter().any(|(_, p)| p == path), "no write is at {path} now");
    }
    let mut lenient = Vec::new();
    for (method, path) in writes.iter().filter(|(_, p)| !NOT_HELD.iter().any(|(not, _)| not == p)) {
        // What a path names is looked for before the body is read.
        let at = path.replace("storage/{id}", &format!("storage/{storage}")).replace(['{', '}', '*'], "");
        let asked = async |body: String| {
            let r = reqwest::Client::new().request(method.clone(), format!("{}{at}", s.server.ui)).body(body);
            let r = r.header("x-auth-request-email", ADA).header("content-type", "application/json").send().await;
            let r = r.unwrap();
            (r.status().as_u16(), r.text().await.unwrap())
        };
        // Most deletes are said by their path: one that reads JSON says so of what isn't.
        if method == Method::DELETE && !asked("{".into()).await.1.contains("as JSON") {
            continue;
        }
        let unknown = json!({ "no_such_field": true });
        // A list's fields are its entries'.
        let (one, list) = (asked(unknown.to_string()).await, asked(json!([unknown]).to_string()).await);
        if ![&one, &list].iter().any(|(status, said)| *status == 422 && said.contains("no_such_field`")) {
            lenient.push(format!("{method} {path}: {one:?}"));
        }
    }
    assert!(lenient.is_empty(), "answered a field they don't know without saying so:\n{}", lenient.join("\n"));
}

/// None clears it, so it's said as null: leaving it out may be a mistake.
#[tokio::test]
async fn what_null_clears_is_never_cleared_by_leaving_it_out() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(common::Fixed(Manifest::new("mgr", "Manager", "0")), None).await.status().is_success());
    let grant = "broker/grants/mgr/indexer.search";
    for (path, names) in [(grant, "approved"), ("plugins/mgr/account", "user")] {
        let (status, said) = sent(&s, Method::PUT, path, &json!({})).await;
        assert_eq!((status, said.contains(&format!("missing field `{names}`"))), (422, true), "{path}: {said}");
    }
    for approved in [json!(true), json!(null)] {
        assert_eq!(sent(&s, Method::PUT, grant, &json!({ "approved": approved })).await.0, 200, "{approved}");
    }
}

/// A form on another site can send no JSON, and none is read from one.
#[tokio::test]
async fn a_body_not_said_to_be_json_isnt_read() {
    let s = common::Server::start(None, true).await;
    let asked = reqwest::Client::new().put(format!("{}/api/v1/branding", s.ui)).body("{}");
    let r = asked.header("x-auth-request-email", "ada@example.com").send().await.unwrap();
    assert_eq!(r.status().as_u16(), 415);
}
