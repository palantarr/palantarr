//! Files a plugin keeps for a user, past what a document holds
//! ([`palantarr_sdk::UserFile`]): sent, asked about and read a part at a
//! time, by the plugin on the plugin port (scoped as its documents, see
//! [`crate::plugin_store`]) and, on the UI's, by the user's own device
//! following this server ([`crate::follow`]). The core never reads one, nor
//! says one's digest to anyone but the user and plugin it's kept for: to
//! anyone else it isn't there.
//!
//! The bytes come before the document naming them ([`not_held`]).

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_sdk::{USER_FILE_PART_BYTES, UserFile, is_id};
use palantarr_store::{plugin_data::Scope, user_files::Refused};
use serde::Deserialize;

use crate::{
    api::{AppState, error},
    auth::{PluginCaller, User},
    plugin_store as ps,
    users::{Can, ToKeepSettings},
};

/// Where on the UI's port they're moved, the one place a body is bytes.
pub(crate) const SYNCED: &str = "/api/v1/sync/files/";

/// The routes on the plugin port.
pub fn plugin_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/files/user/{sha256}", get(user_read).put(user_add))
        .route("/api/v1/files/user/{sha256}/state", get(user_state))
        .route("/api/v1/files/users/{user}/{sha256}", get(of_read).put(of_add))
        .route("/api/v1/files/users/{user}/{sha256}/state", get(of_state))
        .layer(DefaultBodyLimit::max(USER_FILE_PART_BYTES))
}

/// The routes on the UI's port, for a device of the user's.
pub fn sync_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sync/files/{plugin}/{sha256}", get(synced_read).put(synced_add))
        .route("/api/v1/sync/files/{plugin}/{sha256}/state", get(synced_state))
        .layer(DefaultBodyLimit::max(USER_FILE_PART_BYTES))
}

#[derive(Deserialize)]
struct Size {
    size: u64,
}

/// Where a part goes, and how large the whole is.
#[derive(Deserialize)]
struct At {
    size: u64,
    at: u64,
}

/// What's read: `len` bytes, at most a part's worth, from `from` on.
#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    from: u64,
    len: Option<u64>,
}

/// Why the document `text`, for `s`'s `collection`, isn't written: it names
/// a file, in a collection declared to, and the file's bytes aren't here.
pub(crate) async fn not_held(s: &AppState, scope: Scope<'_>, collection: &str, text: &str) -> Option<Response> {
    if !s.registry.user_collection(scope.plugin, collection).is_some_and(|c| c.files) {
        return None;
    }
    let file = UserFile::named_in(text)?;
    match s.store.user_file_state(scope, &file).await {
        Ok(state) if state.held && state.got == file.size => None,
        Ok(_) => {
            let said = format!("the file {} isn't here: send its bytes before the document naming it", file.sha256);
            Some(error(StatusCode::UNPROCESSABLE_ENTITY, said))
        }
        Err(e) => Some(ps::store_failed(e)),
    }
}

async fn state(s: &AppState, scope: Scope<'_>, sha256: String, size: u64) -> Response {
    match s.store.user_file_state(scope, &UserFile { sha256, size }).await {
        Ok(state) => Json(state).into_response(),
        Err(e) => ps::store_failed(e),
    }
}

async fn add(s: &AppState, scope: Scope<'_>, sha256: String, to: At, part: Bytes) -> Response {
    let file = UserFile { sha256, size: to.size };
    match s.store.add_to_user_file(scope, &file, to.at, part.into()).await {
        Ok(Ok(state)) => Json(state).into_response(),
        Ok(Err(why)) => error(refused(why), why.to_string()),
        Err(e) => ps::store_failed(e),
    }
}

/// The status a refusal is answered with: how a caller tells them apart.
fn refused(why: Refused) -> StatusCode {
    match why {
        Refused::NotADigest => StatusCode::BAD_REQUEST,
        Refused::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        Refused::NoRoom | Refused::TooMany | Refused::DiskFull => StatusCode::INSUFFICIENT_STORAGE,
        Refused::Differs => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

async fn read(s: &AppState, scope: Scope<'_>, sha256: &str, part: Part) -> Response {
    let most = USER_FILE_PART_BYTES as u64;
    match s.store.user_file_part(scope, sha256, part.from, part.len.unwrap_or(most).min(most)).await {
        Ok(Some(bytes)) => {
            let headers = [
                (header::CONTENT_TYPE, "application/octet-stream"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::CONTENT_DISPOSITION, "attachment"),
                (header::CACHE_CONTROL, "no-store"),
            ];
            (headers, bytes).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "no such file"),
        Err(e) => ps::store_failed(e),
    }
}

// What the plugin keeps for the user it was called for.

async fn user_state(u: User, State(s): State<AppState>, Path(d): Path<String>, Query(q): Query<Size>) -> Response {
    state(&s, ps::for_user(&u), d, q.size).await
}

async fn user_read(u: User, State(s): State<AppState>, Path(d): Path<String>, Query(q): Query<Part>) -> Response {
    read(&s, ps::for_user(&u), &d, q).await
}

async fn user_add(
    u: User,
    State(s): State<AppState>,
    Path(d): Path<String>,
    Query(to): Query<At>,
    part: Bytes,
) -> Response {
    if u.is_anonymous() {
        return error(StatusCode::FORBIDDEN, "anonymous users cannot write per-user storage");
    }
    add(&s, ps::for_user(&u), d, to, part).await
}

// What it keeps for a user it names; to write, one it keeps something for.

type OfUser = Path<(String, String)>;

async fn of_state(p: PluginCaller, State(s): State<AppState>, Path((u, d)): OfUser, Query(q): Query<Size>) -> Response {
    match ps::of_user(&p, &u) {
        Ok(scope) => state(&s, scope, d, q.size).await,
        Err(r) => r.into_response(),
    }
}

async fn of_read(p: PluginCaller, State(s): State<AppState>, Path((u, d)): OfUser, Query(q): Query<Part>) -> Response {
    match ps::of_user(&p, &u) {
        Ok(scope) => read(&s, scope, &d, q).await,
        Err(r) => r.into_response(),
    }
}

async fn of_add(
    p: PluginCaller,
    State(s): State<AppState>,
    Path((u, d)): OfUser,
    Query(to): Query<At>,
    part: Bytes,
) -> Response {
    let scope = match ps::of_user(&p, &u) {
        Ok(scope) => scope,
        Err(r) => return r.into_response(),
    };
    match ps::keeps_nothing_for(&s, scope).await {
        Some(refused) => refused,
        None => add(&s, scope, d, to, part).await,
    }
}

// What a device following this server moves for its user, as they may keep
// settings here: a guest's files would fill it.

/// The user's files kept by `plugin`; none, `plugin` isn't a plugin's id.
fn synced<'a>(plugin: &'a str, user: &'a User) -> Result<Scope<'a>, (StatusCode, &'static str)> {
    if user.is_anonymous() {
        return Err((StatusCode::FORBIDDEN, "anonymous users have no files to sync"));
    }
    if !is_id(plugin) {
        return Err((StatusCode::BAD_REQUEST, "a plugin id, well formed"));
    }
    Ok(Scope { plugin, owner: &user.id })
}

async fn synced_state(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Path((plugin, d)): Path<(String, String)>,
    Query(q): Query<Size>,
) -> Response {
    match synced(&plugin, &user) {
        Ok(scope) => state(&s, scope, d, q.size).await,
        Err((status, why)) => error(status, why),
    }
}

async fn synced_read(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Path((plugin, d)): Path<(String, String)>,
    Query(q): Query<Part>,
) -> Response {
    match synced(&plugin, &user) {
        Ok(scope) => read(&s, scope, &d, q).await,
        Err((status, why)) => error(status, why),
    }
}

async fn synced_add(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Path((plugin, d)): Path<(String, String)>,
    Query(to): Query<At>,
    part: Bytes,
) -> Response {
    match synced(&plugin, &user) {
        Ok(scope) => add(&s, scope, d, to, part).await,
        Err((status, why)) => error(status, why),
    }
}
