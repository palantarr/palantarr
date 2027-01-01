//! The launcher on Android, through a real server: a program there is an
//! app, approved as installed (its package and signing certificate pinned)
//! and started by intent, every value checked as a program's arguments are,
//! each launch logged. The phone is a fake: the apps it has, and the
//! intents it was asked to start.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use palantarr_sdk::{
    AndroidApp, ArgPart, ArgTemplate, Intent, IntentTemplate, LaunchRequest, LaunchState, Manifest, Program, SlotKind,
    runtime::{self, Host, HostError},
    testing::Logs,
};
use palantarr_server::{
    api,
    launcher::{Apps, Launcher},
    registry::Registry,
};
use serde_json::{Value, json};

const PLUGIN: &str = "player";
const PACKAGE: &str = "org.example.player";

/// The apps installed, by package, each its signing certificates' SHA-256;
/// and the intents started.
#[derive(Default)]
struct Phone {
    installed: Mutex<BTreeMap<String, String>>,
    started: Mutex<Vec<Intent>>,
}

impl Phone {
    fn with(package: &str, signer: &str) -> Arc<Phone> {
        let phone = Phone::default();
        phone.install(package, signer);
        Arc::new(phone)
    }

    fn install(&self, package: &str, signer: &str) {
        self.installed.lock().unwrap().insert(package.into(), signer.into());
    }

    fn started(&self) -> Vec<Intent> {
        self.started.lock().unwrap().clone()
    }
}

impl Apps for Phone {
    fn signer(&self, package: &str) -> Result<String, String> {
        self.installed.lock().unwrap().get(package).cloned().ok_or_else(|| "isn't installed on this device".into())
    }

    fn start(&self, intent: &Intent) -> Result<(), String> {
        self.started.lock().unwrap().push(intent.clone());
        Ok(())
    }
}

fn manifest() -> Manifest {
    let play = IntentTemplate::new("play")
        .action("android.intent.action.VIEW")
        .activity("org.example.player.PlayActivity")
        .data(ArgPart::slot("game", SlotKind::Url))
        .extra("CORE", ArgPart::slot("core", SlotKind::choice(&["snes", "gba"])))
        .extra("FULLSCREEN", ArgPart::literal("true"));
    Manifest {
        id: PLUGIN.into(),
        name: "Player".into(),
        version: "1".into(),
        programs: vec![
            Program::new("player", "Plays games")
                .runs(ArgTemplate::new("play", [ArgPart::slot("game", SlotKind::Url)]))
                .on_android(AndroidApp::new(PACKAGE).starts(play)),
            Program::new("desk", "Runs on desktops only").runs(ArgTemplate::new("run", [ArgPart::literal("--x")])),
        ],
        ..Default::default()
    }
}

/// A server on `phone`, and the plugin's own way to it.
async fn server(phone: Arc<Phone>) -> (common::Server, Host) {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let state = state.with_launcher(Launcher::starting_apps(phone));
    let server = common::Server::serve(state.with_login_secret(common::LOGIN_SECRET)).await;
    let url = common::spawn(runtime::router(Arc::new(common::Fixed(manifest())))).await;
    let host = Host::new(&server.plugins, &url, None);
    host.register().await.unwrap();
    (server, host)
}

async fn decide(server: &common::Server, program: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/{PLUGIN}/runs.{program}", server.ui))
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn approve(server: &common::Server) {
    let r = decide(server, "player", json!({ "approved": true })).await;
    assert!(r.status().is_success(), "approving: {}", r.text().await.unwrap());
}

async fn grants(server: &common::Server) -> Value {
    reqwest::get(format!("{}/api/v1/broker/grants", server.ui)).await.unwrap().json().await.unwrap()
}

fn play(core: &str) -> LaunchRequest {
    LaunchRequest::new("player", "play").value("game", "https://games.example/1").value("core", core)
}

#[tokio::test]
async fn an_app_is_approved_as_installed_its_package_and_signer_pinned() {
    let phone = Arc::new(Phone::default());
    let (server, host) = server(phone.clone()).await;
    let shown = grants(&server).await;
    assert_eq!((&shown["launcher"], &shown["apps"]), (&json!(true), &json!(true)), "{shown}");
    let by = |c: &str| shown["grants"].as_array().unwrap().iter().find(|g| g["capability"] == c).cloned().unwrap();
    assert_eq!(by("runs.player")["package"], PACKAGE);
    assert!(by("runs.desk").get("package").is_none(), "declares no Android app");

    let missing = decide(&server, "player", json!({ "approved": true })).await;
    assert_eq!(missing.status(), 422);
    assert!(missing.text().await.unwrap().contains("isn't installed"));
    let desk = decide(&server, "desk", json!({ "approved": true, "path": "/usr/bin/desk" })).await;
    assert_eq!(desk.status(), 422);
    assert!(desk.text().await.unwrap().contains("declares no Android app"));

    phone.install(PACKAGE, "ab12");
    let elsewhere = decide(&server, "player", json!({ "approved": true, "path": "/data/app/x.apk" })).await;
    assert_eq!(elsewhere.status(), 422, "an app is its package, not a path");
    approve(&server).await;
    let approved = grants(&server).await;
    let player = approved["grants"].as_array().unwrap().iter().find(|g| g["capability"] == "runs.player").unwrap();
    assert_eq!((&player["path"], &player["effective_allowed"]), (&json!(PACKAGE), &json!(true)));
    assert!(host.launch(&play("snes")).await.is_ok());

    // Signed otherwise since (another app by that name): refused until
    // approved again.
    phone.install(PACKAGE, "cd34");
    let changed = host.launch(&play("snes")).await.unwrap_err().to_string();
    assert!(changed.contains("changed since it was approved"), "{changed}");
    assert_eq!(phone.started().len(), 1);
}

#[tokio::test]
async fn a_launch_on_android_starts_its_intent_and_is_logged() {
    let logs = Logs::capture();
    let phone = Phone::with(PACKAGE, "ab12");
    let (server, host) = server(phone.clone()).await;
    match host.launch(&play("snes")).await.unwrap_err() {
        HostError::PermissionDenied { permission, .. } => assert_eq!(permission, "runs.player"),
        other => panic!("{other}"),
    }
    approve(&server).await;
    let launch = host.launch(&play("gba")).await.unwrap();
    assert_eq!((launch.state, launch.exit_code), (LaunchState::Exited, None), "handed to the app: {launch:?}");
    assert_eq!(host.launch_status(&launch.id, 0).await.unwrap().id, launch.id);
    assert_eq!(host.stop_launch(&launch.id).await.unwrap().state, LaunchState::Exited);
    let started = phone.started();
    assert_eq!(started.len(), 1);
    let intent = &started[0];
    assert_eq!(
        (intent.package.as_str(), intent.action.as_str(), intent.data.as_deref()),
        (PACKAGE, "android.intent.action.VIEW", Some("https://games.example/1"))
    );
    assert_eq!(intent.extras.get("CORE").map(String::as_str), Some("gba"));
    let text = logs.text();
    let line = text.lines().find(|l| l.contains("app started")).unwrap_or_else(|| panic!("{text}"));
    for said in [PLUGIN, PACKAGE, "play", "https://games.example/1"] {
        assert!(line.contains(said), "{said} in {line}");
    }
}

#[tokio::test]
async fn a_launch_value_cannot_become_an_intents_extra() {
    let logs = Logs::capture();
    let phone = Phone::with(PACKAGE, "ab12");
    let (server, host) = server(phone.clone()).await;
    approve(&server).await;
    for bad in ["-e", "--es=CORE", "snes\nEXEC", "a\0b", "", "n64"] {
        let refused = host.launch(&play(bad)).await.unwrap_err().to_string();
        assert!(refused.contains("HTTP 422") && refused.contains("core"), "{bad:?}: {refused}");
    }
    let extra = host.launch(&play("snes").value("EXEC", "x")).await.unwrap_err().to_string();
    assert!(extra.contains("no slot \"EXEC\""), "{extra}");
    let local = LaunchRequest::new("player", "play").value("game", "http://127.0.0.1/x").value("core", "snes");
    assert!(host.launch(&local).await.unwrap_err().to_string().contains("this machine or a private network"));
    let unknown = host.launch(&LaunchRequest::new("player", "shell")).await.unwrap_err().to_string();
    assert!(unknown.contains("HTTP 404"), "{unknown}");
    assert!(phone.started().is_empty());
    assert!(!logs.text().contains("app started"), "{}", logs.text());
}
