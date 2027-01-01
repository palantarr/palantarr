//! `llm`: a prompt to a language model, and its answer.

use serde::{Deserialize, Serialize};

/// The capability a model answers by: [`LlmRequest`], [`LlmAnswer`].
pub const LLM: &str = "llm";

/// `llm`: a question for a language model, routed by its `task`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LlmRequest {
    /// What it's for (`identify`, `digest`, `report`): the assistant's
    /// connections serve tasks by this name.
    pub task: String,
    /// The instructions, apart from the prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub prompt: String,
    /// Answer with a JSON object (in [`LlmAnswer::json`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
}

impl LlmRequest {
    /// It, as a call of `llm` through the broker.
    pub fn brokered(&self) -> crate::BrokerRequest {
        crate::BrokerRequest::new(LLM).payload(serde_json::to_value(self).unwrap_or_default())
    }
}

/// The answer to `llm`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LlmAnswer {
    #[serde(default)]
    pub text: String,
    /// The JSON object in `text`, when one was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<serde_json::Value>,
    /// Which of the assistant's connections answered.
    #[serde(default)]
    pub connection: String,
    #[serde(default)]
    pub model: String,
    /// Tokens used, as the model's provider reported them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
}

impl LlmAnswer {
    /// The first answer of a brokered `llm` call; else why there's none:
    /// the failures, or no assistant.
    pub fn first(resp: crate::BrokerResponse) -> Result<Self, String> {
        let Some(answer) = resp.answers.into_iter().next() else {
            return Err(match resp.failures.is_empty() {
                true => "no assistant is installed".into(),
                false => {
                    resp.failures.iter().map(|f| format!("{}: {}", f.plugin, f.error)).collect::<Vec<_>>().join("; ")
                }
            });
        };
        serde_json::from_value(answer.payload)
            .map_err(|e| format!("{} answered {LLM} with something else: {e}", answer.plugin))
    }
}
