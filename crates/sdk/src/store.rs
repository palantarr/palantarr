//! On the plugin port, `/api/v1/store/{scope}/{collection}[/{key}]`: `plugin`
//! for the plugin's own data (its key alone), `user` for what it keeps for
//! the user it was called for (its key and their grant), `users/{user}` for
//! what it keeps for that user, from anywhere (its key alone): a job, an
//! event, a call for someone else; written only for a user it already keeps
//! something for (it starts to in a call for them, under `user`).
//! `GET /api/v1/store/users?collection=`
//! names the users it keeps something for there ([`StoreUsers`]). `POST` on a
//! collection is a query ([`DocQuery`]). A write may send
//! `If-Match: "<version>"` (only if the document is at that version) or
//! `If-None-Match: *` (only if there is none), and gets 409 otherwise.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest document a plugin may keep, by its JSON as written: a
/// larger write is refused (413).
pub const DOC_MAX_BYTES: usize = 1024 * 1024;

/// A document a plugin keeps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoredDoc<T = Value> {
    pub key: String,
    pub value: T,
    /// 1 when new, one more on each write.
    pub version: i64,
    pub updated_at: DateTime<Utc>,
}

/// A page of a collection, in key order. `next`: pass it as `after` for the
/// next page; absent on the last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocPage<T = Value> {
    pub items: Vec<StoredDoc<T>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

/// The answer to a write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Written {
    pub key: String,
    pub version: i64,
}

/// The answer to a write that expected another version (HTTP 409).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoreConflict {
    pub error: String,
    /// The version there now; absent: no document.
    #[serde(default)]
    pub current: Option<i64>,
}

/// The users a plugin keeps something for in a collection
/// (`GET /api/v1/store/users?collection=`), by id, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoreUsers {
    pub users: Vec<String>,
}

/// Every page `page` reads, from the first (`after` none) until one has no
/// `next`: a store's `list_all`, in either runtime.
#[cfg(any(feature = "plugin", feature = "wasm"))]
pub(crate) async fn read_all<T, E, Fut>(mut page: impl FnMut(Option<String>) -> Fut) -> Result<Vec<StoredDoc<T>>, E>
where
    Fut: std::future::Future<Output = Result<DocPage<T>, E>>,
{
    let mut out = vec![];
    let mut after = None;
    loop {
        let p = page(after).await?;
        out.extend(p.items);
        match p.next {
            Some(next) => after = Some(next),
            None => return Ok(out),
        }
    }
}
