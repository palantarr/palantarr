//! The live-events stream, per user: a browser hears an event only if its
//! user may see what it's about. An item event passes the policies with the
//! item as its plugin describes it; an event for named users reaches only
//! them; a user locked to a frontend hears only its plugins. The emitter
//! is asked about its item once, for no one: never handed a user's grant.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use palantarr_sdk::{
    EmitEvent, Item, Manifest, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery,
    runtime::{self, Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

/// Things, rated: `adult` is 18, `everyone` 0. Notes who each lookup was
/// for.
#[derive(Clone, Default)]
struct Shelf {
    asked_for: Arc<Mutex<Vec<Option<String>>>>,
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LOOKUP)],
            ..Default::default()
        }
    }

    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        self.asked_for.lock().unwrap().push(runtime::caller().map(|c| c.user));
        let min_age = match id {
            "adult" => 18,
            "everyone" => 0,
            _ => return Ok(None),
        };
        Ok(Some(Item {
            id: id.into(),
            media_type: "thing".into(),
            title: id.into(),
            content_rating: palantarr_sdk::ContentRating::of(None, Some(min_age)),
            ..Default::default()
        }))
    }
}

/// A plugin with one screen, for a frontend to hold.
struct Desk;

#[async_trait]
impl Plugin for Desk {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "desk".into(),
            name: "Desk".into(),
            version: "0".into(),
            views: vec![palantarr_sdk::View {
                id: "main".into(),
                label: "Main".into(),
                ui: palantarr_sdk::Ui { module: "main.js".into(), element: "desk-main".into() },
                icon: None,
                section: palantarr_sdk::Section::Main,
                order: 0,
                needs: None,
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            ..Default::default()
        }
    }
}

/// Limits kid@example.com to 12.
struct Gate;

#[async_trait]
impl Plugin for Gate {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "gate".into(),
            name: "Gate".into(),
            version: "0".into(),
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        let kid = q.user.id == "kid@example.com";
        Ok(PolicyAnswer { allowed: q.items.iter().map(|i| !kid || i.min_age().is_some_and(|a| a <= 12)).collect() })
    }
}

async fn served<P: Plugin>(plugin: P, server: &common::Server) -> runtime::Served {
    let bound = runtime::bind().await.unwrap();
    let served = bound.serve(plugin, &server.plugins, None);
    served.host.register().await.unwrap();
    served
}

async fn open(server: &common::Server, user: &str) -> reqwest::Response {
    let r = reqwest::Client::new()
        .get(format!("{}/api/v1/events", server.ui))
        .header("X-Auth-Request-Email", user)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    r
}

/// The kinds a stream carries, up to and including `sync`.
async fn heard(stream: &mut reqwest::Response) -> Vec<String> {
    let mut kinds = vec![];
    let mut text = String::new();
    while !kinds.iter().any(|k| k == "sync") {
        let chunk = palantarr_sdk::testing::comes("a word before `sync`", stream.chunk())
            .await
            .unwrap()
            .expect("the stream ended");
        text.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(end) = text.find("\n\n") {
            let frame: String = text.drain(..end + 2).collect();
            for data in frame.lines().filter_map(|l| l.strip_prefix("data:")) {
                if let Ok(ev) = serde_json::from_str::<Value>(data.trim()) {
                    kinds.push(ev["kind"].as_str().unwrap_or_default().to_owned());
                }
            }
        }
    }
    kinds
}

fn event(kind: &str, item: Option<&str>, users: &[&str]) -> EmitEvent {
    EmitEvent {
        kind: kind.into(),
        media_type: item.map(|_| "thing".into()),
        item_id: item.map(str::to_owned),
        users: users.iter().map(|u| (*u).to_owned()).collect(),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_user_hears_only_events_about_what_they_may_see() {
    let server = common::Server::start(None, true).await;
    let admin = "ada@example.com";
    let (grown, kid) = ("grown@example.com", "kid@example.com");
    for who in [admin, grown, kid] {
        open(&server, who).await; // signs them in; the first is admin
    }
    let shelf = served(Shelf::default(), &server).await;
    let desk = served(Desk, &server).await;
    server.register(Gate, None).await;

    let (mut to_grown, mut to_kid) = (open(&server, grown).await, open(&server, kid).await);
    for e in [
        event("thing.adult", Some("adult"), &[]),
        event("thing.everyone", Some("everyone"), &[]),
        event("request.updated", None, &[grown]),
        event("sync", None, &[]),
    ] {
        shelf.host.emit_event(&e).await.unwrap();
    }
    assert_eq!(heard(&mut to_grown).await, ["thing.adult", "thing.everyone", "request.updated", "sync"]);
    assert_eq!(heard(&mut to_kid).await, ["thing.everyone", "sync"]);

    // Locked to a frontend of the desk alone, a user hears only the desk.
    let http = reqwest::Client::new();
    let admin_does = |req: reqwest::RequestBuilder, body: Value| async move {
        let r = req.header("X-Auth-Request-Email", admin).json(&body).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    };
    admin_does(
        http.post(format!("{}/api/v1/frontends", server.ui)),
        json!({ "slug": "desk-only", "name": "Desk", "views": [{ "plugin": "desk", "view": "main" }] }),
    )
    .await;
    admin_does(
        http.put(format!("{}/api/v1/frontends/locks", server.ui)),
        json!({ "locks": [{ "group": "user", "frontend_slug": "desk-only" }] }),
    )
    .await;
    let (mut to_grown, mut to_admin) = (open(&server, grown).await, open(&server, admin).await);
    shelf.host.emit_event(&event("thing.everyone", Some("everyone"), &[])).await.unwrap();
    desk.host.emit_event(&event("sync", None, &[])).await.unwrap();
    assert_eq!(heard(&mut to_grown).await, ["sync"]);
    assert_eq!(heard(&mut to_admin).await, ["thing.everyone", "sync"]);
}

#[tokio::test]
async fn the_emitter_is_asked_about_its_item_once_and_for_no_one() {
    let server = common::Server::start(None, true).await;
    let (admin, grown, kid) = ("ada@example.com", "grown@example.com", "kid@example.com");
    for who in [admin, grown, kid] {
        open(&server, who).await;
    }
    let shelf = Shelf::default();
    let asked_for = shelf.asked_for.clone();
    let shelf = served(shelf, &server).await;
    server.register(Gate, None).await;

    let mut streams = vec![open(&server, admin).await, open(&server, grown).await, open(&server, kid).await];
    for e in [event("thing.adult", Some("adult"), &[]), event("sync", None, &[])] {
        shelf.host.emit_event(&e).await.unwrap();
    }
    for stream in &mut streams {
        heard(stream).await;
    }
    assert_eq!(*asked_for.lock().unwrap(), [None], "one lookup, with no user and so no grant");
}

#[tokio::test]
async fn a_plugin_emitting_too_fast_is_refused() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    )
    .with_event_bus(palantarr_server::events::EventBus::default().with_emit_limit(3, Duration::from_secs(3600)));
    let server = common::Server::serve(state).await;
    let shelf = served(Shelf::default(), &server).await;
    for _ in 0..3 {
        shelf.host.emit_event(&event("sync", None, &[])).await.unwrap();
    }
    let refused = shelf.host.emit_event(&event("sync", None, &[])).await.unwrap_err();
    assert!(refused.to_string().contains("too fast"), "{refused}");
}

/// Hears `thing.*`, to ask who else would.
struct Listener;

#[async_trait]
impl Plugin for Listener {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "listener".into(),
            name: "Listener".into(),
            version: "0".into(),
            subscriptions: vec!["thing.*".into()],
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn a_plugin_hearing_an_event_learns_which_users_would_hear_it() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state =
        palantarr_server::api::AppState::new(palantarr_server::registry::Registry::new(), store.clone(), None, true);
    let server = common::Server::serve(state.with_login_secret(common::LOGIN_SECRET)).await;
    let (admin, grown, kid) = ("ada@example.com", "grown@example.com", "kid@example.com");
    for who in [admin, grown, kid] {
        open(&server, who).await;
    }
    let shelf = served(Shelf::default(), &server).await;
    let listener = served(Listener, &server).await;
    server.register(Gate, None).await;
    let everyone: Vec<String> = [admin, grown, kid, "stranger@example.com"].map(str::to_owned).to_vec();

    let adult = shelf.host.emit_event(&event("thing.adult", Some("adult"), &[])).await.unwrap();
    let refused = listener.host.hearers(&adult.id, &everyone).await.unwrap_err();
    assert!(refused.to_string().contains("thing.adult"), "not approved to hear it: {refused}");
    let approved = reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/listener/hears.thing.*", server.ui))
        .header("X-Auth-Request-Email", admin)
        .json(&json!({ "approved": true }))
        .send()
        .await
        .unwrap();
    assert!(approved.status().is_success());

    // It's told only of users it keeps something for (it may not list
    // users): none yet.
    assert!(listener.host.hearers(&adult.id, &everyone).await.unwrap().is_empty());
    // Nor may it start keeping something for one by their id alone.
    let planted = listener.host.store_of(admin).put("prefs", "notify", &json!({}), runtime::Expect::Any).await;
    assert!(planted.is_err(), "{planted:?}");
    assert!(listener.host.hearers(&adult.id, &everyone).await.unwrap().is_empty());
    // Kept as in a call for each of them.
    for who in [admin, grown, kid, "stranger@example.com"] {
        let theirs = palantarr_store::plugin_data::Scope { plugin: "listener", owner: who };
        store.put_doc(theirs, "prefs", "notify", &json!({}), None).await.unwrap().unwrap();
    }

    // The kid's age limit hides the adult title; a stranger never signed in.
    assert_eq!(listener.host.hearers(&adult.id, &everyone).await.unwrap(), [admin, grown]);
    let all_ages = shelf.host.emit_event(&event("thing.everyone", Some("everyone"), &[])).await.unwrap();
    assert_eq!(listener.host.hearers(&all_ages.id, &everyone).await.unwrap(), [admin, grown, kid]);
    let for_kid = shelf.host.emit_event(&event("thing.note", None, &[kid])).await.unwrap();
    assert_eq!(listener.host.hearers(&for_kid.id, &everyone).await.unwrap(), [kid]);

    // A few at a time.
    let many: Vec<String> = (0..=palantarr_sdk::events::HEARERS_MAX).map(|n| format!("{n}@example.com")).collect();
    let refused = listener.host.hearers(&for_kid.id, &many).await.unwrap_err();
    assert!(refused.to_string().contains(&palantarr_sdk::events::HEARERS_MAX.to_string()), "{refused}");
}
