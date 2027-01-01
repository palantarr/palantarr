//! The notifications plugin through a real server: a problem a user reports
//! reaches the admins' channels. (A test file of its own: the channels come
//! from the environment.)

use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::post};
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{
    EmitEvent, Manifest,
    events::{PROBLEM_REPORTED, ProblemUpdated},
    runtime::Plugin,
};
use palantarr_stack_tests::Server;
use serde_json::{Value, json};

/// A plugin taking problem reports, as Requests does.
struct Reporter;

#[async_trait::async_trait]
impl Plugin for Reporter {
    fn manifest(&self) -> Manifest {
        Manifest { id: "reporter".into(), name: "Reporter".into(), version: "0".into(), ..Default::default() }
    }
}

#[tokio::test]
async fn a_reported_problem_reaches_the_admins_channels() {
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let kept = heard.clone();
    let hook = palantarr_stack_tests::spawn(Router::new().route(
        "/hook",
        post(move |Json(body): Json<Value>| async move {
            kept.lock().unwrap().push(body);
        }),
    ))
    .await;
    // SAFETY: set before the plugin (its only reader) starts; this test
    // file is its own process.
    unsafe {
        std::env::set_var(
            palantarr_sdk::env_name("notifications", "channels"),
            json!([{ "name": "admins", "kind": "webhook", "url": format!("{hook}/hook"), "events": "problem.*" }])
                .to_string(),
        );
    }
    let s = Server::start(None, false).await;
    s.run(palantarr_plugin_notifications::Notifications::default()).await;
    let reporter = s.serve(Reporter).await;
    let report = ProblemUpdated {
        id: "p1".into(),
        owner: "bo".into(),
        plugin: "films".into(),
        title: "Arrival".into(),
        kind: "audio".into(),
        status: "open".into(),
        ..Default::default()
    };
    reporter.emit_event(&EmitEvent::of(PROBLEM_REPORTED, "movie", "99", &report)).await.unwrap();
    eventually(|| async { heard.lock().unwrap().len() }, |n| *n > 0).await;
    let heard = heard.lock().unwrap();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0]["title"], "Problem reported: Arrival", "{}", heard[0]);
}
