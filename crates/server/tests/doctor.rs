//! The Doctor keeps every plugin that registered: its own checks run, and
//! one that goes quiet fails until it's back or an admin forgets it.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Manifest, NeededCapability, OfferedCapability, PluginCheck, Setting, SettingKind,
    runtime::{self, Plugin, PluginError},
};
use palantarr_server::{api, registry::Registry};
use serde_json::Value;

/// Declares a check that fails.
struct Probe;

#[async_trait]
impl Plugin for Probe {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "probe".into(),
            name: "Probe".into(),
            version: "0".into(),
            checks: vec![PluginCheck { id: "reach".into(), label: "Upstream answers".into() }],
            ..Default::default()
        }
    }
    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        assert_eq!(id, "reach");
        Ok(CheckOutcome::failed("upstream down"))
    }
}

fn as_user(method: reqwest::Method, url: String, user: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().request(method, url).header("X-Auth-Request-Email", user)
}

/// The Doctor's lines: each check, then the summary.
async fn doctor(ui: &str) -> Vec<Value> {
    common::lines(as_user(reqwest::Method::GET, format!("{ui}/api/v1/doctor"), "ada@example.com").send().await.unwrap())
        .await
}

fn check<'a>(lines: &'a [Value], id: &str) -> Option<&'a Value> {
    lines.iter().find(|c| c["id"] == id)
}

#[tokio::test]
async fn a_plugin_that_goes_quiet_fails_until_forgotten() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET);
    let clock = state.clock();
    let s = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state)).await,
    };
    let url = common::spawn(runtime::router(Arc::new(Probe))).await;
    // ada first: admin.
    as_user(reqwest::Method::GET, format!("{}/api/v1/me", s.ui), "ada@example.com").send().await.unwrap();
    assert!(s.register_url(&url, None).await.status().is_success());

    // Live: it answers, and its own check runs, failing as a warning.
    let d = doctor(&s.ui).await;
    assert_eq!(check(&d, "plugin:probe").unwrap()["ok"], true);
    let own = check(&d, "plugin-check:probe:reach").unwrap();
    assert_eq!(
        (own["ok"].as_bool(), own["message"].as_str(), own["severity"].as_str()),
        (Some(false), Some("upstream down"), Some("warning"))
    );
    assert_eq!(d.last().unwrap()["health"], "amber");

    // Quiet: it fails, says since when, and offers to be forgotten.
    clock.advance(Duration::from_secs(palantarr_sdk::EXPIRE_AFTER_SECS + 1));
    let d = doctor(&s.ui).await;
    let quiet = check(&d, "plugin:probe").unwrap();
    assert_eq!(quiet["ok"], false);
    assert!(quiet["message"].as_str().unwrap().starts_with("Not heard from since"), "{quiet}");
    assert_eq!(quiet["can_fix"], true);
    assert!(check(&d, "plugin-check:probe:reach").is_none(), "its own checks wait for it");

    // Only an admin forgets it.
    let fix = |who: &'static str| {
        as_user(reqwest::Method::POST, format!("{}/api/v1/doctor/fix/plugin:probe", s.ui), who).send()
    };
    assert_eq!(fix("bo@example.com").await.unwrap().status(), 403);
    let fixed: Value = fix("ada@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(fixed["ok"], true);
    assert!(check(&doctor(&s.ui).await, "plugin:probe").is_none());

    // Back again, it's back in the Doctor.
    assert!(s.register_url(&url, None).await.status().is_success());
    assert_eq!(check(&doctor(&s.ui).await, "plugin:probe").unwrap()["ok"], true);
}

#[tokio::test]
async fn no_sign_in_is_a_warning_once_published_beyond_this_machine() {
    let login = |require_auth: bool, published_on: Option<&'static str>| async move {
        let state =
            api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, require_auth)
                .with_login_secret(common::LOGIN_SECRET)
                .with_published_on(published_on);
        let ui = common::spawn(api::router(state)).await;
        check(&doctor(&ui).await, "login").unwrap().clone()
    };
    let open = login(false, Some("0.0.0.0")).await;
    assert_eq!(login(false, Some("palantarr.example")).await["ok"], false, "a host name");
    assert_eq!((open["ok"].as_bool(), open["severity"].as_str()), (Some(false), Some("warning")), "{open}");
    assert!(open["message"].as_str().unwrap().contains("0.0.0.0"), "{open}");
    assert!(!open["message"].as_str().unwrap().contains("  "), "one sentence, not a broken line: {open}");
    let named = login(false, Some("127.0.0.1, nas.lan")).await;
    assert_eq!(named["ok"], false, "any name beyond this machine: {named}");
    assert!(named["message"].as_str().unwrap().contains("nas.lan"), "{named}");
    for (require_auth, on) in [
        (false, Some("127.0.0.1")),
        (false, Some("::1")),
        (false, Some("palantarr.localhost")),
        (false, None),
        (true, Some("0.0.0.0")),
    ] {
        assert_eq!(login(require_auth, on).await["ok"], true, "{require_auth} {on:?}");
    }
}

/// Needs two capabilities nobody offers yet, and another it can do without.
struct Needy;

#[async_trait]
impl Plugin for Needy {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "needy".into(),
            name: "Needy".into(),
            version: "0".into(),
            needs: vec![
                NeededCapability::new("thing.lookup").media_type("widget").reason("Find a widget's details").required(),
                NeededCapability::new("thing.send").required(),
                NeededCapability::new("thing.extra"),
            ],
            ..Default::default()
        }
    }
}

/// Offers `thing.lookup` for widgets, and `thing.send`.
struct Offers;

#[async_trait]
impl Plugin for Offers {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "offers".into(),
            name: "Offers".into(),
            version: "0".into(),
            offers: vec![
                OfferedCapability::new("thing.lookup").media_type("widget"),
                OfferedCapability::new("thing.send"),
            ],
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn a_plugins_required_needs_are_one_warning_saying_what_is_missing_what_for_and_where_its_found() {
    let s = common::Server::start(None, false).await;
    as_user(reqwest::Method::GET, format!("{}/api/v1/me", s.ui), "ada@example.com").send().await.unwrap();
    assert!(s.register(Needy, None).await.status().is_success());

    let d = doctor(&s.ui).await;
    let need = check(&d, "needs:needy").unwrap();
    assert_eq!((need["ok"].as_bool(), need["severity"].as_str()), (Some(false), Some("warning")));
    let said = need["message"].as_str().unwrap();
    for part in ["thing.lookup for widget (Find a widget's details): no plugin here offers it", "thing.send"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("thing.extra"), "an optional need isn't missed: {said}");
    assert!(!said.contains("can't work"), "what needs none of these still does: {said}");
    assert_eq!(d.iter().filter(|c| c["id"].as_str().is_some_and(|id| id.starts_with("need"))).count(), 1, "one row");
    assert_eq!(
        need["resolves"],
        serde_json::json!([
            { "at": "store", "capability": "thing.lookup" },
            { "at": "store", "capability": "thing.send" },
            { "at": "permissions", "plugin": "needy" },
        ])
    );

    // Offered: what's left is an admin's approval, which it says and doesn't
    // warn of.
    assert!(s.register(Offers, None).await.status().is_success());
    let d = doctor(&s.ui).await;
    let met = check(&d, "needs:needy").unwrap();
    assert_eq!(met["ok"], true);
    assert!(met["message"].as_str().unwrap().contains("until an admin approves"), "{met}");
    for capability in ["thing.lookup", "thing.send"] {
        let grant = format!("{}/api/v1/broker/grants/needy/{capability}", s.ui);
        let approved = serde_json::json!({ "approved": true });
        let put = as_user(reqwest::Method::PUT, grant, "ada@example.com").json(&approved).send().await.unwrap();
        assert!(put.status().is_success());
    }
    let d = doctor(&s.ui).await;
    let met = check(&d, "needs:needy").unwrap();
    assert!(!met["message"].as_str().unwrap().contains("approve"), "{met}");
    assert!(met.get("resolves").is_none(), "nothing to resolve: {met}");
}

#[tokio::test]
async fn a_failing_check_says_where_its_plugin_is_set_up() {
    let s = common::Server::start(None, false).await;
    as_user(reqwest::Method::GET, format!("{}/api/v1/me", s.ui), "ada@example.com").send().await.unwrap();
    assert!(s.register(Probe, None).await.status().is_success());
    assert!(s.register(Needy, None).await.status().is_success());
    assert!(s.register_reporting(Unset, serde_json::json!({ "url": "missing" })).await.status().is_success());

    let d = doctor(&s.ui).await;
    let resolves = |id: &str| check(&d, id).unwrap()["resolves"].clone();
    assert_eq!(resolves("plugin-config:unset"), serde_json::json!([{ "at": "settings", "plugin": "unset" }]));
    let own = resolves("plugin-check:probe:reach");
    assert_eq!(own, serde_json::json!([{ "at": "plugin", "plugin": "probe" }]), "it has no settings");
    // What offers a need is here, and not set up: its settings, not the store.
    let need = check(&d, "needs:needy").unwrap();
    assert!(need["message"].as_str().unwrap().contains("not set up: Unset"), "{need}");
    assert_eq!(need["resolves"][0], serde_json::json!({ "at": "settings", "plugin": "unset" }));
    assert!(check(&d, "plugin:probe").unwrap().get("resolves").is_none(), "one that passes needs none");
}

/// Offers `thing.lookup` once its address is set.
struct Unset;

#[async_trait]
impl Plugin for Unset {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "unset".into(),
            name: "Unset".into(),
            version: "0".into(),
            settings: vec![Setting::new("url", "Address", SettingKind::Url).required()],
            offers: vec![OfferedCapability::new("thing.lookup").media_type("widget")],
            ..Default::default()
        }
    }
}

/// Counts how often its check runs.
struct Counted(Arc<std::sync::atomic::AtomicUsize>);

#[async_trait]
impl Plugin for Counted {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "counted".into(),
            name: "Counted".into(),
            version: "0".into(),
            checks: vec![PluginCheck { id: "reach".into(), label: "Upstream answers".into() }],
            ..Default::default()
        }
    }
    async fn check(&self, _: &str) -> Result<CheckOutcome, PluginError> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(CheckOutcome::ok("up"))
    }
}

#[tokio::test]
async fn a_plugins_own_check_is_asked_once_a_minute_however_many_look() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET);
    let clock = state.clock();
    let s = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state)).await,
    };
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let url = common::spawn(runtime::router(Arc::new(Counted(runs.clone())))).await;
    assert!(s.register_url(&url, None).await.status().is_success());
    let ran = || runs.load(std::sync::atomic::Ordering::SeqCst);

    for _ in 0..3 {
        assert_eq!(check(&doctor(&s.ui).await, "plugin-check:counted:reach").unwrap()["message"], "up");
    }
    assert_eq!(ran(), 1, "every tab, Home and the indicator share one answer");

    let fresh = common::lines(
        as_user(reqwest::Method::GET, format!("{}/api/v1/doctor?fresh=true", s.ui), "ada@example.com")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert!(check(&fresh, "plugin-check:counted:reach").is_some());
    assert_eq!(ran(), 2, "a re-check asks again");

    clock.advance(Duration::from_secs(61));
    doctor(&s.ui).await;
    assert_eq!(ran(), 3, "and so does a minute passing");
}

/// Where plugins live, and asking them again, are for who may manage
/// plugins: anyone else sees how they stand.
#[tokio::test]
async fn only_an_admin_sees_where_plugins_live_or_has_them_asked_again() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET);
    let clock = state.clock();
    let s = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state)).await,
    };
    // ada first: admin; bo browses.
    as_user(reqwest::Method::GET, format!("{}/api/v1/me", s.ui), "ada@example.com").send().await.unwrap();
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let url = common::spawn(runtime::router(Arc::new(Counted(runs.clone())))).await;
    assert!(s.register_url(&url, None).await.status().is_success());
    let address = url.trim_start_matches("http://").to_owned();
    let ran = || runs.load(std::sync::atomic::Ordering::SeqCst);
    let report = |who: &'static str, query: &'static str| {
        let url = format!("{}/api/v1/doctor{query}", s.ui);
        async move { as_user(reqwest::Method::GET, url, who).send().await.unwrap().text().await.unwrap() }
    };

    let admins = report("ada@example.com", "").await;
    assert!(admins.contains(&address), "{admins}");
    let browsing = report("bo@example.com", "").await;
    assert!(!browsing.contains(&address), "{browsing}");
    let answers: Vec<Value> = browsing.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(check(&answers, "plugin:counted").unwrap()["ok"], true, "how it stands, still");

    assert_eq!(ran(), 1);
    report("bo@example.com", "?fresh=true").await;
    assert_eq!(ran(), 1, "not asked again for who doesn't manage plugins");
    report("ada@example.com", "?fresh=true").await;
    assert_eq!(ran(), 2, "an admin's re-check asks again");

    // Quiet, it's said since when, and where only to an admin.
    clock.advance(Duration::from_secs(palantarr_sdk::EXPIRE_AFTER_SECS + 1));
    assert!(report("ada@example.com", "").await.contains(&address));
    let browsing = report("bo@example.com", "").await;
    assert!(browsing.contains("Not heard from since") && !browsing.contains(&address), "{browsing}");
}

/// A field of `thing`, declared with `kind` and `label`.
fn declaring(id: &str, kind: palantarr_sdk::FieldKind, label: &str) -> common::Fixed {
    common::Fixed(Manifest {
        id: id.into(),
        name: id.into(),
        version: "0".into(),
        media_types: vec![
            palantarr_sdk::MediaType::new("thing", "Things").field(palantarr_sdk::Field::new("score", label, kind)),
        ],
        ..Default::default()
    })
}

#[tokio::test]
async fn a_field_declared_two_ways_in_one_media_type_is_a_warning() {
    use palantarr_sdk::FieldKind::{Number, Rating};
    let s = common::Server::start(None, false).await;
    for id in ["one", "two"] {
        assert!(s.register(declaring(id, Rating, "Score"), None).await.status().is_success());
    }
    assert_eq!(check(&doctor(&s.ui).await, "fields-agree").unwrap()["ok"], true);

    assert!(s.register(declaring("three", Number, "Stars"), None).await.status().is_success());
    let c = check(&doctor(&s.ui).await, "fields-agree").unwrap().clone();
    assert_eq!((c["ok"].as_bool(), c["severity"].as_str()), (Some(false), Some("warning")), "{c}");
    let said = c["message"].as_str().unwrap();
    for named in ["thing score kind", "rating (one, two)", "number (three)", "label", "\"Stars\" (three)"] {
        assert!(said.contains(named), "{named}: {said}");
    }
}

/// Its own check answers once it's let: an upstream that's slow.
struct Slow(Arc<tokio::sync::Notify>);

#[async_trait]
impl Plugin for Slow {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "slow".into(),
            name: "Slow".into(),
            version: "0".into(),
            checks: vec![PluginCheck { id: "reach".into(), label: "Upstream answers".into() }],
            ..Default::default()
        }
    }
    async fn check(&self, _: &str) -> Result<CheckOutcome, PluginError> {
        self.0.notified().await;
        Ok(CheckOutcome::ok("late, but up"))
    }
}

/// The next whole line of a streamed answer.
async fn next_line(r: &mut reqwest::Response, buf: &mut String) -> Option<Value> {
    loop {
        if let Some(end) = buf.find('\n') {
            let line: String = buf.drain(..=end).collect();
            return Some(serde_json::from_str(&line).unwrap());
        }
        let chunk = palantarr_sdk::testing::comes("a line", r.chunk()).await.unwrap()?;
        buf.push_str(std::str::from_utf8(&chunk).unwrap());
    }
}

#[tokio::test]
async fn each_check_is_sent_as_it_finishes_not_after_the_slowest() {
    let s = common::Server::start(None, false).await;
    let open = Arc::new(tokio::sync::Notify::new());
    assert!(s.register(Slow(open.clone()), None).await.status().is_success());

    let mut r =
        as_user(reqwest::Method::GET, format!("{}/api/v1/doctor", s.ui), "ada@example.com").send().await.unwrap();
    let header = |name: &str| r.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    assert_eq!(header("content-type").as_deref(), Some("application/x-ndjson"));
    assert_eq!(header("x-accel-buffering").as_deref(), Some("no"), "a proxy passes each line on");
    let mut buf = String::new();
    let first = next_line(&mut r, &mut buf).await.unwrap();
    assert!(first["id"].is_string() && first["id"] != "plugin-check:slow:reach", "{first}");

    open.notify_one();
    let mut rest = vec![];
    while let Some(line) = next_line(&mut r, &mut buf).await {
        rest.push(line);
    }
    assert_eq!(check(&rest, "plugin-check:slow:reach").unwrap()["message"], "late, but up");
    let last = rest.last().unwrap();
    assert!(last["id"].is_null() && last["health"].is_string() && last["checked_at"].is_string(), "{last}");
}

// --- The deployment's own plugins ---

#[tokio::test]
async fn a_plugin_the_deployment_runs_that_never_registers_is_a_warning_once_it_has_had_time_to_start() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    state.registry.deployed(["probe", "stuck", "elsewhere"].map(str::to_owned));
    state.registry.expecting(["probe", "stuck"].map(str::to_owned));
    let clock = state.clock();
    let s = common::Server::serve(state).await;
    let url = common::spawn(runtime::router(Arc::new(Probe))).await;
    assert!(s.register_url(&url, None).await.status().is_success());

    let d = doctor(&s.ui).await;
    assert!(check(&d, "plugin-missing:stuck").is_none(), "it may still be starting");

    clock.advance(palantarr_server::registry::STARTS_WITHIN);
    assert!(s.register_url(&url, None).await.status().is_success());
    let d = doctor(&s.ui).await;
    let stuck = check(&d, "plugin-missing:stuck").unwrap();
    assert_eq!((stuck["ok"].as_bool(), stuck["severity"].as_str()), (Some(false), Some("warning")));
    assert!(stuck["label"].as_str().unwrap().contains("stuck"), "{stuck}");
    assert!(stuck["message"].as_str().unwrap().contains("hasn't heard from it"), "{stuck}");
    assert!(check(&d, "plugin-missing:probe").is_none(), "it's here");
    assert!(check(&d, "plugin-missing:elsewhere").is_none(), "it may be run, and isn't expected");

    // One heard from, then gone, is the quiet check's alone.
    clock.advance(Duration::from_secs(palantarr_sdk::EXPIRE_AFTER_SECS + 1));
    let d = doctor(&s.ui).await;
    assert_eq!(check(&d, "plugin:probe").unwrap()["ok"], false);
    assert!(check(&d, "plugin-missing:probe").is_none(), "one row for one plugin");
}
