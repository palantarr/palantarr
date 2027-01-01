//! A plugin's storage, on the plugin port: JSON documents in collections,
//! in the plugin's own namespace. `plugin` scope is the plugin's own data
//! (its key alone); `user` scope is what it keeps for the user it was called
//! for (its key and their grant); `users/{user}` is what it keeps for that
//! user, reached by its key alone (jobs and events have no grant), the same
//! documents as `user` in a call for them. By id alone it writes only for a
//! user it already keeps something for: it starts keeping something for
//! one only in a call for them, so what it keeps (which the server asks of
//! it, e.g. who would hear an event) never vouches for a user who never
//! used it. Writes may require a version
//! (`If-Match: "<n>"`) or absence (`If-None-Match: *`). `POST` on a
//! collection is a query.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use palantarr_sdk::{
    DocPage, DocQuery, QueryPage, StoreBound, StoreConflict, StoreUsers, StoredDoc, Written,
    store_query::{COLLECTION_RULE, collection_ok},
};
use palantarr_store::{
    StoreError,
    plugin_data::{Conflict, Doc, Scope},
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    api::{AppState, error},
    auth::{PluginCaller, User},
};

/// The most a page holds, and what it holds when not told.
const PAGE_MAX: u32 = 500;
const PAGE_DEFAULT: u32 = 100;

/// The longest key a plugin writes.
pub(crate) const KEY_MAX: usize = 256;

/// Keys: any text up to 256 bytes, without control characters.
fn key_ok(k: &str) -> bool {
    key_within(k, KEY_MAX)
}

/// Text up to `max` bytes, without control characters.
pub(crate) fn key_within(k: &str, max: usize) -> bool {
    !k.is_empty() && k.len() <= max && !k.chars().any(char::is_control)
}

/// A request the store can't take: 400, and why.
pub(crate) struct BadRequest(pub(crate) std::borrow::Cow<'static, str>);

impl IntoResponse for BadRequest {
    fn into_response(self) -> Response {
        error(StatusCode::BAD_REQUEST, self.0)
    }
}

fn check(collection: &str, key: Option<&str>) -> Result<(), BadRequest> {
    if !collection_ok(collection) {
        return Err(BadRequest(COLLECTION_RULE.into()));
    }
    if key.is_some_and(|k| !key_ok(k)) {
        return Err(BadRequest("key: 1 to 256 bytes, no control characters".into()));
    }
    Ok(())
}

/// What the server keeps of a plugin that registered from `url`: its
/// checks, for the Doctor, and the indexes it asks for on its storage.
pub async fn remember(
    store: &palantarr_store::Store,
    m: &palantarr_sdk::Manifest,
    url: &str,
) -> palantarr_store::Result<()> {
    let manifest = serde_json::to_string(m).expect("a manifest serializes");
    store.remember_plugin(&m.id, &m.name, url, &manifest, &crate::doctor::check_keys(m)).await?;
    store.index_docs(&m.id, &m.store_indexes).await
}

/// What a failure of the store is answered with; a user with no room for
/// more is told so.
pub(crate) fn store_failed(e: impl Into<StoreError>) -> Response {
    let e = e.into();
    if let StoreError::NoRoom(why) = e {
        return error(StatusCode::INSUFFICIENT_STORAGE, why.to_string());
    }
    tracing::error!(error = %e, "storage");
    error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
}

fn sdk<T>(d: Doc<T>) -> StoredDoc<T> {
    StoredDoc { key: d.key, value: d.value, version: d.version, updated_at: d.updated_at }
}

pub(crate) fn conflict(c: Conflict) -> Response {
    let message = match c.current {
        Some(v) => format!("the document is at version {v}"),
        None => "there is no such document".into(),
    };
    (StatusCode::CONFLICT, Json(StoreConflict { error: message, current: c.current })).into_response()
}

/// The version a write requires: `If-Match: "<n>"` (or `<n>`), or
/// `If-None-Match: *` for "only if absent" (version 0).
/// A change to `key` in `collection`: both well formed, and the version it
/// expects to replace.
fn checked_change(collection: &str, key: &str, headers: &HeaderMap) -> Result<Option<i64>, BadRequest> {
    check(collection, Some(key))?;
    expected(headers)
}

pub(crate) fn expected(headers: &HeaderMap) -> Result<Option<i64>, BadRequest> {
    if headers.get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == b"*") {
        return Ok(Some(0));
    }
    match headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()) {
        None => Ok(None),
        Some(v) => v
            .trim()
            .trim_matches('"')
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(Some)
            .ok_or(BadRequest("If-Match: a version, e.g. \"3\"".into())),
    }
}

#[derive(Deserialize)]
pub struct PageQuery {
    /// Only keys starting with this.
    #[serde(default)]
    prefix: String,
    after: Option<String>,
    limit: Option<u32>,
}

async fn list(s: &AppState, scope: Scope<'_>, collection: &str, q: PageQuery) -> Response {
    if let Err(r) = check(collection, None) {
        return r.into_response();
    }
    let limit = q.limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    match s.store.docs(scope, collection, &q.prefix, q.after.as_deref(), limit).await {
        Ok(docs) => {
            let next = docs.last().filter(|_| docs.more).map(|d| d.key.clone());
            Json(DocPage { items: docs.into_iter().map(sdk).collect(), next }).into_response()
        }
        Err(e) => store_failed(e),
    }
}

async fn query(s: &AppState, scope: Scope<'_>, collection: &str, q: DocQuery) -> Response {
    if let Err(r) = check(collection, None) {
        return r.into_response();
    }
    let problems = q.problems();
    if !problems.is_empty() {
        return BadRequest(problems.join("; ").into()).into_response();
    }
    match s.store.query_docs(scope, collection, &q).await {
        Ok((docs, total)) => Json(QueryPage { items: docs.into_iter().map(sdk).collect(), total }).into_response(),
        Err(e) => store_failed(e),
    }
}

async fn read(s: &AppState, scope: Scope<'_>, collection: &str, key: &str) -> Response {
    if let Err(r) = check(collection, Some(key)) {
        return r.into_response();
    }
    match s.store.doc(scope, collection, key).await {
        Ok(Some(d)) => {
            if let Some(bound) = bound_on(s, scope, collection)
                && let Err(e) = s.store.used(scope.plugin, &bound.collection, key).await
            {
                tracing::warn!(plugin = scope.plugin, collection, error = %e, "a document's use can't be noted");
            }
            let etag = format!("\"{}\"", d.version);
            ([(header::ETAG, etag)], Json(sdk(d))).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "no such document"),
        Err(e) => store_failed(e),
    }
}

/// The bound its plugin says `collection` has: only on its own data, never on
/// what it keeps for a user.
fn bound_on(s: &AppState, scope: Scope<'_>, collection: &str) -> Option<StoreBound> {
    let plugin = s.registry.find(scope.plugin).filter(|_| scope.owner.is_empty())?;
    plugin.manifest.store_bounds.iter().find(|b| b.collection == collection).cloned()
}

/// Lets go what `value`, just written, leaves no room for. A failure keeps
/// more than was asked for: said, and tried again at a later write.
async fn keep_within(s: &AppState, scope: Scope<'_>, collection: &str, value: &Value) {
    let Some(bound) = bound_on(s, scope, collection) else { return };
    match s.store.keep_within(scope.plugin, collection, bound.most_bytes(), value.to_string().len() as u64).await {
        Ok(0) => {}
        Ok(gone) => tracing::info!(plugin = scope.plugin, collection, gone, "used longest ago, let go for room"),
        Err(e) => {
            tracing::warn!(plugin = scope.plugin, collection, error = %e, "a collection can't be kept within its bound")
        }
    }
}

/// What follows a document of `collection` changing: nothing decided from
/// it before stands, and one that goes to the server followed at once does.
fn changed(s: &AppState, scope: Scope<'_>, collection: &str) {
    s.media_cache.forget_decisions(scope.plugin);
    crate::followed::kept(s, scope.plugin, scope.owner, collection);
}

async fn write(s: &AppState, scope: Scope<'_>, collection: &str, key: &str, h: &HeaderMap, value: Value) -> Response {
    let expect = match checked_change(collection, key, h) {
        Ok(e) => e,
        Err(r) => return r.into_response(),
    };
    if let Some(refused) = crate::user_files::not_held(s, scope, collection, &value.to_string()).await {
        return refused;
    }
    match s.store.put_doc(scope, collection, key, &value, expect).await {
        Ok(Ok(version)) => {
            changed(s, scope, collection);
            keep_within(s, scope, collection, &value).await;
            ([(header::ETAG, format!("\"{version}\""))], Json(Written { key: key.to_owned(), version })).into_response()
        }
        Ok(Err(c)) => conflict(c),
        Err(e) => store_failed(e),
    }
}

async fn remove(s: &AppState, scope: Scope<'_>, collection: &str, key: &str, h: &HeaderMap) -> Response {
    let expect = match checked_change(collection, key, h) {
        Ok(e) => e,
        Err(r) => return r.into_response(),
    };
    match s.store.delete_doc(scope, collection, key, expect).await {
        Ok(Ok(true)) => {
            changed(s, scope, collection);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(Ok(false)) => error(StatusCode::NOT_FOUND, "no such document"),
        Ok(Err(c)) => conflict(c),
        Err(e) => store_failed(e),
    }
}

// The plugin's own data.

pub async fn own_list(
    p: PluginCaller,
    State(s): State<AppState>,
    Path(collection): Path<String>,
    Query(q): Query<PageQuery>,
) -> Response {
    list(&s, Scope { plugin: &p.plugin, owner: "" }, &collection, q).await
}

pub async fn own_query(
    p: PluginCaller,
    State(s): State<AppState>,
    Path(collection): Path<String>,
    Json(q): Json<DocQuery>,
) -> Response {
    query(&s, Scope { plugin: &p.plugin, owner: "" }, &collection, q).await
}

pub async fn own_get(p: PluginCaller, State(s): State<AppState>, Path((c, k)): Path<(String, String)>) -> Response {
    read(&s, Scope { plugin: &p.plugin, owner: "" }, &c, &k).await
}

pub async fn own_put(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((c, k)): Path<(String, String)>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    write(&s, Scope { plugin: &p.plugin, owner: "" }, &c, &k, &h, v).await
}

pub async fn own_delete(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((c, k)): Path<(String, String)>,
    h: HeaderMap,
) -> Response {
    remove(&s, Scope { plugin: &p.plugin, owner: "" }, &c, &k, &h).await
}

// What it keeps for the user it was called for. The grant says who; the
// plugin is the one it was handed to.

pub(crate) fn for_user(u: &User) -> Scope<'_> {
    Scope { plugin: u.via.as_deref().unwrap_or_default(), owner: &u.id }
}

pub async fn user_list(
    u: User,
    State(s): State<AppState>,
    Path(collection): Path<String>,
    Query(q): Query<PageQuery>,
) -> Response {
    list(&s, for_user(&u), &collection, q).await
}

pub async fn user_query(
    u: User,
    State(s): State<AppState>,
    Path(collection): Path<String>,
    Json(q): Json<DocQuery>,
) -> Response {
    query(&s, for_user(&u), &collection, q).await
}

pub async fn user_get(u: User, State(s): State<AppState>, Path((c, k)): Path<(String, String)>) -> Response {
    read(&s, for_user(&u), &c, &k).await
}

pub async fn user_put(
    u: User,
    State(s): State<AppState>,
    Path((c, k)): Path<(String, String)>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    if u.is_anonymous() {
        return error(StatusCode::FORBIDDEN, "anonymous users cannot write per-user storage");
    }
    write(&s, for_user(&u), &c, &k, &h, v).await
}

pub async fn user_delete(
    u: User,
    State(s): State<AppState>,
    Path((c, k)): Path<(String, String)>,
    h: HeaderMap,
) -> Response {
    if u.is_anonymous() {
        return error(StatusCode::FORBIDDEN, "anonymous users cannot delete per-user storage");
    }
    remove(&s, for_user(&u), &c, &k, &h).await
}

// What it keeps for a user it names: from a job or an event, where there's
// no grant. Only its own namespace, as for its own data, and, to write, only
// a user it keeps something for already.

/// The scope of `user`'s documents for `p`, once `user` is a name a key
/// could be.
pub(crate) fn of_user<'a>(p: &'a PluginCaller, user: &'a str) -> Result<Scope<'a>, BadRequest> {
    if !key_ok(user) {
        return Err(BadRequest("user: 1 to 256 bytes, no control characters".into()));
    }
    Ok(Scope { plugin: &p.plugin, owner: user })
}

/// Why nothing is written for the user of `scope` by the plugin's key
/// alone: it keeps nothing for them.
pub(crate) async fn keeps_nothing_for(s: &AppState, scope: Scope<'_>) -> Option<Response> {
    match s.store.keeps_for(scope.plugin, scope.owner).await {
        Ok(true) => None,
        Ok(false) => Some(error(
            StatusCode::FORBIDDEN,
            format!("{} keeps nothing for {}: it starts to only in a call for them", scope.plugin, scope.owner),
        )),
        Err(e) => Some(store_failed(e)),
    }
}

#[derive(Deserialize)]
pub struct UsersQuery {
    collection: String,
}

/// The users it keeps something for in a collection.
pub async fn users(p: PluginCaller, State(s): State<AppState>, Query(q): Query<UsersQuery>) -> Response {
    if let Err(r) = check(&q.collection, None) {
        return r.into_response();
    }
    match s.store.doc_owners(&p.plugin, &q.collection).await {
        Ok(users) => Json(StoreUsers { users }).into_response(),
        Err(e) => store_failed(e),
    }
}

pub async fn of_list(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((user, collection)): Path<(String, String)>,
    Query(q): Query<PageQuery>,
) -> Response {
    match of_user(&p, &user) {
        Ok(scope) => list(&s, scope, &collection, q).await,
        Err(r) => r.into_response(),
    }
}

pub async fn of_query(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((user, collection)): Path<(String, String)>,
    Json(q): Json<DocQuery>,
) -> Response {
    match of_user(&p, &user) {
        Ok(scope) => query(&s, scope, &collection, q).await,
        Err(r) => r.into_response(),
    }
}

pub async fn of_get(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((user, c, k)): Path<(String, String, String)>,
) -> Response {
    match of_user(&p, &user) {
        Ok(scope) => read(&s, scope, &c, &k).await,
        Err(r) => r.into_response(),
    }
}

pub async fn of_put(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((user, c, k)): Path<(String, String, String)>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Response {
    let scope = match of_user(&p, &user) {
        Ok(scope) => scope,
        Err(r) => return r.into_response(),
    };
    match keeps_nothing_for(&s, scope).await {
        Some(refused) => refused,
        None => write(&s, scope, &c, &k, &h, v).await,
    }
}

pub async fn of_delete(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((user, c, k)): Path<(String, String, String)>,
    h: HeaderMap,
) -> Response {
    match of_user(&p, &user) {
        Ok(scope) => remove(&s, scope, &c, &k, &h).await,
        Err(r) => r.into_response(),
    }
}
