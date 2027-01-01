//! The connections against fake model servers: the OpenAI-compatible and
//! Anthropic request shapes, the key sent the way each expects, a JSON
//! answer pulled out of the reply, and a task falling back to the next
//! connection when one fails.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{Arc, Mutex};

use axum::{Json, Router, http::HeaderMap, routing::post};
use palantarr_plugin_llm::connection::{self, Connection, Kind, LlmRequest};
use palantarr_sdk::http;
use serde_json::{Value, json};

async fn spawn(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

type Seen = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

/// An OpenAI-compatible server answering `reply`, recording what it's sent.
async fn openai(reply: &'static str, seen: Seen) -> String {
    spawn(Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = seen.clone();
            async move {
                seen.lock().unwrap().push((headers, body));
                Json(json!({ "choices": [{ "message": { "role": "assistant", "content": reply } }] }))
            }
        }),
    ))
    .await
        + "/v1"
}

fn conn(name: &str, kind: Kind, base_url: &str, tasks: &str) -> Connection {
    Connection {
        name: name.into(),
        kind,
        base_url: base_url.into(),
        api_key: "sk-test".into(),
        model: "test-model".into(),
        tasks: tasks.into(),
        enabled: true,
        daily_tokens: None,
    }
}

#[tokio::test]
async fn an_openai_compatible_connection_answers_json() {
    let seen: Seen = Default::default();
    let base = openai("Here you go:\n```json\n{\"queries\": [{\"title\": \"Arrival\"}]}\n```", seen.clone()).await;
    let ask = LlmRequest {
        task: "search".into(),
        system: Some("be brief".into()),
        prompt: "aliens and language".into(),
        json: true,
        max_tokens: None,
    };
    let a =
        connection::ask(&http::Client::new(), &[conn("local", Kind::Openai, &base, "")], &ask, &connection::Unlimited)
            .await
            .unwrap();
    assert_eq!(a.json, Some(json!({"queries": [{"title": "Arrival"}]})));
    assert_eq!((a.connection.as_str(), a.model.as_str()), ("local", "test-model"));
    let (headers, body) = seen.lock().unwrap()[0].clone();
    assert_eq!(headers["authorization"], "Bearer sk-test");
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["messages"][0], json!({"role": "system", "content": "be brief"}));
    assert_eq!(body["messages"][1]["content"], "aliens and language");
    assert_eq!(body["response_format"], json!({"type": "json_object"}));
}

#[tokio::test]
async fn an_anthropic_connection_sends_its_key_and_version() {
    let seen: Seen = Default::default();
    let record = seen.clone();
    let base = spawn(Router::new().route(
        "/v1/messages",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = record.clone();
            async move {
                seen.lock().unwrap().push((headers, body));
                Json(json!({ "content": [{ "type": "text", "text": "OK" }] }))
            }
        }),
    ))
    .await;
    let ask = LlmRequest {
        task: "chat".into(),
        system: Some("sys".into()),
        prompt: "hi".into(),
        json: false,
        max_tokens: Some(5),
    };
    let a = connection::ask(
        &http::Client::new(),
        &[conn("claude", Kind::Anthropic, &base, "")],
        &ask,
        &connection::Unlimited,
    )
    .await
    .unwrap();
    assert_eq!((a.text.as_str(), a.json.is_none()), ("OK", true));
    let (headers, body) = seen.lock().unwrap()[0].clone();
    assert_eq!(headers["x-api-key"], "sk-test");
    assert_eq!(headers["anthropic-version"], "2023-06-01");
    assert_eq!((body["system"].clone(), body["max_tokens"].clone()), (json!("sys"), json!(5)));
}

#[tokio::test]
async fn a_task_falls_back_and_skips_connections_that_dont_serve_it() {
    let failing =
        spawn(Router::new().route(
            "/v1/chat/completions",
            post(|| async { (axum::http::StatusCode::SERVICE_UNAVAILABLE, "overloaded") }),
        ))
        .await
            + "/v1";
    let seen: Seen = Default::default();
    let working = openai("{\"ok\": true}", seen.clone()).await;
    let elsewhere: Seen = Default::default();
    let renamer = openai("{\"wrong\": true}", elsewhere.clone()).await;
    let connections = [
        conn("renamer", Kind::Openai, &renamer, "rename"),
        conn("down", Kind::Openai, &failing, "search"),
        conn("up", Kind::Openai, &working, "*"),
    ];
    let ask = LlmRequest { task: "search".into(), system: None, prompt: "x".into(), json: true, max_tokens: None };
    let a = connection::ask(&http::Client::new(), &connections, &ask, &connection::Unlimited).await.unwrap();
    assert_eq!((a.connection.as_str(), a.json.clone()), ("up", Some(json!({"ok": true}))));
    assert!(elsewhere.lock().unwrap().is_empty(), "the rename-only connection was asked");

    // Every connection failing: each failure is named.
    let err =
        connection::ask(&http::Client::new(), &connections[1..2], &ask, &connection::Unlimited).await.unwrap_err();
    assert!(err.contains("down: HTTP 503"), "{err}");
    let none = LlmRequest { task: "digest".into(), ..ask };
    assert_eq!(
        connection::ask(&http::Client::new(), &connections[..1], &none, &connection::Unlimited).await.unwrap_err(),
        "no connection serves the task digest"
    );
}
