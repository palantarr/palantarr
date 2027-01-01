#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! What the server doesn't answer is said, never taken for none: the
//! fake server here answers neither the datasets nor the plugins' reports.

use palantarr_plugin_reports::{Reports, engine};
use palantarr_sdk::{
    http::Method::{Get, Post},
    testing::FakeServer,
};
use serde_json::{Value, json};

#[tokio::test]
async fn the_list_says_what_the_server_didnt_answer() {
    let server = FakeServer::start().await;
    let reports = server.serve(Reports).await;
    let r = reports.call(Get, "/v1/app/reports", Some("own_settings"), None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let got: Value = r.json().unwrap();
    assert!(!got["templates"].as_array().unwrap().is_empty(), "{got}");
    let failed: Vec<&str> = got["failures"].as_array().unwrap().iter().map(|f| f["error"].as_str().unwrap()).collect();
    assert_eq!(failed.len(), 2, "{got}");
    assert!(failed[0].starts_with("datasets: ") && failed[1].starts_with("plugin reports: "), "{failed:?}");
}

#[tokio::test]
async fn a_name_isnt_saved_while_the_plugins_reports_cant_be_read() {
    let server = FakeServer::start().await;
    let reports = server.serve(Reports).await;
    let mut spec = serde_json::to_value(&engine::templates()[0]).unwrap();
    spec["name"] = json!("Mine");
    let r = reports.call(Post, "/v1/app/save", Some("own_settings"), Some(&json!({ "spec": spec }))).await;
    assert_ne!(r.status(), 200, "saved without checking the plugins' names: {}", r.text());
    assert!(r.text().contains("plugin reports"), "{}", r.text());
}
