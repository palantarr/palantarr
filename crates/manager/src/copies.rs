//! The copies of a title a manager lists, and a person choosing which of
//! them is the title's file.

use palantarr_sdk::AppRequest;
use palantarr_sdk::runtime::{self, PluginError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Config, Keeper};

/// The managers' shared Copies screen: each serves it as `copies.js`, for
/// its own screen to import (`host.module`).
pub const UI: &str = include_str!("../ui/copies.js");

/// Another copy of a title, whole ([`palantarr_sdk::file_kind::COPY`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleCopy {
    /// The file that opens it, relative to the library.
    pub path: String,
    /// The files that go with that one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
    /// Of all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// `POST copies`: the copy at `path` is title `id`'s file from now on.
#[derive(Debug, Deserialize)]
struct Chosen {
    id: String,
    path: String,
}

/// Answers `GET copies` ([`Keeper::copies`]) and `POST copies`
/// ([`Keeper::choose_copy`]), for whoever manages plugins; `None` for
/// another route.
pub async fn route<K: Keeper>(keeper: &K, request: &AppRequest) -> Option<Result<Value, PluginError>> {
    if request.path.trim_matches('/') != "copies" {
        return None;
    }
    Some(match request.method.to_ascii_uppercase().as_str() {
        "GET" => listed(keeper, request.query.get("id").map_or("", String::as_str)).await,
        "POST" => chosen(keeper, request.body.clone()).await,
        _ => return None,
    })
}

async fn listed<K: Keeper>(keeper: &K, id: &str) -> Result<Value, PluginError> {
    runtime::require("manage_plugins")?;
    Ok(json!({ "copies": keeper.copies(&Config::now(), id).await? }))
}

async fn chosen<K: Keeper>(keeper: &K, body: Option<Value>) -> Result<Value, PluginError> {
    runtime::require("manage_plugins")?;
    let asked: Chosen =
        serde_json::from_value(body.unwrap_or_default()).map_err(|e| PluginError::BadRequest(e.to_string()))?;
    let cfg = Config::now();
    if !keeper.copies(&cfg, &asked.id).await?.iter().any(|c| c.path == asked.path) {
        return Err(PluginError::BadRequest(format!("{} is no other copy of {}", asked.path, asked.id)));
    }
    keeper.choose_copy(&cfg, &asked.id, &asked.path).await?;
    Ok(json!({ "message": format!("{} is the one opened now, and scans leave it so", asked.path) }))
}
