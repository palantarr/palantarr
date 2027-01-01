//! An item's files, for a plugin (plugin port): their list (`GET
//! /api/v1/downloads/{plugin}/{media_type}/{item_id}/assets`), and one file,
//! the part a `Range` asks for (`.../file/{asset_id}`), as [`super`]
//! serves them to a user: kept on this device, else its plugin's.
//!
//! For a plugin whose need of [`service::ASSETS`] an admin approved,
//! whether it shows a grant or names its user, for one who may play the
//! item and whom its policies let.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use axum::{
    Json,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use palantarr_api::ItemAssetsView;
use palantarr_sdk::{http::byte_range, service, sync::Locked as _};
use serde::Deserialize;

use super::{
    self as downloads, AssetPath, ItemPath, Purpose, file_answer, files, listed_assets, plugin_file::PluginFile,
    stream_asset,
};
use crate::{
    api::{AppState, error, refused},
    auth::{PluginCaller, User},
    users::{Needs, ToPlay, asked_for},
};

/// The most of a file read to give a part of it, from a source that gives
/// only the whole.
const WHOLE_MAX: usize = 16 << 20;

#[derive(Deserialize)]
pub struct Asked {
    /// Whom for, on the plugin's own account (no grant).
    #[serde(default)]
    for_user: Option<String>,
}

/// Whom `caller` reads files for, as its approved need of `capability` lets
/// it: the user whose grant it shows, or the one it names.
#[allow(clippy::result_large_err)]
pub(crate) async fn reading(
    s: &AppState,
    caller: &PluginCaller,
    granted: Option<Result<User, Response>>,
    for_user: Option<&str>,
    (capability, media_type): (&str, Option<&str>),
) -> Result<User, Response> {
    let consumer = crate::broker::calling(s, caller).map_err(|refused| *refused)?;
    crate::broker::approved_need(s, &consumer, capability, media_type).await.map_err(|refused| *refused)?;
    asked_for(s, &caller.plugin, granted, for_user).await
}

/// The user it reads an item of `media_type` for: one who may play it.
#[allow(clippy::result_large_err)]
async fn playing(
    s: &AppState,
    caller: &PluginCaller,
    granted: Option<Result<User, Response>>,
    q: &Asked,
    media_type: &str,
) -> Result<User, Response> {
    let user = reading(s, caller, granted, q.for_user.as_deref(), (service::ASSETS, Some(media_type))).await?;
    if !ToPlay::NEEDS.iter().any(|needed| user.can(*needed)) {
        let needed = ToPlay::NEEDS[0].name();
        return Err(refused(needed.to_owned(), format!("{} may not play media", user.name)));
    }
    if !user.types.has(media_type) {
        return Err(error(StatusCode::NOT_FOUND, format!("no {media_type} is shown here")));
    }
    Ok(user)
}

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/assets` (plugin port).
pub async fn list(
    caller: PluginCaller,
    headers: HeaderMap,
    State(s): State<AppState>,
    item: ItemPath,
    Query(q): Query<Asked>,
    user: Result<User, Response>,
) -> Response {
    let granted = crate::auth::acting_for(&headers, user);
    let user = match playing(&s, &caller, granted, &q, &item.1).await {
        Ok(user) => user,
        Err(refused) => return refused,
    };
    let (plugin, media_type, item_id) = item.0;
    match listed_assets(&s, &user, &plugin, &media_type, &item_id).await {
        Ok(found) => Json(ItemAssetsView { plugin, media_type, item_id, assets: files(found) }).into_response(),
        Err(refused) => refused,
    }
}

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/file/{asset_id}` (plugin port).
pub async fn file(
    caller: PluginCaller,
    headers: HeaderMap,
    State(s): State<AppState>,
    asset: AssetPath,
    Query(q): Query<Asked>,
    user: Result<User, Response>,
) -> Response {
    let granted = crate::auth::acting_for(&headers, user);
    let user = match playing(&s, &caller, granted, &q, &asset.1).await {
        Ok(user) => user,
        Err(refused) => return refused,
    };
    let (plugin, media_type, item_id, asset_id) = &asset.0;
    let what = format!("{plugin}:{media_type}:{item_id}:{asset_id}");
    let answer = {
        let asked = downloads::Asked { part: None, headers: &headers, purpose: Purpose::Read, by: None };
        stream_asset(&s, &user, asset, asked).await
    };
    let tag = answer.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    s.read_by_plugins.audit(&answer, (&caller.plugin, &user.id), Purpose::Read, ("asset", &what, tag));
    answer
}

/// The files plugins read, this run: by which, for whom, which, and which
/// version of it.
#[derive(Clone, Default)]
pub struct ReadByPlugins(Arc<Mutex<HashSet<[String; 4]>>>);

impl ReadByPlugins {
    /// Audits `answer`, a part of a file, once for each reading of the file:
    /// the first read for the user this run, and each from its start (one
    /// that starts past the first byte is audited all the same).
    pub(crate) fn audit(
        &self,
        answer: &Response,
        (reader, user): (&str, &str),
        purpose: Purpose,
        (kind, what, version): (&str, &str, String),
    ) {
        if !answer.status().is_success() {
            return;
        }
        let range = answer.headers().get(header::CONTENT_RANGE);
        let begins = range.is_none_or(|r| r.to_str().is_ok_and(|r| r.starts_with("bytes 0-")));
        let first = self.0.locked().insert([reader.into(), user.into(), what.into(), version]);
        if first || begins {
            let detail = format!("by={reader} status={}", answer.status().as_u16());
            crate::telemetry::audit(user, purpose.audited(), kind, what, &detail);
        }
    }
}

/// The `asked` part of `file`, whose source answered with the whole of it:
/// a source that knows nothing of ranges, read to where the part ends. None
/// of a file over [`WHOLE_MAX`]: each part would read it from its start.
pub(super) async fn part_of(mut file: PluginFile, asked: &str, content_type: &str, name: &str) -> Response {
    let mut whole = Vec::new();
    loop {
        match file.next_chunk().await {
            Ok(Some(chunk)) => whole.extend_from_slice(&chunk),
            Ok(None) => break,
            Err(e) => return error(StatusCode::BAD_GATEWAY, e),
        }
        if whole.len() > WHOLE_MAX {
            let why = format!("its source gives no part of a file, and {name} is over {} MiB", WHOLE_MAX >> 20);
            return error(StatusCode::BAD_GATEWAY, why);
        }
    }
    let size = whole.len();
    let Ok(range) = byte_range(Some(asked), size as u64) else {
        return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))])
            .into_response();
    };
    let Some((start, end)) = range else {
        return file_answer(StatusCode::OK, content_type, name, false)
            .body(Body::from(whole))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };
    // Both are within `size`, which is in memory.
    let part = whole[start as usize..=end as usize].to_vec();
    file_answer(StatusCode::PARTIAL_CONTENT, content_type, name, false)
        .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
        .body(Body::from(part))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
