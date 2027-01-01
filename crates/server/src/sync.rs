//! A user's documents for a server following this one (a device's): the
//! changes to pull since a cursor, and a document pushed or deleted at a
//! version, each by plugin, collection and key. The user signs in as
//! themselves; the follower passes their login on. Bodies are stored text,
//! moved as they came and never read (principle 10). A collection its
//! plugin keeps on the device never leaves here, nor is taken.
//!
//! Their settings too, the one document of the core's own: the device's
//! copy merged in by top-level key, the one written last winning, and the
//! settings then answered. No key's value is read, only compared.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use palantarr_api::{SyncChange, SyncChanges, SyncRun, SyncWrite, SyncedSettings};
use palantarr_sdk::{
    API_VERSION, CONFLICT_INFIX, DOC_MAX_BYTES, MergeRequest, Merged, Written, http::encode_component as enc, is_id,
    store_query::collection_ok,
};
use palantarr_store::plugin_data::Scope;
use serde::Deserialize;

use crate::{
    api::{AppState, error},
    auth::User,
    my_data::UNMATCHED,
    plugin_store as ps,
    users::{Can, ToKeepSettings},
};

/// Changes a page holds at most, and when not told.
const PAGE_MAX: u32 = 500;
const PAGE_DEFAULT: u32 = 100;
/// A key, and the copy of one kept on a conflict (`<key>#conflict-<when>`).
pub(crate) const KEY_MAX: usize = ps::KEY_MAX + CONFLICT_INFIX.len() + 24;

/// The routes, on the UI's port.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sync/changes", get(changes))
        .route(
            "/api/v1/sync/docs/{plugin}/{collection}/{key}",
            axum::routing::put(change).delete(change).layer(DefaultBodyLimit::max(2 * DOC_MAX_BYTES)),
        )
        .route("/api/v1/sync/settings", post(settings))
        .merge(crate::user_files::sync_routes())
}

/// Whether `plugin`'s `collection` goes to and from a device: unless it
/// declared it kept there. A plugin never registered here keeps nothing
/// here of its own; what's here for it came from a device.
fn travels(s: &AppState, plugin: &str, collection: &str) -> bool {
    collection != UNMATCHED && s.registry.user_collection(plugin, collection).is_none_or(|c| c.follows_user())
}

/// Two copies of a document of `plugin`'s `collection` as the plugin puts
/// them together: what an [`palantarr_sdk::OnConflict::AskPlugin`] is
/// settled by, wherever the other copy came from.
pub(crate) async fn merged(
    s: &AppState,
    plugin: &str,
    collection: &str,
    copies: &MergeRequest,
) -> Result<Merged, String> {
    let key = &copies.key;
    let p =
        s.registry.find(plugin).ok_or_else(|| format!("{plugin} isn't running here to merge {collection}/{key}"))?;
    let url = format!("{}/{API_VERSION}/collections/{}/merge", p.url, enc(collection));
    let sent = p.call(s.registry.http(), Method::POST, &url).json(copies).send().await;
    crate::body::plugin_answer(sent).await.map_err(|e| format!("{plugin} didn't merge {key}: {e}"))
}

/// Why a call is refused, before anything is read or written.
struct Refused(StatusCode, String);

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        error(self.0, self.1)
    }
}

/// The user, unless anonymous: their documents are their own.
fn signed(user: &User) -> Result<(), Refused> {
    match user.is_anonymous() {
        true => Err(Refused(StatusCode::FORBIDDEN, "anonymous users have no documents to sync".into())),
        false => Ok(()),
    }
}

#[derive(Deserialize)]
struct Since {
    #[serde(default)]
    since: i64,
    limit: Option<u32>,
    /// The last of this server's runs the follower knows.
    run: Option<String>,
}

/// `GET /api/v1/sync/changes`: the user's changes after `since`, in order,
/// those that travel; `next` passes over the rest.
async fn changes(user: User, State(s): State<AppState>, Query(q): Query<Since>) -> Response {
    if let Err(r) = signed(&user) {
        return r.into_response();
    }
    let limit = q.limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let rows = match s.store.changes_since(&user.id, q.since, limit).await {
        Ok(rows) => rows,
        Err(e) => return ps::store_failed(e),
    };
    let runs = match s.store.runs().await {
        Ok(runs) if runs.last().map(|r| &r.id) == q.run.as_ref() => None,
        Ok(runs) => Some(runs.into_iter().map(|r| SyncRun { id: r.id, first: r.first }).collect()),
        Err(e) => return ps::store_failed(e),
    };
    let mut page = SyncChanges { changes: vec![], next: q.since, more: rows.more, runs };
    for c in rows {
        page.next = c.seq;
        if travels(&s, &c.plugin, &c.collection) {
            page.changes.push(SyncChange {
                seq: c.seq,
                plugin: c.plugin,
                collection: c.collection,
                key: c.key,
                version: c.version,
                written_at: c.written_at,
                body: c.body,
            });
        }
    }
    Json(page).into_response()
}

/// Where a pushed change goes, and the version it expects there: the
/// user's, a well-formed plugin, collection and key, in a collection that
/// travels.
fn target<'a>(
    s: &AppState,
    user: &'a User,
    (plugin, collection, key): (&'a str, &str, &str),
    headers: &HeaderMap,
) -> Result<(Scope<'a>, Option<i64>), Refused> {
    signed(user)?;
    if !is_id(plugin) || !collection_ok(collection) || !ps::key_within(key, KEY_MAX) {
        let said = "a plugin id, a collection and a key, each well formed";
        return Err(Refused(StatusCode::BAD_REQUEST, said.into()));
    }
    if !travels(s, plugin, collection) {
        let said = format!("{plugin} keeps {collection} on each device: it isn't synced");
        return Err(Refused(StatusCode::UNPROCESSABLE_ENTITY, said));
    }
    let expect = ps::expected(headers).map_err(|e| Refused(StatusCode::BAD_REQUEST, e.0.into_owned()))?;
    Ok((Scope { plugin, owner: &user.id }, expect))
}

/// What a change did.
enum Done {
    Written(i64),
    Deleted,
    Missing,
}

/// `PUT /api/v1/sync/docs/{plugin}/{collection}/{key}`, the body kept as it
/// came, or `DELETE`, at the version expected.
async fn change(
    method: Method,
    user: User,
    State(s): State<AppState>,
    Path((plugin, collection, key)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (scope, expect) = match target(&s, &user, (&plugin, &collection, &key), &headers) {
        Ok(to) => to,
        Err(r) => return r.into_response(),
    };
    let store = &s.store;
    let done = match method {
        Method::DELETE => store
            .delete_doc(scope, &collection, &key, expect)
            .await
            .map(|r| r.map(|gone| if gone { Done::Deleted } else { Done::Missing })),
        // The envelope, not the document in it.
        _ => match serde_json::from_slice::<SyncWrite>(&body) {
            Ok(w) => {
                if let Some(refused) = crate::user_files::not_held(&s, scope, &collection, &w.body).await {
                    return refused;
                }
                store
                    .put_text(scope, &collection, &key, &w.body, w.written_at, expect)
                    .await
                    .map(|r| r.map(Done::Written))
            }
            Err(e) => return error(StatusCode::UNPROCESSABLE_ENTITY, format!("not a SyncWrite: {e}")),
        },
    };
    match done {
        Ok(Ok(Done::Missing)) => error(StatusCode::NOT_FOUND, "no such document"),
        Ok(Ok(done)) => {
            s.media_cache.forget_decisions(&plugin);
            let seq = match store.last_change(scope, &collection, &key).await {
                Ok(last) => last.map(|c| [(palantarr_api::SEQ_HEADER, c.seq.to_string())]),
                Err(e) => return ps::store_failed(e),
            };
            let answer = match done {
                Done::Written(version) => {
                    ([(header::ETAG, format!("\"{version}\""))], Json(Written { key, version })).into_response()
                }
                _ => StatusCode::NO_CONTENT.into_response(),
            };
            (seq, answer).into_response()
        }
        Ok(Err(c)) => ps::conflict(c),
        Err(e) => ps::store_failed(e),
    }
}

/// `POST /api/v1/sync/settings`: the device's copy of the user's settings
/// merged into theirs here, by top-level key; the settings then.
async fn settings(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Json(theirs): Json<SyncedSettings>,
) -> Response {
    if let Err(r) = signed(&user) {
        return r.into_response();
    }
    match s.store.merge_settings(&user.id, &theirs.settings, &theirs.written_at).await {
        Ok((settings, written_at, _)) => Json(SyncedSettings { settings, written_at }).into_response(),
        Err(e) => ps::store_failed(e),
    }
}
