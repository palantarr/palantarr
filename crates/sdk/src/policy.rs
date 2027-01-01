//! What the [`service::POLICY`] service is asked and answers: which items a
//! user may see.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Who a policy is asked about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PolicyUser {
    pub id: String,
    /// Their group now.
    pub group: String,
}

/// Who an item suits, whatever its media type: what the policies are told,
/// and what the app shows. The server passes it on unread.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ContentRating {
    /// The youngest age it suits, in whole years: the plugin's mapping of its
    /// source's rating, documented by the plugin. None: not mapped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_age: Option<u32>,
    /// The rating to show, as its source gives it (e.g. a board's code).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ContentRating {
    /// A rating from what a source gave: None if it gave neither.
    pub fn of(label: Option<String>, min_age: Option<u32>) -> Option<ContentRating> {
        (label.is_some() || min_age.is_some()).then_some(ContentRating { min_age, label })
    }
}

/// One item a policy is asked about: who has it, what it is, its rating, and
/// its plugin-declared fields (for field-based content limits).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PolicyItem {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<ContentRating>,
    /// Plugin-declared item fields (`genre`, `tag`, `streaming_service`, etc.),
    /// forwarded so policy plugins can enforce general content limits.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, Value>,
}

impl PolicyItem {
    /// The youngest age the item suits, if its plugin mapped one.
    pub fn min_age(&self) -> Option<u32> {
        self.content_rating.as_ref().and_then(|r| r.min_age)
    }
}

/// `POST /v1/policy`: may this user see these items?
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PolicyQuery {
    pub user: PolicyUser,
    pub items: Vec<PolicyItem>,
}

/// A policy's answer: one verdict per item asked about, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PolicyAnswer {
    pub allowed: Vec<bool>,
}
