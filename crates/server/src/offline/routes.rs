//! What's kept offline, over HTTP: `GET /api/v1/kept`, `PUT` and `DELETE
//! /api/v1/kept/{plugin}/{media_type}/{item_id}`, a kept item's art at
//! `.../art/{name}`, the user's rules (`PUT /api/v1/kept/rules`); and its files as the server's downloads would answer
//! them ([`kept_assets`], [`kept_file`]), for a plugin not running here.

use std::sync::Arc;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use palantarr_api::{KeepRules, KeptItems};
use palantarr_sdk::{MediaAsset, http::byte_range};
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};

use super::{ART, ItemKey, KeptPart, Offline};
use crate::{
    api::{AppState, error},
    auth::User,
    downloads::Purpose,
    follow::Follow,
    sent::Sent,
    users::{Can, ToBrowse, ToKeepOffline},
};

/// How much of a kept file is read at a time, serving it.
const CHUNK: u64 = 256 << 10;
/// Why a server that follows none, or has nowhere to keep things, keeps none.
const KEEPS_NOTHING: &str = "this server keeps nothing offline: it follows no server, or has no data folder";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/kept", get(list))
        .route("/api/v1/kept/rules", put(set_rules))
        .route("/api/v1/kept/{plugin}/{media_type}/{item_id}", put(keep).delete(remove))
        .route("/api/v1/kept/{plugin}/{media_type}/{item_id}/art/{name}", get(art))
}

/// The server followed and the copy of it, when this server keeps one.
pub(super) fn copy(s: &AppState) -> Option<(&Follow, &Arc<Offline>)> {
    let f = s.follows.as_ref()?;
    Some((f, f.offline()?))
}

/// The copy, when `plugin` isn't running here: its items are the server's.
fn theirs<'s>(s: &'s AppState, plugin: &str) -> Option<&'s Arc<Offline>> {
    copy(s).filter(|_| s.registry.find(plugin).is_none()).map(|(_, o)| o)
}

async fn list(_user: User, State(s): State<AppState>) -> Json<KeptItems> {
    match copy(&s) {
        Some((_, o)) => Json(shown(o).await),
        None => Json(KeptItems::default()),
    }
}

/// What's kept, and what the app says of the network now.
async fn shown(o: &Offline) -> KeptItems {
    KeptItems { metered: o.metered().await, ..o.list() }
}

/// `PUT /api/v1/kept/rules`: the user's rules, all of them; what's kept
/// after, with nothing done by them yet.
async fn set_rules(
    Can(_user, _): Can<ToKeepOffline>,
    State(s): State<AppState>,
    Sent(rules): Sent<KeepRules>,
) -> Response {
    let Some((_, o)) = copy(&s) else { return error(StatusCode::CONFLICT, KEEPS_NOTHING) };
    if let Err(e) = o.set_rules(rules).await {
        return failed("the rules for what's kept offline couldn't be written", e);
    }
    Json(shown(o).await).into_response()
}

/// `why` something couldn't be done to what's kept, said and logged.
fn failed(what: &str, why: String) -> Response {
    tracing::error!(error = %why, "{what}");
    error(StatusCode::INTERNAL_SERVER_ERROR, why)
}

async fn keep(
    Can(_user, _): Can<ToKeepOffline>,
    State(s): State<AppState>,
    Path((plugin, media_type, item_id)): Path<(String, String, String)>,
) -> Response {
    let Some((f, o)) = copy(&s) else {
        return error(StatusCode::CONFLICT, KEEPS_NOTHING);
    };
    if s.registry.find(&plugin).is_some() {
        return error(StatusCode::CONFLICT, format!("{plugin} runs on this device: its items are here already"));
    }
    let key = ItemKey::new(&plugin, &media_type, &item_id);
    if let Err(e) = key.folder(std::path::Path::new("")) {
        return error(StatusCode::BAD_REQUEST, e);
    }
    match o.taken_over(&key).await {
        Ok(true) => {}
        Ok(false) => o.keep(&s, f, &key),
        Err(e) => return failed("a kept item couldn't be made the user's own to keep", e),
    }
    (StatusCode::ACCEPTED, Json(shown(o).await)).into_response()
}

async fn remove(
    _user: User,
    State(s): State<AppState>,
    Path((plugin, media_type, item_id)): Path<(String, String, String)>,
) -> Response {
    let Some((_, o)) = copy(&s) else { return error(StatusCode::NOT_FOUND, "nothing is kept here") };
    match o.remove_by_hand(&ItemKey::new(&plugin, &media_type, &item_id)).await {
        Ok(true) => {
            o.let_unneeded_go(&s).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, format!("{item_id} isn't kept here")),
        Err(e) => failed("a kept item couldn't be removed", e),
    }
}

/// A kept item's art, from beside it.
async fn art(
    Can(_user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, media_type, item_id, name)): Path<(String, String, String, String)>,
) -> Response {
    let key = ItemKey::new(&plugin, &media_type, &item_id);
    let Some((record, folder)) = copy(&s).and_then(|(_, o)| o.record(&key)) else {
        return error(StatusCode::NOT_FOUND, format!("{item_id} isn't kept here"));
    };
    let Some(art) = record.art.get(&name) else { return error(StatusCode::NOT_FOUND, format!("no {name} art kept")) };
    match tokio::fs::read(folder.join(ART).join(&art.file)).await {
        Ok(bytes) => crate::artwork::image_answer(&art.content_type)
            .header(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"))
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(e) => error(StatusCode::NOT_FOUND, format!("its {name} art is gone: {e}")),
    }
}

/// A kept item's files, as the server's downloads list them, when its
/// plugin isn't running here and every file is still there.
pub(crate) fn kept_assets(s: &AppState, plugin: &str, media_type: &str, item_id: &str) -> Option<Vec<MediaAsset>> {
    let (record, _) = theirs(s, plugin)?.whole(&ItemKey::new(plugin, media_type, item_id))?;
    Some(record.files.into_iter().map(|f| f.asset).collect())
}

/// Why what's kept here isn't for `purpose`, if it isn't: the user here is
/// the device's own, so what they may do with it is what the server
/// followed last said they may.
pub(crate) fn refused(s: &AppState, purpose: Purpose) -> Option<Response> {
    let needed = purpose.needs()?.name();
    let (_, copy) = copy(s)?;
    (!copy.may_there(needed)).then(|| error(StatusCode::FORBIDDEN, format!("your group may not do this ({needed})")))
}

/// One kept file, a range of it if asked (`Range: bytes=`), as the
/// server's downloads would serve it: none when it isn't kept here. Of one
/// kept converted, a part.
pub(crate) async fn kept_file(
    s: &AppState,
    user: &User,
    (plugin, media_type, item_id): (&str, &str, &str),
    (asset_id, part): (&str, Option<&str>),
    asked: &HeaderMap,
    purpose: Purpose,
) -> Option<Response> {
    let copy = theirs(s, plugin)?;
    let key = ItemKey::new(plugin, media_type, item_id);
    let (record, folder) = copy.whole(&key)?;
    if let Some(refused) = refused(s, purpose) {
        return Some(refused);
    }
    let Some(kept) = record.files.into_iter().find(|f| f.asset.id == asset_id) else {
        return Some(error(StatusCode::NOT_FOUND, format!("no asset {asset_id} for {media_type} {item_id}")));
    };
    if let Some(refused) = crate::downloads::misused(&kept.asset, part, purpose) {
        return Some(refused);
    }
    let Some(KeptPart { name: _, at, size, content_type }) = kept.part(part) else {
        let which = part.unwrap_or("named");
        return Some(error(StatusCode::NOT_FOUND, format!("no part {which} of {asset_id} is kept")));
    };
    let range = asked.get(header::RANGE).and_then(|v| v.to_str().ok());
    let Ok(range) = byte_range(range, size) else {
        return Some(
            Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response()),
        );
    };
    let (start, end) = range.unwrap_or((0, size.saturating_sub(1)));
    let length = if size == 0 { 0 } else { end - start + 1 };
    let playing = if matches!(purpose, Purpose::Play) { Some(copy.playing(&key).await) } else { None };
    let mut file = match tokio::fs::File::open(folder.join(&kept.file)).await {
        Ok(file) => file,
        Err(e) => return Some(error(StatusCode::NOT_FOUND, format!("{} is gone: {e}", kept.file))),
    };
    if let Err(e) = file.seek(std::io::SeekFrom::Start(at + start)).await {
        return Some(error(StatusCode::INTERNAL_SERVER_ERROR, format!("{}: {e}", kept.file)));
    }
    let name = crate::downloads::sanitize_filename(&kept.asset.filename, "download.bin");
    let status = if range.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    let mut answer = crate::downloads::file_answer(status, &content_type, &name, purpose.inline())
        .header(header::CONTENT_LENGTH, length);
    if range.is_some() {
        answer = answer.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"));
    }
    if part.is_none() && !matches!(purpose, Purpose::Part | Purpose::Read) {
        crate::telemetry::audit(
            &user.id,
            purpose.audited(),
            "kept",
            &format!("{plugin}:{media_type}:{item_id}:{asset_id}"),
            &format!("filename={name} status={}", status.as_u16()),
        );
    }
    Some(
        answer
            .body(Body::from_stream(crate::body::taken(read(file, length, playing))))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
    )
}

/// `length` bytes of `file`, from where it is, a chunk at a time;
/// `playing` until the last.
pub(crate) fn read<P: Send>(
    file: tokio::fs::File,
    length: u64,
    playing: P,
) -> impl futures::Stream<Item = std::io::Result<Bytes>> {
    futures::stream::unfold((file, length, playing), |(mut file, left, playing)| async move {
        if left == 0 {
            return None;
        }
        let mut buf = vec![0u8; usize::try_from(left.min(CHUNK)).unwrap_or(1 << 16)];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok(Bytes::from(buf)), (file, left - n as u64, playing)))
            }
            Err(e) => Some((Err(e), (file, 0, playing))),
        }
    })
}
