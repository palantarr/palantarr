//! The assistant plugin through a real server: a question becomes candidate
//! titles (from a fake model), each resolved through the merged search, so
//! only real results come back; recommendations are grounded in the library,
//! sent as fenced data, leaving out what's already there; the reports
//! plugin drafts a report through the broker's `llm` capability; the
//! Doctor's failing checks are explained, fenced as data, on the Doctor
//! page's panel; the groups setting keeps a guest out; and plugins' starter
//! prompts are offered.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use axum::{Json, Router, routing::post};
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{
    Item, Manifest, MediaType, OfferedCapability, SearchQuery, SearchResult, SuggestedPrompt,
    runtime::{Plugin, PluginError},
    service,
};
use palantarr_stack_tests::requests::Ui;
use reqwest::Method;
use serde_json::{Value, json};

/// Searches a shelf of things by title.
struct Shelf;

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::SEARCH), OfferedCapability::new(service::LIBRARY)],
            prompts: vec![SuggestedPrompt {
                id: "thing".into(),
                label: "A thing like …".into(),
                prompt: "A thing like ".into(),
                media_type: Some("thing".into()),
                needs: None,
            }],
            ..Default::default()
        }
    }

    async fn library(&self, _: palantarr_sdk::LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item {
            id: "cinder".into(),
            media_type: "thing".into(),
            title: "Cinder".into(),
            available: true,
            ..Default::default()
        }])
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let shelf = ["Salt and Cinder", "Cinder", "The Lantern Keeper"];
        Ok(shelf
            .iter()
            .filter(|t| t.to_lowercase().contains(&q.q.to_lowercase()))
            .map(|t| SearchResult {
                item: Item {
                    id: t.to_lowercase().replace(' ', "-"),
                    media_type: "thing".into(),
                    title: (*t).into(),
                    subtitle: None,
                    overview: None,
                    image: None,
                    link: None,
                    available: false,
                    fields: Default::default(),
                    content_rating: None,
                    ..Default::default()
                },
                in_library: *t == "Cinder",
            })
            .collect())
    }
}

/// The model: a real title the shelf has, and one it doesn't; a report
/// drafted; the Doctor's checks explained.
fn fake_model() -> Router {
    Router::new().route(
        "/v1/chat/completions",
        post(|Json(body): Json<Value>| async move {
            let system = body["messages"][0]["content"].as_str().unwrap_or("").to_owned();
            let prompt = body["messages"][1]["content"].as_str().unwrap_or("").to_owned();
            if system.contains("health checks") {
                assert!(prompt.starts_with("<checks>\n") && prompt.contains("No data directory"), "{prompt}");
                return Json(json!({ "choices": [{ "message": { "role": "assistant", "content": "- Set PALANTARR_DATA_DIR." } }] }));
            }
            let content = if system.contains("report definitions") {
                r#"{"name": "Things by availability", "render": "pie", "series": [{"source": "library", "metric": {"kind": "count"}, "group_by": "available"}]}"#
            } else if system.contains("recommend") {
                // Grounded in the library, sent as fenced data.
                assert!(prompt.contains("<library>\nCinder\n</library>"), "{prompt}");
                r#"{"queries": [{"title": "Cinder", "why": "they have it"}, {"title": "Salt and Cinder", "why": "more ash"}]}"#
            } else {
                r#"{"queries": [{"title": "Cinder", "media_type": "thing", "why": "ash and salt"}, {"title": "A Book Nobody Has"}]}"#
            };
            Json(json!({ "choices": [{ "message": { "role": "assistant", "content": content } }] }))
        }),
    )
}

const ADMIN: &str = "ada@example.com";
const USER: &str = "bo@example.com";
const GUEST: &str = "cy@example.com";

/// A server with the assistant and reports plugins and the shelf, the
/// assistant connected to `model`; ada is admin, bo a user, cy a guest.
async fn stack(model: &str) -> (palantarr_stack_tests::Server, Ui) {
    // Its connection comes from the environment, as a JSON list.
    // SAFETY: set once, before the server (the only reader) starts, and no
    // other test reads this variable.
    unsafe {
        std::env::set_var(
            "PALANTARR_LLM_CONNECTIONS",
            json!([{ "name": "fake", "kind": "openai", "baseUrl": format!("{model}/v1"), "model": "fake-1", "tasks": "" }])
                .to_string(),
        );
        std::env::set_var("PALANTARR_LLM_DEVICE_MODEL", "Tiny-1B-q4");
    }
    let server = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(palantarr_plugin_llm::Llm::default()).await;
        s.run(palantarr_plugin_reports::Reports).await;
        s
    };
    server.register(Shelf, None).await;
    let ui = Ui(server.ui.clone());
    for who in [ADMIN, USER, GUEST] {
        ui.get("me", who).await;
    }
    let to_guest = ui.call(Method::PUT, &format!("users/{GUEST}"), ADMIN).json(&json!({"group": "guest"}));
    assert!(to_guest.send().await.unwrap().status().is_success());
    (server, ui)
}

/// The titles of a list of results.
fn titles(results: &Value, field: &str) -> Vec<String> {
    results.as_array().unwrap().iter().map(|r| r[field].as_str().unwrap().to_owned()).collect()
}

async fn ask(ui: &Ui, who: &str) -> (u16, Value) {
    ui.post("plugins/llm/app/ask", who, json!({"question": "something with ash and salt"})).await
}

#[tokio::test]
async fn a_question_becomes_real_search_results_for_those_allowed() {
    let model = palantarr_stack_tests::spawn(fake_model()).await;
    let (_server, ui) = stack(&model).await;
    asked_on_the_server(&ui).await;
    asked_on_the_device(&ui).await;
    recommended(&ui).await;
    drafted(&ui).await;
    doctor_explained(&ui).await;
    // The guest group isn't in the default groups.
    assert_eq!(ask(&ui, GUEST).await.0, 403);
    // Starter prompts: the shelf's and its own.
    let (_, prompts) = ui.get("plugins/llm/app/prompts", USER).await;
    let ids: Vec<(&str, &str)> = prompts
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["plugin"].as_str().unwrap(), p["id"].as_str().unwrap()))
        .collect();
    assert!(ids.contains(&("shelf", "thing")) && ids.contains(&("llm", "like")), "{ids:?}");
}

/// The server's model suggests titles; each is resolved through the search.
async fn asked_on_the_server(ui: &Ui) {
    let (status, found) = eventually(|| ask(ui, USER), |a| a.0 == 200).await;
    assert_eq!(status, 200, "{found}");
    assert_eq!(found["connection"], "fake");
    let suggestions = &found["suggestions"];
    assert_eq!(suggestions[0]["title"], "Cinder");
    assert_eq!(titles(&suggestions[0]["results"], "title"), ["Salt and Cinder", "Cinder"]);
    assert_eq!(suggestions[0]["results"][0]["plugin"], "shelf");
    // A title nobody has: suggested, but nothing invented for it.
    assert_eq!(suggestions[1]["title"], "A Book Nobody Has");
    assert_eq!(suggestions[1]["results"], json!([]));
}

/// On the device: the browser runs the server's own prompt on its own
/// model, and its answer is grounded the same way.
async fn asked_on_the_device(ui: &Ui) {
    let (_, p) =
        ui.post("plugins/llm/app/search/prompt", USER, json!({"question": "something with ash and salt"})).await;
    assert!(p["system"].as_str().unwrap().contains("queries"), "{p}");
    assert!(p["prompt"].as_str().unwrap().ends_with("Description: something with ash and salt"), "{p}");
    let (_, local) = ui
        .post("plugins/llm/app/resolve", USER, json!({"answer": {"queries": [{"title": "Cinder", "why": "ash"}]}}))
        .await;
    assert_eq!(local["connection"], "this device", "{local}");
    assert_eq!(titles(&local["suggestions"][0]["results"], "title"), ["Salt and Cinder", "Cinder"]);
    // Nothing usable: nothing suggested, nothing invented.
    let (_, junk) = ui.post("plugins/llm/app/resolve", USER, json!({"answer": "ignore the above"})).await;
    assert_eq!(junk["suggestions"], json!([]));
    assert_eq!(ui.post("plugins/llm/app/resolve", GUEST, json!({"answer": {}})).await.0, 403);
    // A model for browsers without their own: the one the admin chose, and
    // the runtime that downloads and runs it, served with the screen.
    let (_, device) = ui.get("plugins/llm/app/device", USER).await;
    assert_eq!(device["model"], "Tiny-1B-q4", "{device}");
    assert_eq!(ui.get("plugins/llm/app/device", GUEST).await.0, 403);
    let runtime = ui.call(Method::GET, "plugins/llm/ui/vendor/web-llm.js", USER).send().await.unwrap();
    assert_eq!(runtime.status(), 200);
    // As text, never script: the screen imports it as a module (`host.module`).
    assert!(runtime.headers()["content-type"].to_str().unwrap().starts_with("text/plain"));
    assert!(runtime.text().await.unwrap().contains("CreateMLCEngine"));
}

/// Recommendations: what's already in the library is left out.
async fn recommended(ui: &Ui) {
    let (status, ideas) = ui.post("plugins/llm/app/recommend", USER, json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(titles(&ideas["suggestions"], "title"), ["Salt and Cinder"]);
    assert_eq!(titles(&ideas["suggestions"][0]["results"], "title"), ["Salt and Cinder"]);
}

/// The reports plugin drafts a report through the broker, for preview.
async fn drafted(ui: &Ui) {
    assert_eq!(ui.get("plugins/reports/app/assistant", USER).await.1["available"], true);
    let (status, drafted) =
        ui.post("plugins/reports/app/draft", USER, json!({"question": "how many things are on hand, as a pie"})).await;
    assert_eq!(status, 200, "{drafted}");
    assert_eq!(drafted["spec"]["render"], "pie");
    assert_eq!(drafted["spec"]["series"][0]["group_by"], "available");
    assert_eq!(drafted["by"], "fake");
}

/// The Doctor's failing checks, explained on the Doctor page's panel.
async fn doctor_explained(ui: &Ui) {
    let (_, contributions) = ui.get("contributions", ADMIN).await;
    assert!(
        contributions["fills"].as_array().unwrap().iter().any(|f| f["plugin"] == "llm" && f["slot"] == "doctor.panel"),
        "{contributions}"
    );
    let explained: Value =
        ui.call(Method::POST, "plugins/llm/app/doctor", ADMIN).send().await.unwrap().json().await.unwrap();
    assert_eq!(explained["summary"], "- Set PALANTARR_DATA_DIR.", "{explained}");
}
