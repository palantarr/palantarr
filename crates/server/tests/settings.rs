//! A user's settings through a real server: kept per user, exported, and
//! imported into whoever sends the file.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use serde_json::{Value, json};

async fn server() -> String {
    format!("{}/api/v1", common::Server::start(None, true).await.ui)
}

fn as_user(method: reqwest::Method, url: String, email: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().request(method, url).header("X-Auth-Request-Email", email)
}

async fn settings(base: &str, email: &str) -> Value {
    as_user(reqwest::Method::GET, format!("{base}/settings"), email).send().await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn settings_are_per_user() {
    let base = server().await;
    assert_eq!(settings(&base, "ada@example.com").await, json!({}));

    let put = as_user(reqwest::Method::PUT, format!("{base}/settings"), "ada@example.com")
        .json(&json!({"start_page": "plugins"}))
        .send()
        .await
        .unwrap();
    assert_eq!(put.status(), 200);
    assert_eq!(settings(&base, "ADA@example.com").await, json!({"start_page": "plugins"}));
    assert_eq!(settings(&base, "bo@example.com").await, json!({}));

    // Only an object.
    let list = as_user(reqwest::Method::PUT, format!("{base}/settings"), "ada@example.com")
        .json(&json!([1]))
        .send()
        .await
        .unwrap();
    assert!(list.status().is_client_error());
    // Nobody signed in, nothing.
    assert_eq!(reqwest::get(format!("{base}/settings")).await.unwrap().status(), 401);
}

#[tokio::test]
async fn a_patch_changes_only_the_keys_sent() {
    let base = server().await;
    let patch =
        |body: Value| as_user(reqwest::Method::PATCH, format!("{base}/settings"), "ada@example.com").json(&body).send();
    as_user(reqwest::Method::PUT, format!("{base}/settings"), "ada@example.com")
        .json(&json!({"theme": "dark", "start_page": "plugins", "home": {"widgets": [1]}}))
        .send()
        .await
        .unwrap();

    // A key sent replaces its value whole; a null removes it; the rest stay.
    let answer = patch(json!({"home": {"layout": 2}, "start_page": null})).await.unwrap();
    assert_eq!(answer.status(), 200);
    let merged = json!({"theme": "dark", "home": {"layout": 2}});
    assert_eq!(answer.json::<Value>().await.unwrap(), merged);
    assert_eq!(settings(&base, "ada@example.com").await, merged);
    assert_eq!(settings(&base, "bo@example.com").await, json!({}));

    // Only an object.
    assert!(patch(json!([1])).await.unwrap().status().is_client_error());
}

#[tokio::test]
async fn patches_of_different_keys_sent_at_once_all_land() {
    let base = server().await;
    let sent = (0..24).map(|i| {
        as_user(reqwest::Method::PATCH, format!("{base}/settings"), "ada@example.com")
            .json(&json!({ format!("key{i}"): i }))
            .send()
    });
    for answer in futures::future::join_all(sent).await {
        assert_eq!(answer.unwrap().status(), 200);
    }
    let kept = settings(&base, "ada@example.com").await;
    let expected: serde_json::Map<String, Value> = (0..24).map(|i| (format!("key{i}"), json!(i))).collect();
    assert_eq!(kept, Value::Object(expected));
}

#[tokio::test]
async fn an_export_imports_into_whoever_sends_it() {
    let base = server().await;
    as_user(reqwest::Method::PUT, format!("{base}/settings"), "ada@example.com")
        .json(&json!({"start_page": "plugins", "kept": true}))
        .send()
        .await
        .unwrap();

    let export =
        as_user(reqwest::Method::GET, format!("{base}/settings/export"), "ada@example.com").send().await.unwrap();
    assert!(export.headers()["content-disposition"].to_str().unwrap().contains("attachment"));
    let file = export.text().await.unwrap();
    let bundle: Value = serde_json::from_str(&file).unwrap();
    assert_eq!(bundle["palantarr"]["owner"], "ada@example.com");

    // Bo already has a start page: a merge keeps it and adds the rest.
    as_user(reqwest::Method::PUT, format!("{base}/settings"), "bo@example.com")
        .json(&json!({"start_page": "calendar"}))
        .send()
        .await
        .unwrap();
    let merged: Value = as_user(reqwest::Method::POST, format!("{base}/settings/import"), "bo@example.com")
        .header("content-type", "application/json")
        .body(file.clone())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(merged, json!({"settings": 1, "replaced": false}));
    assert_eq!(settings(&base, "bo@example.com").await, json!({"start_page": "calendar", "kept": true}));

    // Replacing makes the file the whole of them.
    as_user(reqwest::Method::POST, format!("{base}/settings/import?replace=true"), "bo@example.com")
        .header("content-type", "application/json")
        .body(file)
        .send()
        .await
        .unwrap();
    assert_eq!(settings(&base, "bo@example.com").await, json!({"start_page": "plugins", "kept": true}));
    // And Ada's are unchanged.
    assert_eq!(settings(&base, "ada@example.com").await, json!({"start_page": "plugins", "kept": true}));

    let junk = as_user(reqwest::Method::POST, format!("{base}/settings/import"), "bo@example.com")
        .header("content-type", "application/json")
        .body("nope")
        .send()
        .await
        .unwrap();
    assert_eq!(junk.status(), 422);
}
