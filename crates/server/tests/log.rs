//! The app's log of the server: who may read it, what it holds and in what
//! order, that it goes on from where a browser was, that no secret is in
//! it, and that a plugin's own warnings are, under its name.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{sync::Arc, time::Duration};

use common::{Fixed, LOGIN_SECRET, Server};
use palantarr_sdk::{
    Manifest, ScheduledJob, Setting, SettingKind,
    log::recent::{Bounds, Keeping, Recent},
};
use palantarr_server::{api::AppState, log::keeps, registry::Registry, users::Users};
use palantarr_store::Store;
use reqwest::{Response, StatusCode};
use serde_json::{Value, json};
use tracing_subscriber::layer::SubscriberExt as _;

/// A server, its log kept apart from other tests' while this is held.
struct Logged {
    server: Server,
    state: AppState,
    _logging: tracing::subscriber::DefaultGuard,
}

async fn logged(entries: usize, require_auth: bool) -> Logged {
    let log = Arc::new(Recent::new(Bounds { entries, bytes: 1 << 20 }, keeps));
    let logs = tracing_subscriber::registry().with(Keeping(log.clone()));
    let sealer = palantarr_server::secrets::Sealer::from_key(&"s".repeat(32)).unwrap();
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, require_auth)
        .with_login_secret(LOGIN_SECRET)
        .with_sealer(sealer);
    let state = AppState { log, users: Users::new(["ada@example.com".to_owned()]), ..state };
    Logged { server: Server::serve(state.clone()).await, state, _logging: tracing::subscriber::set_default(logs) }
}

/// A browser's stream, and what of it isn't read yet.
struct Stream(Response, String);

impl Stream {
    /// The next event's id and data.
    async fn next(&mut self) -> (String, Value) {
        loop {
            if let Some((event, rest)) = self.1.split_once("\n\n").map(|(e, r)| (e.to_owned(), r.to_owned())) {
                self.1 = rest;
                let line = |name: &str| event.lines().find_map(|l| l.strip_prefix(name)).map(str::trim);
                if let (Some(id), Some(data)) = (line("id:"), line("data:")) {
                    return (id.to_owned(), serde_json::from_str(data).unwrap());
                }
                continue;
            }
            let chunk = tokio::time::timeout(Duration::from_secs(10), self.0.chunk()).await.expect("an event in time");
            self.1.push_str(std::str::from_utf8(&chunk.unwrap().expect("still open")).unwrap());
        }
    }
}

async fn open(server: &Server, user: Option<&str>, last: Option<&str>) -> Response {
    let mut req = reqwest::Client::new().get(format!("{}/api/v1/log", server.ui));
    if let Some(user) = user {
        req = req.header("x-auth-request-email", user).header("x-palantarr-login", LOGIN_SECRET);
    }
    if let Some(last) = last {
        req = req.header("last-event-id", last);
    }
    req.send().await.unwrap()
}

async fn stream(server: &Server, last: Option<&str>) -> Stream {
    let opened = open(server, None, last).await;
    assert_eq!(opened.status(), StatusCode::OK);
    assert_eq!(opened.headers()["content-type"], "text/event-stream");
    Stream(opened, String::new())
}

fn messages(batch: &Value) -> Vec<&str> {
    batch["entries"].as_array().unwrap().iter().map(|e| e["message"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn only_who_tends_the_server_reads_its_log_and_only_while_they_may() {
    let l = logged(100, true).await;
    assert_eq!(open(&l.server, None, None).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(open(&l.server, Some("kid@example.com"), None).await.status(), StatusCode::FORBIDDEN);
    let plugins = reqwest::get(format!("{}/api/v1/log", l.server.plugins)).await.unwrap();
    assert_eq!(plugins.status(), StatusCode::NOT_FOUND, "no plugin reads it");

    // Another beside them: the last administrator stays one.
    assert_eq!(open(&l.server, Some("eve@example.com"), None).await.status(), StatusCode::FORBIDDEN);
    l.state.store.set_group("eve@example.com", "admin").await.unwrap().unwrap();
    l.state.store.set_group("kid@example.com", "admin").await.unwrap().unwrap();
    l.state.users.forget("kid@example.com");
    let opened = open(&l.server, Some("kid@example.com"), None).await;
    assert_eq!(opened.status(), StatusCode::OK);
    let mut reading = Stream(opened, String::new());
    reading.next().await;
    l.state.store.set_group("kid@example.com", "user").await.unwrap().unwrap();
    l.state.users.forget("kid@example.com");
    tracing::warn!("not for them any more");
    let rest = tokio::time::timeout(Duration::from_secs(10), reading.0.text()).await.expect("ended").unwrap();
    assert!(!rest.contains("not for them"), "{rest}");
}

#[tokio::test]
async fn it_comes_oldest_first_then_as_it_is_logged_and_goes_on_after_a_break() {
    let l = logged(100, false).await;
    tracing::warn!(plugin = %"books", error = %"timed out", "plugin call failed");
    tracing::info!("nothing much");
    let mut first = stream(&l.server, None).await;
    let (_, batch) = first.next().await;
    assert_eq!(batch["whole"], true);
    assert_eq!(messages(&batch), ["plugin call failed", "nothing much"]);
    let failed = &batch["entries"][0];
    assert_eq!((&failed["level"], &failed["plugin"], &failed["news"]), (&json!("warn"), &json!("books"), &json!(true)));
    assert_eq!(failed["fields"], json!({ "error": "timed out" }));
    assert_eq!(batch["entries"][1]["news"], false);

    tracing::error!("one");
    tracing::info!("two");
    let (id, batch) = first.next().await;
    assert_eq!((&batch["whole"], messages(&batch)), (&json!(false), vec!["one", "two"]));
    drop(first);
    tracing::warn!("meanwhile");
    let (_, batch) = stream(&l.server, Some(&id)).await.next().await;
    assert_eq!((&batch["whole"], messages(&batch)), (&json!(false), vec!["meanwhile"]), "on from where it was");
    let (_, batch) = stream(&l.server, Some("1-3")).await.next().await;
    assert_eq!(batch["whole"], true, "another run's: whole");
}

#[tokio::test]
async fn reading_it_logs_nothing_and_it_keeps_to_its_bounds() {
    let l = logged(20, false).await;
    for i in 0..50 {
        tracing::warn!("{i}");
    }
    for _ in 0..5 {
        stream(&l.server, None).await.next().await;
    }
    let (_, batch) = stream(&l.server, None).await.next().await;
    assert_eq!(messages(&batch), (40..50).map(|i| i.to_string()).collect::<Vec<_>>());
}

#[tokio::test]
async fn what_is_done_to_plugins_and_by_them_is_news_and_no_secret_is_in_it() {
    let l = logged(1000, false).await;
    let manifest = Manifest {
        jobs: vec![ScheduledJob::every("sort", "Sort", 86400)],
        settings: vec![Setting::new("apiKey", "Key", SettingKind::Secret)],
        ..Manifest::new("sorter", "Sorter", "0")
    };
    let url = l.server.serve_plugin(Fixed(manifest), Default::default()).await;
    let said = |level: &str, message: &str| json!({ "at": "2026-01-01T00:00:00Z", "level": level, "message": message, "fields": { "token": "hunter2" } });
    let told = [said("warn", "feed http://x/?apikey=hunter2 is down"), said("info", "not told")];
    let registered = l.server.register_body(json!({ "url": url, "logged": told }), None).await;
    assert!(registered.status().is_success());
    let http = reqwest::Client::new();
    let kept = http
        .put(format!("{}/api/v1/plugins/sorter/settings", l.server.ui))
        .json(&json!({ "values": { "apiKey": "hunter2" } }));
    assert!(kept.send().await.unwrap().status().is_success());
    http.post(format!("{}/api/v1/jobs/sorter/sort/run", l.server.ui)).send().await.unwrap();

    let (_, batch) = stream(&l.server, None).await.next().await;
    let news: Vec<&Value> = batch["entries"].as_array().unwrap().iter().filter(|e| e["news"] == true).collect();
    let about = |says: &str| {
        let found = news.iter().find(|e| e["message"].as_str().unwrap().starts_with(says));
        found.unwrap_or_else(|| panic!("no {says:?} in {batch:#}"))
    };
    assert_eq!(about("plugin registered")["plugin"], "sorter");
    assert_eq!(about("scheduled job started")["plugin"], "sorter");
    assert_eq!(about("scheduled job failed")["fields"]["job"], "sort");
    assert_eq!(about("audit")["fields"]["action"], "plugin.settings");
    let down = about("feed http://x/?apikey=[REDACTED] is down");
    assert_eq!((&down["plugin"], &down["at"]), (&json!("sorter"), &json!("2026-01-01T00:00:00Z")));
    assert!(!batch.to_string().contains("not told"));
    assert!(!batch.to_string().contains("hunter2"), "{batch:#}");
}

#[tokio::test]
async fn it_ends_as_the_server_stops() {
    let l = logged(10, false).await;
    let mut reading = stream(&l.server, None).await;
    reading.next().await;
    l.state.events.close();
    tokio::time::timeout(Duration::from_secs(5), reading.0.text()).await.expect("ended").unwrap();
}
