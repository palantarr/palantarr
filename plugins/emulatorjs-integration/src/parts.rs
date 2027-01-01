//! Save states' bytes: files kept for the user beside the store
//! ([`palantarr_sdk::UserFile`]), each named by its state's document. The
//! screen sends one, and reads it back, a part at a time, since a call to a
//! plugin's app holds no more than a document does.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use palantarr_sdk::{
    AppRequest, UserFile,
    runtime::{PluginError, PluginStore},
};
use serde::Deserialize;
use serde_json::{Value, json};

/// The most of a file given at a time: as base64, within a document's size.
pub const PART_BYTES: u64 = 700 * 1024;

/// A part sent: which bytes of a file of `size`, as base64.
#[derive(Deserialize)]
struct Part {
    size: u64,
    at: u64,
    data: String,
}

/// `GET parts/{sha256}?size=` says how much of a file is here,
/// `GET parts/{sha256}?from=` reads a part of one, and
/// `POST parts/{sha256}` adds the next.
pub async fn call(store: &PluginStore, sha256: &str, req: &AppRequest) -> Result<Value, PluginError> {
    let number = |of: &str| match req.query.get(of) {
        None => Ok(None),
        Some(n) => n.parse::<u64>().map(Some).map_err(|_| PluginError::BadRequest(format!("{of} is a number"))),
    };
    match (req.method.as_str(), number("size")?) {
        ("GET", Some(size)) => {
            let state = store.file_state(&named(sha256, size)?).await.map_err(PluginError::upstream)?;
            Ok(json!(state))
        }
        ("GET", None) => {
            let from = number("from")?.unwrap_or(0);
            let sha256 = named(sha256, 0)?.sha256;
            let part = store.file_part(&sha256, from, PART_BYTES).await.map_err(PluginError::upstream)?;
            let part = part.ok_or_else(|| PluginError::BadRequest("its bytes aren't here".into()))?;
            Ok(json!({ "data": BASE64.encode(part) }))
        }
        ("POST", _) => add(store, sha256, req.body.clone()).await,
        _ => Err(PluginError::BadRequest(format!("unknown path: {}", req.path))),
    }
}

async fn add(store: &PluginStore, sha256: &str, body: Option<Value>) -> Result<Value, PluginError> {
    let invalid = |e: &dyn std::fmt::Display| PluginError::BadRequest(format!("invalid part: {e}"));
    let part: Part = serde_json::from_value(body.unwrap_or_default()).map_err(|e| invalid(&e))?;
    let bytes = BASE64.decode(&part.data).map_err(|e| invalid(&e))?;
    let file = named(sha256, part.size)?;
    let state = store.put_file_part(&file, part.at, &bytes).await.map_err(PluginError::upstream)?;
    state.map(|s| json!(s)).map_err(|refused| PluginError::BadRequest(refused.to_string()))
}

/// The file of `size` a path names, if it names one.
fn named(sha256: &str, size: u64) -> Result<UserFile, PluginError> {
    let file = UserFile { sha256: sha256.to_owned(), size };
    if file.is_sound() { Ok(file) } else { Err(PluginError::BadRequest("a file is named by its SHA-256".into())) }
}
