//! `llm`: a question for a model, and its answer.

use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure, LlmAnswer, LlmRequest};
use serde_json::json;

#[test]
fn a_question_needs_a_task_and_a_prompt_and_defaults_the_rest() {
    let asked: LlmRequest = serde_json::from_value(json!({ "task": "digest", "prompt": "Sum it up." })).unwrap();
    assert_eq!(asked, LlmRequest { task: "digest".into(), prompt: "Sum it up.".into(), ..Default::default() });
    assert!(!asked.json && asked.system.is_none() && asked.max_tokens.is_none());
    assert_eq!(serde_json::to_value(&asked).unwrap(), json!({ "task": "digest", "prompt": "Sum it up." }));
    assert!(serde_json::from_value::<LlmRequest>(json!({ "prompt": "no task" })).is_err());

    let brokered = LlmRequest { json: true, max_tokens: Some(9), ..asked }.brokered();
    assert_eq!(brokered.capability, "llm");
    assert_eq!(brokered.payload, json!({ "task": "digest", "prompt": "Sum it up.", "json": true, "max_tokens": 9 }));
}

#[test]
fn an_answer_is_its_text_and_json_and_who_gave_it() {
    let full: LlmAnswer = serde_json::from_value(json!({
        "text": "{\"a\":1}", "json": { "a": 1 }, "connection": "local", "model": "m", "tokens": 42
    }))
    .unwrap();
    assert_eq!((full.json, full.connection.as_str(), full.tokens), (Some(json!({ "a": 1 })), "local", Some(42)));
    let bare: LlmAnswer = serde_json::from_value(json!({ "text": "OK" })).unwrap();
    assert_eq!(bare, LlmAnswer { text: "OK".into(), ..Default::default() });
}

#[test]
fn the_first_answer_is_read_and_none_says_why() {
    let answered =
        |payload| BrokerResponse { answers: vec![BrokerAnswer { plugin: "llm".into(), payload }], failures: vec![] };
    assert_eq!(LlmAnswer::first(answered(json!({ "text": "Hi" }))).unwrap().text, "Hi");
    let wrong = LlmAnswer::first(answered(json!("not an answer"))).unwrap_err();
    assert!(wrong.starts_with("llm answered llm with something else"), "{wrong}");
    let failed = BrokerResponse { answers: vec![], failures: vec![Failure::new("llm", "no connection")] };
    assert_eq!(LlmAnswer::first(failed).unwrap_err(), "llm: no connection");
    assert_eq!(LlmAnswer::first(BrokerResponse::default()).unwrap_err(), "no assistant is installed");
}
