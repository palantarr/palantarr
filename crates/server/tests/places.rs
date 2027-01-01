//! Where someone got to in an item, on a device whose server can't be
//! reached: kept there and answered, sent on once it can, and settled
//! there with what was reached meanwhile. Two real servers.

#![allow(clippy::unwrap_used)]

mod common;

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use common::{
    Server,
    followed::{Followed, Vault, device, get, keep},
};
use palantarr_sdk::{
    Manifest, OfferedCapability, PolicyAnswer, PolicyQuery, Progress, ProgressItem,
    runtime::{Plugin, PluginError},
    service,
    testing::TempDir,
};
use palantarr_server::{
    api::AppState,
    follow::{self, Follow},
    offline,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::StatusCode;
use serde_json::{Value, json};

fn film(server: &str, id: &str) -> String {
    format!("{server}/api/v1/progress/vault/film/{id}")
}

/// Partway in, by the viewer's own `cursor`, as the reader and the player
/// send it: which item it is, only the address says.
fn partway(cursor: &str) -> Value {
    json!({ "finished": false, "position": 0.5, "cursor": cursor })
}

fn finished(cursor: &str) -> Value {
    json!({ "finished": true, "position": 1, "cursor": cursor })
}

/// Saves `place` in film `id` at `server`, as a viewer there does.
async fn save(server: &str, id: &str, place: &Value) -> Value {
    let r = reqwest::Client::new().put(film(server, id)).json(place).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
    r.json().await.unwrap()
}

/// Where a viewer of film `id` opens at `server`: the first place's cursor.
async fn opens_at(server: &str, id: &str) -> Value {
    get(&film(server, id)).await["items"][0]["cursor"].clone()
}

async fn status(device: &str) -> Value {
    get(&format!("{device}/api/v1/sync/status")).await
}

async fn in_step(device: &AppState) {
    assert_eq!(follow::pass(device).await.error, None);
}

/// A server, and a device keeping its films 1 and 2.
async fn kept_here(dir: &TempDir) -> (Followed, String, AppState) {
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, dir.path()).await;
    in_step(&state).await;
    keep(&dev, "1").await;
    keep(&dev, "2").await;
    (followed, dev, state)
}

#[tokio::test]
async fn a_place_reached_offline_is_answered_offline() {
    let tmp = TempDir::new("places-offline");
    let (mut followed, dev, _state) = kept_here(&tmp).await;
    followed.stop().await;

    assert_eq!(get(&film(&dev, "1")).await["items"], json!([]), "none yet: the viewer starts, saying nothing");
    save(&dev, "1", &partway("p-7")).await;
    let place = get(&film(&dev, "1")).await["items"][0].clone();
    assert_eq!((&place["cursor"], &place["position"], &place["finished"]), (&json!("p-7"), &json!(0.5), &json!(false)));
    assert_eq!(place["plugin"], "vault", "{place}");
    save(&dev, "1", &partway("p-9")).await;
    assert_eq!(opens_at(&dev, "1").await, "p-9");
    assert_eq!(opens_at(&dev, "2").await, Value::Null, "the other film's is its own");
    assert_eq!(status(&dev).await["pending"], 1, "the last one waits");
}

#[tokio::test]
async fn a_place_reached_offline_reaches_the_server() {
    let tmp = TempDir::new("places-reach");
    let (mut followed, dev, state) = kept_here(&tmp).await;
    followed.stop().await;
    let reached = Utc::now();
    save(&dev, "1", &partway("p-7")).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    followed.back().await;

    in_step(&state).await;
    let place = get(&film(&followed.ui, "1")).await["items"][0].clone();
    assert_eq!(place["cursor"], "p-7");
    let at: DateTime<Utc> = serde_json::from_value(place["last_at"].clone()).unwrap();
    assert!(
        at >= reached && at - reached < Duration::milliseconds(900),
        "when it was reached, not sent: {at} {reached}"
    );
    assert_eq!(status(&dev).await["pending"], 0);
    // In step on both sides: nothing goes round again.
    in_step(&state).await;
    assert_eq!(follow::pass(&state).await, follow::PassReport::default());
    // Opening it is enough, before any pass.
    followed.stop().await;
    save(&dev, "2", &partway("p-3")).await;
    followed.back().await;
    assert_eq!(opens_at(&dev, "2").await, "p-3");
    assert_eq!(opens_at(&followed.ui, "2").await, "p-3");
}

#[tokio::test]
async fn the_place_reached_later_wins() {
    let tmp = TempDir::new("places-later");
    let (mut followed, dev, state) = kept_here(&tmp).await;
    save(&followed.ui, "2", &partway("there-first")).await;
    followed.stop().await;
    save(&dev, "1", &partway("here-first")).await;
    save(&dev, "2", &partway("here-later")).await;
    followed.back().await;
    save(&followed.ui, "1", &partway("there-later")).await;

    in_step(&state).await;
    assert_eq!(opens_at(&followed.ui, "1").await, "there-later", "sent later, reached before");
    assert_eq!(opens_at(&followed.ui, "2").await, "here-later");
    followed.stop().await;
    assert_eq!(opens_at(&dev, "1").await, "there-later", "and the device knows");
    assert_eq!(opens_at(&dev, "2").await, "here-later");
    assert_eq!(status(&dev).await["pending"], 0);
}

fn at(position: f64) -> Value {
    json!({ "finished": false, "position": position, "cursor": format!("at-{position}") })
}

/// Read on two devices apart: the place that gave way is said, if it was
/// further on, until there's another.
#[tokio::test]
async fn a_place_further_on_that_gave_way_is_said() {
    let tmp = TempDir::new("places-passed");
    let (mut followed, dev, state) = kept_here(&tmp).await;
    let passed = async || {
        let said = status(&dev).await["passed_places"].as_array().unwrap().clone();
        let one =
            |p: &Value| json!([p["plugin"], p["left"]["item_id"], p["left"]["position"], p["stands"]["position"]]);
        let mut all: Vec<_> = said.iter().map(one).collect();
        all.sort_by_key(Value::to_string);
        all
    };
    save(&followed.ui, "2", &at(0.8)).await;
    followed.stop().await;
    save(&dev, "1", &at(0.6)).await;
    save(&dev, "2", &at(0.3)).await;
    followed.back().await;
    save(&followed.ui, "1", &at(0.4)).await;
    in_step(&state).await;
    let both = [json!(["vault", "1", 0.6, 0.4]), json!(["vault", "2", 0.8, 0.3])];
    assert_eq!(passed().await, both, "the one here, and the one there");
    in_step(&state).await;
    assert_eq!(passed().await, both, "still, a pass on");

    save(&dev, "1", &at(0.45)).await;
    assert_eq!(passed().await, both[1..], "gone on with from where it opened");
    save(&followed.ui, "2", &at(0.35)).await;
    in_step(&state).await;
    assert_eq!(passed().await, [json!(null); 0], "or on the other device");

    // One that's behind loses nothing.
    followed.stop().await;
    save(&dev, "1", &at(0.5)).await;
    followed.back().await;
    save(&followed.ui, "1", &at(0.7)).await;
    in_step(&state).await;
    assert_eq!(passed().await, [json!(null); 0]);
}

/// Says films were finished, or where they were left, as told: without
/// saying when.
#[derive(Clone)]
struct Diary(ProgressItem);

#[async_trait]
impl Plugin for Diary {
    fn manifest(&self) -> Manifest {
        Manifest { offers: vec![OfferedCapability::new(service::PROGRESS)], ..Manifest::new("diary", "Diary", "1") }
    }

    async fn handle_capability(&self, _: &str, _: Value) -> Result<Value, PluginError> {
        Ok(serde_json::to_value(Progress { items: vec![self.0.clone()] }).unwrap())
    }
}

#[tokio::test]
async fn a_finished_title_stays_finished() {
    let tmp = TempDir::new("places-finished");
    let (mut followed, dev, state) = kept_here(&tmp).await;
    let watched = ProgressItem { item_id: "2".into(), media_type: "film".into(), finished: true, ..Default::default() };
    followed.server.register(Diary(watched), None).await;
    followed.stop().await;
    save(&dev, "1", &partway("p-7")).await;
    save(&dev, "2", &partway("p-7")).await;
    followed.back().await;
    save(&followed.ui, "1", &finished("end")).await;
    in_step(&state).await;
    for id in ["1", "2"] {
        let there = get(&film(&followed.ui, id)).await;
        assert_eq!(there["items"][0]["finished"], true, "film {id}: {there}");
    }
    // Started again, later.
    followed.stop().await;
    save(&dev, "1", &partway("p-1")).await;
    followed.back().await;
    in_step(&state).await;
    assert_eq!(opens_at(&followed.ui, "1").await, "p-1");
}

#[tokio::test]
async fn a_place_waiting_survives_a_restart() {
    let tmp = TempDir::new("places-restart");
    let mut followed = Followed::start().await;
    let ui = followed.ui.clone();
    let started = async || {
        let follow = Follow::new(&ui, "default").keeping_in(tmp.path(), offline::ART_CACHE_DEFAULT).unwrap();
        let store = Store::open(&tmp.path().join("store")).await.unwrap();
        AppState::new(Registry::new(), store, None, false).following(follow)
    };
    let state = started().await;
    in_step(&state).await;
    let dev = Server::serve(state.clone()).await.ui;
    keep(&dev, "1").await;
    followed.stop().await;
    save(&dev, "1", &partway("p-7")).await;

    // As the app starts, the server still away.
    let again = started().await;
    let dev = Server::serve(again.clone()).await.ui;
    assert_eq!(opens_at(&dev, "1").await, "p-7");
    assert_eq!(status(&dev).await["pending"], 1);
    followed.back().await;
    in_step(&again).await;
    assert_eq!(opens_at(&followed.ui, "1").await, "p-7");
}

/// `place` as a device whose clock is `off` sends it, reached `ago`.
fn sent_by_a_clock(off: Duration, ago: Duration, mut place: Value) -> Value {
    let clock = Utc::now() + off;
    place["reached_at"] = json!(clock - ago);
    place["sent_at"] = json!(clock);
    place
}

#[tokio::test]
async fn a_wrong_clock_does_not_win_for_ever() {
    let followed = Followed::start().await;
    let ui = &followed.ui;
    let (day, hour, none) = (Duration::days(1), Duration::hours(1), Duration::zero());
    save(ui, "1", &sent_by_a_clock(day, none, partway("ahead"))).await;
    assert_eq!(opens_at(ui, "1").await, "ahead");
    save(ui, "1", &sent_by_a_clock(none, none, partway("right"))).await;
    assert_eq!(opens_at(ui, "1").await, "right", "reached after it, by any clock");
    let stale = save(ui, "1", &sent_by_a_clock(day, hour, partway("ahead, an hour ago"))).await;
    assert_eq!(stale["later"]["cursor"], "right", "the one that stands is said: {stale}");
    assert_eq!(opens_at(ui, "1").await, "right");
    save(ui, "1", &sent_by_a_clock(-day, none, partway("behind"))).await;
    assert_eq!(opens_at(ui, "1").await, "behind", "nor does one behind always lose");

    // One that doesn't say its clock is never later than when it came.
    let mut unsaid = sent_by_a_clock(day, none, partway("ahead"));
    unsaid.as_object_mut().unwrap().remove("sent_at");
    save(ui, "2", &unsaid).await;
    save(ui, "2", &partway("after")).await;
    assert_eq!(opens_at(ui, "2").await, "after");
}

/// Hides film 1 from everyone, while it's on.
#[derive(Clone, Default)]
struct Curfew(Arc<AtomicBool>);

#[async_trait]
impl Plugin for Curfew {
    fn manifest(&self) -> Manifest {
        let policy = OfferedCapability { cache_secs: Some(0), ..OfferedCapability::new(service::POLICY) };
        Manifest { offers: vec![policy], ..Manifest::new("curfew", "Curfew", "1") }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        let on = self.0.load(Ordering::SeqCst);
        Ok(PolicyAnswer { allowed: q.items.iter().map(|i| !(on && i.item_id == "1")).collect() })
    }
}

#[tokio::test]
async fn a_refused_place_says_so_and_holds_up_no_other() {
    let tmp = TempDir::new("places-refused");
    let (mut followed, dev, state) = kept_here(&tmp).await;
    let curfew = Curfew::default();
    followed.server.register(curfew.clone(), None).await;
    followed.stop().await;
    save(&dev, "1", &partway("p-7")).await;
    save(&dev, "2", &partway("p-8")).await;
    curfew.0.store(true, Ordering::SeqCst);
    followed.back().await;

    in_step(&state).await;
    assert_eq!(opens_at(&followed.ui, "2").await, "p-8", "the other went");
    let said = status(&dev).await;
    let refused = said["refused_places"].as_array().unwrap();
    assert_eq!(refused.len(), 1, "{said}");
    assert_eq!((&refused[0]["plugin"], &refused[0]["item_id"]), (&json!("vault"), &json!("1")));
    assert!(refused[0]["error"].as_str().unwrap().contains("hidden by policy"), "{said}");
    assert_eq!(said["pending"], 0, "it isn't on its way");
    // A viewer saving one is told.
    let told = reqwest::Client::new().put(film(&dev, "1")).json(&partway("p-9")).send().await.unwrap();
    assert_eq!(told.status(), StatusCode::FORBIDDEN);

    // Allowed again: it goes when a pass is asked for.
    curfew.0.store(false, Ordering::SeqCst);
    let now: Value =
        reqwest::Client::new().post(format!("{dev}/api/v1/sync/now")).send().await.unwrap().json().await.unwrap();
    assert_eq!(now["refused_places"], json!([]), "{now}");
    assert_eq!(opens_at(&followed.ui, "1").await, "p-9");
}

#[tokio::test]
async fn a_place_the_server_fails_to_take_waits_and_holds_up_no_other() {
    let tmp = TempDir::new("places-failing");
    let (mut followed, dev, state) = kept_here(&tmp).await;
    followed.stop().await;
    save(&dev, "1", &partway("p-7")).await;
    save(&dev, "2", &partway("p-8")).await;
    *followed.fails.lock().unwrap() = Some("/vault/film/1".into());
    followed.back().await;

    let report = follow::pass(&state).await;
    assert!(report.error.as_deref().is_some_and(|e| e.contains("500")), "said: {report:?}");
    assert_eq!(opens_at(&followed.ui, "2").await, "p-8", "the other went");
    assert_eq!(opens_at(&dev, "1").await, "p-7", "answered here meanwhile");
    assert_eq!(status(&dev).await["pending"], 1);
    *followed.fails.lock().unwrap() = None;
    in_step(&state).await;
    assert_eq!(opens_at(&followed.ui, "1").await, "p-7");
}

/// A device's state of `user` at a server behind a login, over `store`.
async fn device_of(user: &str, server: &str, store: &Store, dir: &Path) -> (String, AppState) {
    let follow = Follow::new(server, "default").passing_on("x-auth-request-email", user).unwrap();
    let follow = follow.keeping_in(dir, offline::ART_CACHE_DEFAULT).unwrap();
    let state = AppState::new(Registry::new(), store.clone(), None, false).following(follow);
    (Server::serve(state.clone()).await.ui, state)
}

#[tokio::test]
async fn one_users_places_never_reach_another() {
    let tmp = TempDir::new("places-whose");
    let (ada, bo) = ("ada@example.com", "bo@example.com");
    let mut followed = Followed::behind(Vault::default(), true).await;
    let store = Store::in_memory().await.unwrap();
    let there = async |ui: String, user: &str| {
        let r = reqwest::Client::new().get(film(&ui, "1")).header("x-auth-request-email", user);
        r.send().await.unwrap().json::<Value>().await.unwrap()["items"].clone()
    };
    let (dev, state) = device_of(ada, &followed.ui, &store, tmp.path()).await;
    in_step(&state).await;
    keep(&dev, "1").await;
    followed.stop().await;
    save(&dev, "1", &partway("adas")).await;
    followed.back().await;

    // The device is signed in as bo from now.
    let (_, state) = device_of(bo, &followed.ui, &store, tmp.path()).await;
    in_step(&state).await;
    // Nor is the server so much as told of it, as bo: that would fail.
    let (dev, state) = device_of(bo, &followed.ui, &store, tmp.path()).await;
    *followed.fails.lock().unwrap() = Some("/vault/film/1".into());
    in_step(&state).await;
    *followed.fails.lock().unwrap() = None;
    assert_eq!(there(followed.ui.clone(), bo).await, json!([]));
    assert_eq!(there(followed.ui.clone(), ada).await, json!([]), "nor is it sent as anyone else");
    followed.stop().await;
    assert_eq!(get(&film(&dev, "1")).await["items"], json!([]), "nor answered here");
    assert_eq!(status(&dev).await["pending"], 0);
    followed.back().await;

    // Ada again: hers is still here, and goes.
    let (_, state) = device_of(ada, &followed.ui, &store, tmp.path()).await;
    in_step(&state).await; // Says who is signed in.
    in_step(&state).await;
    assert_eq!(there(followed.ui.clone(), ada).await[0]["cursor"], "adas");
    assert_eq!(there(followed.ui.clone(), bo).await, json!([]));

    let mut hers = partway("adas");
    hers["user"] = json!(ada);
    let sent = reqwest::Client::new().put(film(&followed.ui, "1")).header("x-auth-request-email", bo).json(&hers);
    assert_eq!(sent.send().await.unwrap().status(), StatusCode::FORBIDDEN);
}

/// What a plugin there knows and this server never saw saved.
#[tokio::test]
async fn a_place_known_there_as_the_item_was_kept_is_answered_offline() {
    let tmp = TempDir::new("places-known");
    let mut followed = Followed::start().await;
    let left = ProgressItem {
        item_id: "1".into(),
        media_type: "film".into(),
        cursor: Some("p-4".into()),
        ..Default::default()
    };
    followed.server.register(Diary(left), None).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    in_step(&state).await;
    keep(&dev, "1").await;
    followed.stop().await;
    assert_eq!(opens_at(&dev, "1").await, "p-4");
    assert_eq!(status(&dev).await["pending"], 0, "nothing to send");
}

#[tokio::test]
async fn a_place_in_an_item_of_the_devices_own_stays_on_it() {
    let tmp = TempDir::new("places-own");
    let followed = Followed::start().await;
    let follow = Follow::new(&followed.ui, "default").keeping_in(tmp.path(), offline::ART_CACHE_DEFAULT).unwrap();
    let store = Store::in_memory().await.unwrap();
    let state = AppState::new(Registry::new(), store, None, false).with_login_secret(common::LOGIN_SECRET);
    let state = state.following(follow);
    let dev = Server::serve(state.clone()).await;
    assert!(dev.register(Vault::default(), None).await.status().is_success());
    in_step(&state).await;
    save(&dev.ui, "1", &partway("here")).await;
    assert_eq!(status(&dev.ui).await["pending"], 0);
    in_step(&state).await;
    assert_eq!(opens_at(&dev.ui, "1").await, "here");
    assert_eq!(opens_at(&followed.ui, "1").await, Value::Null, "the server has another of that name");
}

#[tokio::test]
async fn a_place_is_no_document_to_push() {
    let followed = Followed::start().await;
    let to = format!("{}/api/v1/sync/docs/vault/%40places/default:film:1", followed.ui);
    let sent = json!({ "body": "{}", "written_at": Utc::now() });
    let r = reqwest::Client::new().put(to).json(&sent).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "it's judged where it's saved");
}
