//! A plugin that's off says so and why, and an admin can turn it on: one
//! offering a service under its services' switches, one offering none by a
//! switch of its own. Whatever it may add, however it was installed.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::collections::BTreeSet;

use common::{Answers, Fixed, LOGIN_SECRET, Server};
use palantarr_sdk::{
    Manifest, OfferedCapability,
    testing::{self, TempDir},
};
use palantarr_server::{
    api::AppState,
    follow::{self, Follow},
    offline,
    plugin_tokens::PluginTokens,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::Method;
use serde_json::{Value, json};

const KEY: &str = "0123456789abcdef0123456789abcdef";

/// A server that knows its plugins by their tokens, over `store`.
async fn state(store: &Store) -> AppState {
    let tokens = Some(PluginTokens::new(KEY));
    AppState::new(Registry::new(), store.clone(), tokens, false).with_login_secret(LOGIN_SECRET)
}

/// A plugin declaring `adds` alone.
fn declaring(id: &str, adds: &Value) -> Manifest {
    let mut m = serde_json::to_value(Manifest { id: id.into(), name: id.into(), ..Manifest::default() }).unwrap();
    m.as_object_mut().unwrap().extend(adds.as_object().unwrap().clone());
    serde_json::from_value(m).unwrap()
}

/// A viewer, and nothing else.
fn viewer(id: &str) -> Manifest {
    let open = json!({ "kind": "component", "module": "v.js", "element": "x-v" });
    declaring(
        id,
        &json!({ "viewers": [{ "id": "page", "label": "Page", "verb": "read", "accepts": ["text/plain"], "open": open }] }),
    )
}

async fn register(s: &Server, m: Manifest) {
    let id = m.id.clone();
    let at = s.serve_plugin(Fixed(m), Answers::default()).await;
    register_at(s, &id, &at).await;
}

async fn register_at(s: &Server, id: &str, at: &str) {
    let r = s.register_url(at, Some(&PluginTokens::new(KEY).token(id))).await;
    let (status, said) = (r.status(), r.text().await.unwrap());
    assert!(status.is_success(), "{said}");
}

async fn send(s: &Server, method: Method, path: &str, body: Value) -> (u16, Value) {
    let r = testing::client().request(method, format!("{}/api/v1/{path}", s.ui)).json(&body).send().await.unwrap();
    let status = r.status().as_u16();
    (status, r.json().await.unwrap_or_default())
}

async fn get(s: &Server, path: &str) -> Value {
    testing::client().get(format!("{}/api/v1/{path}", s.ui)).send().await.unwrap().json().await.unwrap()
}

async fn switch(s: &Server, id: &str, enabled: bool) -> (u16, Value) {
    send(s, Method::PUT, &format!("plugins/{id}/switch"), json!({ "enabled": enabled })).await
}

/// The plugin as the Plugins page is told of it.
async fn listed(s: &Server, id: &str) -> Value {
    get(s, "plugins").await.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone()
}

/// What the Doctor says of `id` being off, if it does.
async fn warned(s: &Server, id: &str) -> Option<Value> {
    let r = testing::client().get(format!("{}/api/v1/doctor", s.ui)).send().await.unwrap();
    common::lines(r).await.into_iter().find(|c| c["id"] == format!("plugin-off:{id}"))
}

async fn viewers(s: &Server) -> usize {
    get(s, "contributions").await["viewers"].as_array().unwrap().len()
}

#[tokio::test]
async fn a_plugin_offering_no_service_is_off_until_an_admin_turns_it_on_and_says_so() {
    let store = Store::in_memory().await.unwrap();
    let s = Server::serve(state(&store).await).await;
    register(&s, viewer("pages")).await;

    // Off, and said to be, with its switch.
    assert_eq!(viewers(&s).await, 0);
    let p = listed(&s, "pages").await;
    assert!(p["off"].as_str().unwrap().contains("until an admin turns it on"), "{p}");
    assert_eq!(p["switch"], false);
    let check = warned(&s, "pages").await.expect("the Doctor warns of it");
    assert_eq!((&check["ok"], &check["severity"]), (&json!(false), &json!("warning")), "{check}");
    assert!(check["message"].as_str().unwrap().contains("Plugins"), "{check}");

    // On.
    assert_eq!(switch(&s, "pages", true).await, (200, json!({ "enabled": true })));
    assert_eq!(viewers(&s).await, 1);
    let p = listed(&s, "pages").await;
    assert_eq!((&p["off"], &p["switch"]), (&Value::Null, &json!(true)));
    assert_eq!(warned(&s, "pages").await, None);

    // Kept: a server started again over the same store has it on.
    let again = Server::serve(state(&store).await).await;
    register(&again, viewer("pages")).await;
    assert_eq!(viewers(&again).await, 1);

    // Off again: by an admin's word, so nothing is waiting.
    assert_eq!(switch(&s, "pages", false).await.0, 200);
    assert_eq!(viewers(&s).await, 0);
    let p = listed(&s, "pages").await;
    assert!(p["off"].as_str().unwrap().contains("An admin switched it off"), "{p}");
    assert_eq!(warned(&s, "pages").await, None);
}

#[tokio::test]
async fn while_it_cant_be_read_whether_one_is_on_it_is_off_and_says_that() {
    let store = Store::in_memory().await.unwrap();
    store.put_instance_setting("plugins:switched", &json!("not a list")).await.unwrap();
    let state = state(&store).await;
    state.registry.deployed(["pages".to_owned()]);
    let s = Server::serve(state).await;
    register(&s, viewer("pages")).await;
    assert_eq!(viewers(&s).await, 0, "an admin may have switched it off");
    let p = listed(&s, "pages").await;
    assert!(p["off"].as_str().unwrap().contains("can't be read"), "{p}");
}

#[tokio::test]
async fn one_the_deployment_runs_starts_on_and_can_be_switched_off() {
    let state = state(&Store::in_memory().await.unwrap()).await;
    state.registry.deployed(["pages".to_owned()]);
    let s = Server::serve(state).await;
    register(&s, viewer("pages")).await;
    assert_eq!(viewers(&s).await, 1);
    assert_eq!(switch(&s, "pages", false).await.0, 200);
    assert_eq!(viewers(&s).await, 0);
}

#[tokio::test]
async fn a_forgotten_plugins_switch_goes_with_it() {
    let state = state(&Store::in_memory().await.unwrap()).await;
    let registry = state.registry.clone();
    let s = Server::serve(state).await;
    register(&s, viewer("pages")).await;
    switch(&s, "pages", true).await;
    registry.stopped("pages");
    let (_, forgotten) = send(&s, Method::POST, "doctor/fix/plugin:pages", Value::Null).await;
    assert_eq!(forgotten["ok"], true, "{forgotten}");
    register(&s, viewer("pages")).await;
    assert!(listed(&s, "pages").await["off"].is_string(), "whoever registers the id next isn't who was let in");
}

#[tokio::test]
async fn a_plugin_offering_a_service_is_switched_with_its_services() {
    let s = Server::serve(state(&Store::in_memory().await.unwrap()).await).await;
    let offering = Manifest { offers: vec![OfferedCapability::new("thing.fetch")], ..viewer("fetcher") };
    register(&s, offering).await;

    let p = listed(&s, "fetcher").await;
    assert!(p["off"].as_str().unwrap().contains("Settings → Providers"), "{p}");
    assert_eq!(p["switch"], Value::Null, "none of its own");
    assert!(warned(&s, "fetcher").await.is_some(), "nobody has said whether it's on");
    let (status, said) = switch(&s, "fetcher", true).await;
    assert_eq!(status, 409);
    assert!(said["error"].as_str().unwrap().contains("Settings → Providers"), "{said}");

    let placed = |enabled: bool| json!([{ "plugin": "fetcher", "enabled": enabled }]);
    send(&s, Method::PUT, "providers/thing.fetch", placed(true)).await;
    assert_eq!(listed(&s, "fetcher").await["off"], Value::Null);
    send(&s, Method::PUT, "providers/thing.fetch", placed(false)).await;
    assert!(listed(&s, "fetcher").await["off"].is_string());
    assert_eq!(warned(&s, "fetcher").await, None, "an admin switched it off");
}

#[tokio::test]
async fn only_who_manages_plugins_switches_one_and_only_one_that_runs() {
    let store = Store::in_memory().await.unwrap();
    let state = AppState::new(Registry::new(), store, Some(PluginTokens::new(KEY)), true)
        .with_login_secret(LOGIN_SECRET)
        .with_admins(["boss@example.com".to_owned()]);
    let s = Server::serve(state).await;
    register(&s, viewer("pages")).await;
    let put = |user: &'static str, id: &'static str| {
        let req = testing::client().put(format!("{}/api/v1/plugins/{id}/switch", s.ui));
        let req = req.header("x-auth-request-email", user).json(&json!({ "enabled": true }));
        async move { req.send().await.unwrap().status().as_u16() }
    };
    assert_eq!(put("someone@example.com", "pages").await, 403);
    assert_eq!(put("boss@example.com", "nobodys").await, 404);
    assert_eq!(put("boss@example.com", "pages").await, 200);
}

/// What a manifest may add that's seen or used, each with a manifest that
/// adds it alone, and where the app reads it: a path, and what's found there.
fn kinds() -> Vec<(&'static str, Value, &'static str, &'static str)> {
    let ui = json!({ "module": "x.js", "element": "x-x" });
    let open = json!({ "kind": "component", "module": "x.js", "element": "x-x" });
    let view = json!({ "id": "probed", "label": "V", "ui": ui });
    vec![
        ("media_types", json!([{ "id": "probed", "name": "Things" }]), "media-types", "probed"),
        ("views", json!([view]), "contributions", "probed"),
        ("slots", json!([{ "id": "probe.probed", "label": "S", "accepts": ["stat"] }]), "contributions", "probed"),
        (
            "fills",
            json!([{ "id": "probed", "slot": "home.widget", "label": "F", "content": { "kind": "stat" } }]),
            "contributions",
            "probed",
        ),
        (
            "viewers",
            json!([{ "id": "probed", "label": "P", "verb": "read", "accepts": ["text/plain"], "open": open }]),
            "contributions",
            "probed",
        ),
        ("docs", json!([{ "id": "probed", "label": "D", "path": "d.md" }]), "contributions", "probed"),
        ("datasets", json!([{ "id": "probed", "label": "D" }]), "contributions", "probed"),
        ("reports", json!([{ "id": "probed", "name": "R", "spec": {} }]), "contributions", "probed"),
        ("frontends", json!([{ "id": "probed", "name": "F", "default_slug": "probed" }]), "frontends", "probed"),
        ("jobs", json!([{ "id": "probed", "label": "J", "interval_secs": 3600 }]), "jobs", "probed"),
        ("needs", json!([{ "capability": "probed.thing" }]), "broker/grants", "probed.thing"),
        ("subscriptions", json!(["probed.event"]), "broker/grants", "probed.event"),
        ("acts_with", json!(["request"]), "broker/grants", "acts-with.request"),
        ("offers", json!([{ "capability": "probed.thing" }]), "providers/probed.thing", "probe"),
    ]
}

/// What a manifest says that isn't something it adds: about the plugin, or
/// about one of [`kinds`], or how what it keeps is kept.
const NOT_ADDED: [&str; 30] = [
    "id",
    "name",
    "version",
    "api_version",
    "requires",
    "settings",
    "checks",
    "allowed_hosts",
    "artwork_from_files",
    "artwork_roles",
    "artwork_schemes",
    "sidebar_groups",
    "view_groups",
    "prompts",
    "connect",
    "uses",
    "store_indexes",
    "store_bounds",
    "media_volume",
    "upstream",
    "programs",
    "file_sets",
    "user_collections",
    "user_data",
    "names_users",
    "on_devices",
    "data_version",
    "replaces",
    "bring_forward",
    "acts_for",
];

#[test]
fn every_field_of_a_manifest_is_known_here_as_added_or_not() {
    let schema = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/developing/plugins/contract.schema.json");
    let schema: Value = serde_json::from_str(&std::fs::read_to_string(schema).unwrap()).unwrap();
    let known: BTreeSet<&str> = kinds().iter().map(|k| k.0).chain(NOT_ADDED).collect();
    let fields = schema["$defs"]["Manifest"]["properties"].as_object().unwrap();
    let unknown: Vec<&String> = fields.keys().filter(|f| !known.contains(f.as_str())).collect();
    assert!(unknown.is_empty(), "say in `kinds` where {unknown:?} is seen, or in NOT_ADDED that it isn't");
}

/// How a plugin may have come to run here.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Came {
    ByHand,
    Deployed,
    Installed,
    /// Run as WebAssembly in the server's own host, for whom this names.
    Hosted(&'static str),
}

/// What the host calls one taken from the server a device follows.
const TAKEN: Came = Came::Hosted("followed");

impl Came {
    /// Whether one adding `kind` alone starts on.
    fn starts_on(self, kind: &str) -> bool {
        match self {
            Came::ByHand => false,
            // Its own screens alone: what it offers others is the user's to allow.
            TAKEN => kind != "offers",
            _ => true,
        }
    }
}

#[tokio::test]
async fn whatever_a_plugin_adds_is_shown_or_it_is_said_to_be_off_and_can_be_turned_on() {
    let hosted = ["ui", "declarative", "disk"].map(Came::Hosted);
    for came in [Came::ByHand, Came::Deployed, Came::Installed, TAKEN].into_iter().chain(hosted) {
        for (kind, adds, path, found) in kinds() {
            let state = state(&Store::in_memory().await.unwrap()).await;
            match came {
                Came::ByHand | Came::Hosted(_) => {}
                Came::Deployed => state.registry.deployed(["probe".to_owned()]),
                Came::Installed => state.registry.installed(["probe".to_owned()]),
            }
            let registry = state.registry.clone();
            let s = Server::serve(state).await;
            let at = s.serve_plugin(Fixed(declaring("probe", &json!({ kind: adds }))), Answers::default()).await;
            if let Came::Hosted(by) = came {
                registry.reserve_wasm("probe", &at, by);
            }
            register_at(&s, "probe", &at).await;
            let shown = async || get(&s, path).await.to_string().contains(&format!("{found}\""));
            let what = format!("{kind}, {came:?}");

            let p = listed(&s, "probe").await;
            assert_eq!(p["off"].is_null(), came.starts_on(kind), "{what}: {p}");
            assert_eq!(warned(&s, "probe").await.is_none(), came.starts_on(kind), "{what}");
            if p["off"].is_null() {
                assert!(shown().await, "{what}: on, and not shown");
                continue;
            }
            // Turned on where it says to be.
            let turned = if p["switch"].is_null() {
                assert_eq!(kind, "offers", "{what}: nowhere to turn it on");
                send(&s, Method::PUT, path, json!([{ "plugin": "probe", "enabled": true }])).await.0
            } else {
                switch(&s, "probe", true).await.0
            };
            assert_eq!(turned, 200, "{what}");
            assert!(shown().await, "{what}: turned on, and not shown");
            assert!(listed(&s, "probe").await["off"].is_null(), "{what}");
        }
    }
}

/// A device's server following `server`, as `user` there if it has a login.
async fn device(server: &Server, user: Option<&str>, tmp: &TempDir) -> (Server, AppState) {
    let follow = Follow::new(&server.ui, "default");
    let follow = match user {
        Some(user) => follow.passing_on("x-auth-request-email", user).unwrap(),
        None => follow,
    };
    let follow = follow.keeping_in(tmp.path(), offline::ART_CACHE_DEFAULT).unwrap();
    let state = state(&Store::in_memory().await.unwrap()).await.following(follow);
    assert_eq!(follow::pass(&state).await.error, None);
    (Server::serve(state.clone()).await, state)
}

/// What a device shows of what the server it follows has, by where it's
/// read here: the rest is that server's own business.
const SHOWN_ON_A_DEVICE: [&str; 1] = ["contributions"];

#[tokio::test]
async fn whatever_one_off_on_the_server_followed_adds_the_device_says_its_off_there() {
    for (kind, adds, path, found) in kinds() {
        let there = Server::serve(state(&Store::in_memory().await.unwrap()).await).await;
        register(&there, declaring("probe", &json!({ kind: adds }))).await;
        let tmp = TempDir::new("off-there");
        let (dev, following) = device(&there, None, &tmp).await;
        let shown = async || get(&dev, path).await.to_string().contains(&format!("{found}\""));

        let p = listed(&dev, "probe").await;
        let off = p["off"].as_str().unwrap_or_else(|| panic!("{kind}: off there, and not said: {p}"));
        let host = there.ui.strip_prefix("http://").unwrap();
        assert!(off.contains(&format!("Off on {host}")), "{kind}: {off}");
        assert!(off.contains("You can turn it on"), "{kind}: its user runs that server too: {off}");
        assert_eq!(p["switch"], Value::Null, "{kind}: not switched from here");
        assert_eq!(warned(&dev, "probe").await, None, "{kind}: nothing's wrong with the device");

        let turned = match kind {
            "offers" => send(&there, Method::PUT, path, json!([{ "plugin": "probe", "enabled": true }])).await.0,
            _ => switch(&there, "probe", true).await.0,
        };
        assert_eq!(turned, 200, "{kind}");
        assert_eq!(follow::pass(&following).await.error, None);
        assert_eq!(listed(&dev, "probe").await["off"], Value::Null, "{kind}");
        assert!(!SHOWN_ON_A_DEVICE.contains(&path) || shown().await, "{kind}: on there, and not shown here");
    }
}

#[tokio::test]
async fn on_a_device_one_who_cant_turn_it_on_there_is_told_who_can() {
    let store = Store::in_memory().await.unwrap();
    let state = AppState::new(Registry::new(), store, Some(PluginTokens::new(KEY)), true)
        .with_login_secret(LOGIN_SECRET)
        .with_admins(["boss@example.com".to_owned()]);
    let there = Server::serve(state).await;
    register(&there, viewer("pages")).await;
    let tmp = TempDir::new("off-there-user");
    let (dev, _) = device(&there, Some("someone@example.com"), &tmp).await;
    let p = listed(&dev, "pages").await;
    let off = p["off"].as_str().unwrap_or_else(|| panic!("not said: {p}"));
    assert!(off.contains("Only an admin of that server can turn it on"), "{off}");
}

#[tokio::test]
async fn one_taken_from_the_server_says_its_off_in_the_devices_words() {
    let state = state(&Store::in_memory().await.unwrap()).await;
    let registry = state.registry.clone();
    let s = Server::serve(state).await;
    let offering = Manifest { offers: vec![OfferedCapability::new("thing.fetch")], ..viewer("fetcher") };
    let at = s.serve_plugin(Fixed(offering), Answers::default()).await;
    registry.reserve_wasm("fetcher", &at, "followed");
    register_at(&s, "fetcher", &at).await;
    let said = async || listed(&s, "fetcher").await["off"].as_str().unwrap().to_owned();
    for (said, of) in [(said().await, "until"), {
        let off = json!([{ "plugin": "fetcher", "enabled": false }]);
        send(&s, Method::PUT, "providers/thing.fetch", off).await;
        (said().await, "switched off")
    }] {
        assert!(said.contains("on this device") && said.contains("Settings → Providers"), "{said}");
        assert!(said.contains(of), "{said}");
        assert!(!said.contains("admin") && !said.contains("deployment"), "nobody else runs it: {said}");
    }
}
