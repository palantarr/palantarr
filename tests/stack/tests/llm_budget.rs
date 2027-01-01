//! The assistant's budgets through a real server (a test file of its own:
//! its connections come from the environment). A connection past its day's
//! tokens is skipped for the next one; a user past their day's questions is
//! refused.

use async_trait::async_trait;
use axum::{Json, Router, routing::post};
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{
    Item, Manifest, MediaType, OfferedCapability, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

/// Finds nothing: the budget is what's tested.
struct Empty;

#[async_trait]
impl Plugin for Empty {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "empty".into(),
            name: "Empty".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::SEARCH)],
            ..Default::default()
        }
    }
    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(Vec::<Item>::new().into_iter().map(|item| SearchResult { item, in_library: false }).collect())
    }
}

#[tokio::test]
async fn a_spent_connection_is_skipped_and_a_user_is_held_to_their_day() {
    // Every answer costs 10,000 tokens.
    let model = palantarr_stack_tests::spawn(Router::new().route(
        "/v1/chat/completions",
        post(|Json(_): Json<Value>| async {
            Json(json!({
                "choices": [{ "message": { "role": "assistant", "content": r#"{"queries": [{"title": "X"}]}"# } }],
                "usage": { "total_tokens": 10_000 },
            }))
        }),
    ))
    .await;
    // SAFETY: set before the server (the only reader) starts; this test file
    // is its own process.
    unsafe {
        std::env::set_var(
            "PALANTARR_LLM_CONNECTIONS",
            json!([
                { "name": "capped", "kind": "openai", "baseUrl": format!("{model}/v1"), "model": "m", "dailyTokens": 15_000 },
                { "name": "spare", "kind": "openai", "baseUrl": format!("{model}/v1"), "model": "m" },
            ])
            .to_string(),
        );
        std::env::set_var("PALANTARR_LLM_USER_DAILY_ASKS", "3");
    }
    let server = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(palantarr_plugin_llm::Llm::default()).await;
        s
    };
    server.register(Empty, None).await;
    let user = "bo@example.com";
    for who in ["ada@example.com", user] {
        reqwest::Client::new()
            .get(format!("{}/api/v1/me", server.ui))
            .header("X-Auth-Request-Email", who)
            .send()
            .await
            .unwrap();
    }
    let ask = || async {
        let r = reqwest::Client::new()
            .post(format!("{}/api/v1/plugins/llm/app/ask", server.ui))
            .header("X-Auth-Request-Email", user)
            .json(&json!({"question": "anything"}))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
    };
    let first = eventually(&ask, |a| a.0 != 404 && a.0 != 502).await;
    // 10,000 of 15,000 tokens, then 20,000 (what an ask may cost fit when it
    // was asked), then spent.
    assert_eq!(first.1["connection"], "capped", "{}", first.1);
    assert_eq!(ask().await.1["connection"], "capped");
    assert_eq!(ask().await.1["connection"], "spare");
    // Three questions a day.
    let (status, refused) = ask().await;
    assert_eq!(status, 403, "{refused}");
    assert!(refused["error"].as_str().unwrap_or("").contains("3 times today"), "{refused}");
}
