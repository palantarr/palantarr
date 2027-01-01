//! Fake *arrs for plugins' tests.

use palantarr_sdk::testing::{Answer, Upstream};
use serde_json::{Value, json};

/// Holds a plugin's corpus (`cases`, a JSON list): what `mapped` makes of
/// each case is its `expect`, named by its `case`.
pub fn hold_cases<T: serde::Serialize>(cases: &str, mapped: impl Fn(&Value) -> T) {
    let cases: Vec<Value> = serde_json::from_str(cases).expect("the corpus is a JSON list");
    assert!(!cases.is_empty(), "the corpus has cases");
    for c in cases {
        let got = serde_json::to_value(mapped(&c)).expect("what's mapped is JSON");
        assert_eq!(got, c["expect"], "{}", c["case"]);
    }
}

/// An *arr answering a GET under one of `routes` (a path prefix, the first
/// that matches) with its JSON, and 404 else.
pub async fn answering(routes: Vec<(&'static str, Value)>) -> String {
    let up = Upstream::start(move |asked| match routes.iter().find(|(path, _)| asked.is("GET", path)) {
        Some((_, v)) => Answer::json(v),
        None => Answer::json(json!({})).with_status(404),
    })
    .await;
    up.url().to_owned()
}

/// An *arr answering a GET of exactly a path in `routes` with its JSON, a
/// POST with `posted`, and 404 else.
pub async fn answering_posts(routes: Vec<(&'static str, Value)>, posted: u16) -> Upstream {
    Upstream::start(move |asked| {
        if asked.method == "POST" {
            return Answer::json(json!({})).with_status(posted);
        }
        match routes.iter().find(|(path, _)| asked.method == "GET" && asked.path == *path) {
            Some((_, v)) => Answer::json(v),
            None => Answer::json(json!({})).with_status(404),
        }
    })
    .await
}

/// An *arr whose library under `path` (`/api/v3/movie`) is `library`: it
/// answers a GET of it with that, a DELETE under it and a POST of a command,
/// and 404 else.
pub async fn holding(path: &'static str, library: Value) -> Upstream {
    Upstream::start(move |asked| {
        if asked.is("GET", path) {
            Answer::json(&library)
        } else if asked.is("DELETE", &format!("{path}/")) {
            Answer::status(200)
        } else if asked.method == "POST" && asked.path.ends_with("/command") {
            Answer::json(json!({})).with_status(201)
        } else {
            Answer::status(404)
        }
    })
    .await
}
