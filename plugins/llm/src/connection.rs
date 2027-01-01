//! Connections to language models, and routing a task across them.
//!
//! A connection is an OpenAI-compatible chat endpoint (OpenAI, and anything
//! speaking its API: Ollama, llama.cpp, vLLM, LM Studio, OpenRouter) or
//! Anthropic's Messages API. A task goes to the connections that serve it,
//! in the order they're listed, falling back to the next when one fails.

use std::time::Duration;

use palantarr_sdk::{Setting, SettingKind, http};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Which API a connection speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// `POST {base}/chat/completions`.
    Openai,
    /// `POST {base}/v1/messages`.
    Anthropic,
}

/// One configured connection (an entry of the `connections` setting).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub name: String,
    pub kind: Kind,
    /// Defaults to the provider's own API.
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model: String,
    /// The tasks it serves, comma-separated; empty or `*` for all.
    #[serde(default)]
    pub tasks: String,
    #[serde(default)]
    pub enabled: bool,
    /// Tokens it may use a day (UTC); past them, tasks skip it. None: no cap.
    #[serde(default, deserialize_with = "whole_number")]
    pub daily_tokens: Option<u64>,
}

/// A whole number, from a setting that may give it as a float (`1000.0`);
/// none for nothing, zero or less.
fn whole_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    Ok(v.and_then(|v| v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 1.0).map(|f| f as u64))).filter(|n| *n > 0))
}

impl Connection {
    /// A connection from a setting entry, its declared defaults applied as
    /// they are to the setting's own, or why it isn't one.
    pub fn from_value(v: &Value) -> Result<Connection, String> {
        let entry = setting().accept_entry(v).ok_or("not a connection: each needs a name and a model")?;
        let c: Connection = serde_json::from_value(entry).map_err(|e| format!("not a connection: {e}"))?;
        if c.model.trim().is_empty() {
            return Err(format!("{}: needs a model", c.name));
        }
        Ok(c)
    }

    pub fn serves(&self, task: &str) -> bool {
        let tasks = self.tasks.trim();
        tasks.is_empty() || tasks.split(',').map(str::trim).any(|t| t == "*" || t == task)
    }

    fn base(&self) -> String {
        let base = self.base_url.trim().trim_end_matches('/');
        match (base.is_empty(), self.kind) {
            (false, _) => base.to_owned(),
            (true, Kind::Openai) => "https://api.openai.com/v1".into(),
            (true, Kind::Anthropic) => "https://api.anthropic.com".into(),
        }
    }
}

/// The `connections` setting: one entry a [`Connection`].
pub fn setting() -> Setting {
    Setting::new("connections", "Connections", SettingKind::List)
        .describe("Language models, in the order tasks try them; a task falls back to the next on failure.")
        .fields(vec![
            Setting::new("name", "Name", SettingKind::Text).required(),
            Setting::new("kind", "API", SettingKind::Text)
                .options([("openai", "OpenAI"), ("anthropic", "Anthropic")])
                .default_value("openai")
                .describe("Ollama, llama.cpp, vLLM, LM Studio and OpenRouter speak OpenAI's"),
            Setting::new("baseUrl", "Base URL", SettingKind::Url)
                .describe("e.g. http://ollama:11434/v1; empty for the provider's own API"),
            Setting::new("apiKey", "API key", SettingKind::Secret),
            Setting::new("model", "Model", SettingKind::Text).required(),
            Setting::new("tasks", "Tasks", SettingKind::Text)
                .describe("The tasks it serves, comma-separated (search, …); empty for all"),
            Setting::new("enabled", "Enabled", SettingKind::Bool).default_value(true),
            Setting::new("dailyTokens", "Tokens a day", SettingKind::Number).describe(
                "At most this many tokens a day (UTC); past it, tasks use the next connection. Empty: no cap",
            ),
        ])
        .testable()
        .required_group(crate::MODEL)
}

pub use palantarr_sdk::{LlmAnswer, LlmRequest};

/// The tokens a reply says it used: OpenAI's `usage.total_tokens`, or
/// Anthropic's input and output tokens.
pub fn tokens_used(kind: Kind, reply: &Value) -> Option<u64> {
    let usage = &reply["usage"];
    match kind {
        Kind::Openai => usage["total_tokens"].as_u64(),
        Kind::Anthropic => match (usage["input_tokens"].as_u64(), usage["output_tokens"].as_u64()) {
            (None, None) => None,
            (i, o) => Some(i.unwrap_or(0) + o.unwrap_or(0)),
        },
    }
}

/// The most tokens an answer may have.
fn max_tokens(ask: &LlmRequest) -> u32 {
    ask.max_tokens.unwrap_or(800)
}

/// The most tokens asking may cost: its answer's most, and a token for each
/// byte of the question (a token is at least one).
pub fn most_tokens(ask: &LlmRequest) -> u64 {
    let asked = ask.system.as_ref().map_or(0, String::len) + ask.prompt.len();
    u64::from(max_tokens(ask)) + asked as u64
}

/// What connections may spend: held before one is asked, settled after.
#[async_trait::async_trait]
pub trait Budget: Send + Sync {
    /// Holds up to `most` tokens for asking `c`: what it held, or why `c`
    /// can't be asked.
    async fn hold(&self, c: &Connection, most: u64) -> Result<u64, String>;
    /// Gives back what was `held` for `c`, counting the `used` instead.
    async fn settle(&self, c: &Connection, held: u64, used: u64);
}

/// No budget: nothing held or counted.
pub struct Unlimited;

#[async_trait::async_trait]
impl Budget for Unlimited {
    async fn hold(&self, _: &Connection, _: u64) -> Result<u64, String> {
        Ok(0)
    }
    async fn settle(&self, _: &Connection, _: u64, _: u64) {}
}

/// Asks one connection.
pub async fn ask_one(client: &http::Client, c: &Connection, ask: &LlmRequest) -> Result<LlmAnswer, String> {
    let max_tokens = max_tokens(ask);
    let (url, body, headers) = match c.kind {
        Kind::Openai => {
            let mut messages = vec![];
            if let Some(system) = &ask.system {
                messages.push(json!({ "role": "system", "content": system }));
            }
            messages.push(json!({ "role": "user", "content": ask.prompt }));
            let mut body =
                json!({ "model": c.model, "messages": messages, "max_tokens": max_tokens, "temperature": 0.2 });
            if ask.json {
                body["response_format"] = json!({ "type": "json_object" });
            }
            let headers = if c.api_key.is_empty() {
                vec![]
            } else {
                vec![("authorization".to_owned(), format!("Bearer {}", c.api_key))]
            };
            (format!("{}/chat/completions", c.base()), body, headers)
        }
        Kind::Anthropic => {
            let mut body = json!({ "model": c.model, "max_tokens": max_tokens, "messages": [{ "role": "user", "content": ask.prompt }] });
            if let Some(system) = &ask.system {
                body["system"] = json!(system);
            }
            let headers = vec![
                ("x-api-key".to_owned(), c.api_key.clone()),
                ("anthropic-version".to_owned(), "2023-06-01".to_owned()),
            ];
            (format!("{}/v1/messages", c.base()), body, headers)
        }
    };
    let mut req = client.post(url).timeout(Duration::from_secs(60));
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let res = req.json(&body).map_err(|e| e.to_string())?.send().await.map_err(|e| format!("{}: {e}", c.name))?;
    if !res.is_success() {
        // The provider's error text, without anything of ours (the key is a header).
        let detail: String = res.text().chars().take(200).collect();
        return Err(format!("{}: HTTP {}: {detail}", c.name, res.status()));
    }
    let reply: Value = serde_json::from_slice(res.bytes()).map_err(|e| format!("{}: not JSON: {e}", c.name))?;
    let text = match c.kind {
        Kind::Openai => reply["choices"][0]["message"]["content"].as_str(),
        Kind::Anthropic => reply["content"][0]["text"].as_str(),
    }
    .ok_or_else(|| format!("{}: no text in the reply", c.name))?
    .to_owned();
    let json = if ask.json {
        Some(json_in(&text).ok_or_else(|| format!("{}: the reply wasn't a JSON object", c.name))?)
    } else {
        None
    };
    Ok(LlmAnswer {
        text,
        json,
        connection: c.name.clone(),
        model: c.model.clone(),
        tokens: tokens_used(c.kind, &reply),
    })
}

/// Asks the connections that serve the task, in order, until one answers,
/// each only once `budget` holds what it may cost, settled to what it
/// used (none when it failed; what was held when it didn't say). Err lists
/// every failure.
pub async fn ask(
    client: &http::Client,
    connections: &[Connection],
    ask: &LlmRequest,
    budget: &dyn Budget,
) -> Result<LlmAnswer, String> {
    let serving: Vec<&Connection> = connections.iter().filter(|c| c.enabled && c.serves(&ask.task)).collect();
    if serving.is_empty() {
        return Err(format!("no connection serves the task {}", ask.task));
    }
    let most = most_tokens(ask);
    let mut failures = vec![];
    for c in serving {
        let held = match budget.hold(c, most).await {
            Ok(held) => held,
            Err(e) => {
                failures.push(format!("{}: {e}", c.name));
                continue;
            }
        };
        let answer = ask_one(client, c, ask).await;
        let used = answer.as_ref().map_or(0, |a| a.tokens.unwrap_or(held));
        budget.settle(c, held, used).await;
        match answer {
            Ok(a) => return Ok(a),
            Err(e) => failures.push(e),
        }
    }
    Err(failures.join("; "))
}

/// The JSON object in a model's text: all of it, or the outermost `{…}`
/// (models wrap it in prose or code fences).
pub fn json_in(text: &str) -> Option<Value> {
    if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(text.trim()) {
        return Some(v);
    }
    let (start, end) = (text.find('{')?, text.rfind('}')?);
    match serde_json::from_str::<Value>(text.get(start..=end)?) {
        Ok(v @ Value::Object(_)) => Some(v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(name: &str, tasks: &str) -> Connection {
        Connection {
            name: name.into(),
            kind: Kind::Openai,
            base_url: String::new(),
            api_key: String::new(),
            model: "m".into(),
            tasks: tasks.into(),
            enabled: true,
            daily_tokens: None,
        }
    }

    #[test]
    fn a_connection_serves_its_tasks_or_all() {
        assert!(conn("a", "").serves("search"));
        assert!(conn("a", "*").serves("rename"));
        assert!(conn("a", "search, rename").serves("rename"));
        assert!(!conn("a", "rename").serves("search"));
    }

    #[test]
    fn tokens_are_read_from_either_api() {
        assert_eq!(tokens_used(Kind::Openai, &json!({"usage": {"total_tokens": 42}})), Some(42));
        assert_eq!(
            tokens_used(Kind::Anthropic, &json!({"usage": {"input_tokens": 30, "output_tokens": 12}})),
            Some(42)
        );
        assert_eq!(tokens_used(Kind::Openai, &json!({})), None);
    }

    #[test]
    fn json_is_found_in_prose_and_fences() {
        assert_eq!(json_in(r#"{"a":1}"#), Some(json!({"a": 1})));
        assert_eq!(json_in("Sure!\n```json\n{\"a\": [1]}\n```"), Some(json!({"a": [1]})));
        assert_eq!(json_in("no json here"), None);
        assert_eq!(json_in("[1, 2]"), None);
    }

    #[test]
    fn entries_need_a_model_and_default_their_base() {
        let c = Connection::from_value(
            &json!({"name": "local", "kind": "openai", "baseUrl": "http://ollama:11434/v1/", "model": "llama3"}),
        )
        .unwrap();
        assert_eq!(c.base(), "http://ollama:11434/v1");
        assert!(c.enabled);
        let a = Connection::from_value(&json!({"name": "claude", "kind": "anthropic", "model": "claude-sonnet-5-5"}))
            .unwrap();
        assert_eq!(a.base(), "https://api.anthropic.com");
        assert!(Connection::from_value(&json!({"name": "x", "kind": "openai", "model": " "})).is_err());
    }

    #[test]
    fn an_entry_takes_its_declared_defaults() {
        let c = Connection::from_value(&json!({"name": "local", "model": "llama3"})).unwrap();
        assert_eq!((c.kind, c.enabled), (Kind::Openai, true));
        let blank = Connection::from_value(&json!({"name": "local", "kind": "", "model": "llama3"})).unwrap();
        assert_eq!(blank.kind, Kind::Openai);
        assert!(Connection::from_value(&json!({"model": "llama3"})).is_err(), "a name is needed");
    }
}
