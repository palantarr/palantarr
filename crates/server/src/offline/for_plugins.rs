//! What's kept offline, for a plugin on this device (plugin port): the
//! items with their files (`GET /api/v1/kept`), and one file, a range of
//! it if asked (`GET /api/v1/kept/{plugin}/{media_type}/{item_id}/file/{asset_id}`).
//!
//! For a plugin whose need of [`KEPT_FILES`] an admin approved, whether it
//! shows a grant or names its user, and only for one who may download
//! media: here, and on the server followed as it last said.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use palantarr_sdk::{KeptOffline, MediaAsset, OfflineItem, service::KEPT_FILES, sync::RwLocked as _};
use serde::Deserialize;

use super::{ItemKey, Offline, kept_file, routes::copy};
use crate::{
    api::{AppState, error, refused},
    auth::{PluginCaller, User},
    broker::Types,
    downloads::{Purpose, for_plugins},
    users::Permission,
};

#[derive(Deserialize)]
pub struct Asked {
    /// Whom for, on the plugin's own account (no grant).
    #[serde(default)]
    for_user: Option<String>,
    /// Only these items.
    #[serde(default)]
    media_type: Option<String>,
}

/// The user `caller` reads what's kept for, if it may ([`self`]).
#[allow(clippy::result_large_err)]
async fn reading(
    s: &AppState,
    caller: &PluginCaller,
    granted: Option<Result<User, Response>>,
    for_user: Option<&str>,
    media_type: Option<&str>,
) -> Result<User, Response> {
    let user = for_plugins::reading(s, caller, granted, for_user, (KEPT_FILES, media_type)).await?;
    let needed = Permission::DownloadMedia;
    if !user.can(needed) || copy(s).is_some_and(|(_, o)| !o.may_there(needed.name())) {
        return Err(refused(needed.name().to_owned(), format!("{} may not download media", user.name)));
    }
    Ok(user)
}

/// `GET /api/v1/kept` (plugin port).
pub async fn list_for_plugin(
    caller: PluginCaller,
    headers: HeaderMap,
    State(s): State<AppState>,
    Query(q): Query<Asked>,
    user: Result<User, Response>,
) -> Response {
    let granted = crate::auth::acting_for(&headers, user);
    let media_type = q.media_type.as_deref();
    let user = match reading(&s, &caller, granted, q.for_user.as_deref(), media_type).await {
        Ok(user) => user,
        Err(refused) => return refused,
    };
    let Some((_, o)) = copy(&s) else { return Json(KeptOffline::default()).into_response() };
    let types = Types::of(media_type).within(&user.types);
    let here = |plugin: &str| s.registry.find(plugin).is_some();
    Json(KeptOffline { keeping: true, items: o.for_plugins(&types, here) }).into_response()
}

/// `GET /api/v1/kept/{plugin}/{media_type}/{item_id}/file/{asset_id}` (plugin port).
pub async fn file_for_plugin(
    caller: PluginCaller,
    headers: HeaderMap,
    State(s): State<AppState>,
    Path((plugin, media_type, item_id, asset_id)): Path<(String, String, String, String)>,
    Query(q): Query<Asked>,
    user: Result<User, Response>,
) -> Response {
    let granted = crate::auth::acting_for(&headers, user);
    let user = match reading(&s, &caller, granted, q.for_user.as_deref(), Some(&media_type)).await {
        Ok(user) => user,
        Err(refused) => return refused,
    };
    let answer = if user.types.has(&media_type) {
        kept_file(&s, &user, (&plugin, &media_type, &item_id), (&asset_id, None), &headers, Purpose::Part).await
    } else {
        None
    };
    if let (Some(answer), Some((_, o))) = (&answer, copy(&s)) {
        let kept_at = o.kept_at(&ItemKey::new(&plugin, &media_type, &item_id));
        let what = format!("{plugin}:{media_type}:{item_id}:{asset_id}");
        s.read_by_plugins.audit(answer, (&caller.plugin, &user.id), Purpose::Part, ("kept", &what, kept_at));
    }
    answer.unwrap_or_else(|| error(StatusCode::NOT_FOUND, format!("{item_id} isn't kept here, whole")))
}

impl Offline {
    /// When this copy of `key` was kept, which says which copy it is.
    fn kept_at(&self, key: &ItemKey) -> String {
        self.kept.reading().get(key).map(|r| format!("{:?}", r.kept_at)).unwrap_or_default()
    }

    /// Every item kept of `types`, by title: not ready while a file is gone
    /// or its plugin runs `here` too (its items are then its own). What's
    /// kept converted is only to play: no file of the item's.
    fn for_plugins(&self, types: &Types, here: impl Fn(&str) -> bool) -> Vec<OfflineItem> {
        let at = self.kept_dir();
        let kept = self.kept.reading().clone();
        let mut items: Vec<OfflineItem> = kept
            .into_iter()
            .filter(|(key, _)| types.has(&key.media_type))
            .map(|(key, r)| OfflineItem {
                ready: !here(&key.plugin) && r.missing_in(&key, &at).is_empty(),
                title: r.item.item.title,
                fields: r.item.item.fields,
                kept_at: r.kept_at,
                files: r
                    .files
                    .into_iter()
                    .filter(|f| f.asset.converts.is_none())
                    .map(|f| MediaAsset { size_bytes: Some(f.size), ..f.asset })
                    .collect(),
                plugin: key.plugin,
                media_type: key.media_type,
                item_id: key.item_id,
            })
            .collect();
        items.sort_by_key(|i| i.title.to_lowercase());
        items
    }
}
