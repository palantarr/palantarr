//! Viewer launch resolution (`GET /api/v1/viewers/{plugin}/{viewer}/open`),
//! whether one can open items now (`…/available`, by its plugin's own
//! check), and merged playback/reading progress (`GET`/`PUT /api/v1/progress/...` and
//! `/api/media/v1/progress/...`).

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_api::{MergedProgress, PlaceReached, ProgressWriteResult, ViewerAvailability};
use palantarr_sdk::{Failure, ItemRef, Progress, ProgressQuery, Viewer, ViewerOpen, ViewerOpenResponse, service};
use serde::Deserialize;

use crate::{
    accounts,
    api::{AppState, error},
    broker::Types,
    downloads::authorize_item,
    media::{self, Who, fan_out},
    places,
    plugin_store::store_failed,
    registry::Plugin,
    shelves,
    users::{Can, ToBrowse},
};

#[derive(Deserialize)]
pub struct OpenViewerQuery {
    pub item: String,
    #[serde(default)]
    pub media_type: Option<String>,
}

/// Validates that a viewer's returned launch URL is an `http:` or `https:` URL.
fn clean_web_url(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    matches!(parsed.scheme(), "http" | "https").then_some(trimmed)
}

/// Looks up `plugin` and enforces active policies (fail-closed) on its item.
#[allow(clippy::result_large_err)]
async fn authorize_plugin_item(
    s: &AppState,
    user: &crate::auth::User,
    plugin: &str,
    media_type: &str,
    item_id: &str,
) -> Result<(), Response> {
    let Some(owner) = s.registry.find(plugin) else {
        return Err(error(StatusCode::NOT_FOUND, format!("no plugin {plugin}")));
    };
    let item_ref = ItemRef { media_type: media_type.to_owned(), item_id: item_id.to_owned(), ..Default::default() };
    authorize_item(s, user, &owner, &item_ref).await
}

/// `plugin`'s viewer `id`, which `user` may use.
#[allow(clippy::result_large_err)]
pub(crate) fn viewer_for(
    s: &AppState,
    user: &crate::auth::User,
    plugin: &str,
    id: &str,
) -> Result<(Arc<Plugin>, Viewer), Response> {
    let Some(p) = s.registry.find(plugin) else {
        return Err(error(StatusCode::NOT_FOUND, format!("no plugin {plugin}")));
    };
    let Some(viewer) = p.manifest.viewers.iter().find(|v| v.id == id).cloned() else {
        return Err(error(StatusCode::NOT_FOUND, format!("{plugin} has no viewer {id}")));
    };
    if !viewer.needs.as_deref().is_none_or(|n| user.may(n)) {
        return Err(error(StatusCode::FORBIDDEN, "not permitted to use this viewer"));
    }
    Ok((p, viewer))
}

/// Resolves a launch URL from a `ViewerOpen::Link` viewer plugin by calling
/// `GET /v1/open/{viewer}?item=...` on the plugin with the user's grant,
/// after enforcing active policies (fail-closed) on that item: a link viewer
/// opens its own plugin's item, the one the policies are asked about.
pub async fn open_viewer(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, viewer_id)): Path<(String, String)>,
    Query(q): Query<OpenViewerQuery>,
) -> Response {
    let item_id = q.item.trim();
    if item_id.is_empty() {
        return error(StatusCode::BAD_REQUEST, "item query parameter is required");
    }
    let (p, viewer) = match viewer_for(&s, &user, &plugin, &viewer_id) {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if let Some(why) = p.unconfigured() {
        return error(StatusCode::CONFLICT, format!("{plugin}: {why}"));
    }
    if !matches!(viewer.open, ViewerOpen::Link) {
        return error(StatusCode::BAD_REQUEST, format!("viewer {viewer_id} is not a link viewer"));
    }

    let media_type = match q.media_type.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(mt) => mt.to_owned(),
        None if p.manifest.media_types.len() == 1 => p.manifest.media_types[0].id.clone(),
        None => return error(StatusCode::BAD_REQUEST, "media_type query parameter is required"),
    };
    if let Err(resp) = authorize_plugin_item(&s, &user, &plugin, &media_type, item_id).await {
        return resp;
    }

    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let path = format!("open/{viewer_id}");
    let query = [("item", item_id)];
    let body = match media::get::<ViewerOpenResponse, _>(who, &p, &path, &query).await {
        Ok(v) => v,
        Err(e) => return error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    };
    let Some(valid_url) = clean_web_url(&body.url) else {
        return error(StatusCode::BAD_GATEWAY, format!("{plugin}: viewer returned an unsafe URL"));
    };
    Json(ViewerOpenResponse { url: valid_url.to_owned() }).into_response()
}

#[derive(Deserialize)]
pub struct AvailableQuery {
    /// The types of the item to open (`a,b`).
    #[serde(default)]
    types: String,
}

/// Whether `viewer` can open items now, or one of the types given: by the
/// check it names, its plugin's own (`Viewer::check`), whose failure is
/// what's missing; one naming none always can. The server tests nothing
/// itself.
pub async fn viewer_available(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, viewer_id)): Path<(String, String)>,
    Query(q): Query<AvailableQuery>,
) -> Response {
    let (p, viewer) = match viewer_for(&s, &user, &plugin, &viewer_id) {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let answer = if let Some(why) = p.unconfigured() {
        ViewerAvailability::missing(format!("{plugin}: {why}"))
    } else if let Some(check) = viewer.check {
        let said = crate::doctor::plugin_check(&s, p, &check, &palantarr_sdk::listed(&q.types)).await;
        if said.ok { ViewerAvailability::available() } else { ViewerAvailability::missing(said.message) }
    } else {
        ViewerAvailability::available()
    };
    Json(answer).into_response()
}

/// What each plugin offering `service::PROGRESS` for `types`, on an account
/// of `user`'s ([`accounts::of`]), answers `query`.
pub(crate) async fn progress_of(
    s: &AppState,
    user: &crate::auth::User,
    types: &Types,
    query: &ProgressQuery,
) -> (Vec<(String, Progress)>, Vec<Failure>) {
    let deadline = s.deadline();
    let plugins = accounts::of(s, service::PROGRESS, types, user).await;
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    fan_out(&plugins, deadline, |p| s.breaker.call::<Progress, _>(who, p, service::PROGRESS, query, deadline)).await
}

/// Every title that each plugin offering `service::PROGRESS` for `types`, on
/// an account of `user`'s, says they took up ([`crate::media::MediaCache::taken_up`]).
pub(crate) async fn taken_up(
    s: &AppState,
    user: &crate::auth::User,
    types: &Types,
) -> (Vec<(String, Arc<Progress>)>, Vec<Failure>) {
    let deadline = s.deadline();
    let plugins = accounts::of(s, service::PROGRESS, types, user).await;
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    fan_out(&plugins, deadline, |p| s.media_cache.taken_up(who, p, deadline)).await
}

/// Reads playback/reading progress for one item: where the user got to as
/// it was saved here, in any copy of its title ([`shelves::place_in`]), merged with what every plugin
/// offering `service::PROGRESS` on their account says, the latest first, enforcing active
/// policies: each is asked for that item alone ([`ProgressQuery::one`]).
pub async fn get_progress(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, media_type, item_id)): Path<(String, String, String)>,
) -> Response {
    if let Err(resp) = authorize_plugin_item(&s, &user, &plugin, &media_type, &item_id).await {
        return resp;
    }

    let (query, types) = (ProgressQuery::one(&media_type, &item_id), Types::one(&media_type));
    let of = (plugin.as_str(), media_type.as_str(), item_id.as_str());
    let (saved, (mut answers, failures)) =
        tokio::join!(shelves::place_in(&s, &user, of), progress_of(&s, &user, &types, &query));
    let saved = match saved {
        Ok(saved) => saved,
        Err(e) => return store_failed(e),
    };
    answers.push((plugin, Progress { items: saved.into_iter().collect() }));
    Json(MergedProgress { items: Progress::merged(answers, &query), failures }).into_response()
}

/// Saves where the user got to in an item, and broadcasts it
/// (`service::PROGRESS_WRITE`) to every plugin offering it for `media_type` on
/// an account of theirs,
/// enforcing active policies and refusing one with problems
/// ([`palantarr_sdk::ProgressUpdate::problems`]). One reached before now, on
/// a device sending it on, is saved only if none was reached later, here
/// or by a plugin's word: that one's answered instead.
pub async fn put_progress(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, media_type, item_id)): Path<(String, String, String)>,
    Json(place): Json<PlaceReached>,
) -> Response {
    let at = places::reached(&place, chrono::Utc::now());
    let late = place.update.reached_at.is_some();
    let mut update = place.update;
    if place.user.is_some_and(|whose| whose != user.id) {
        return error(StatusCode::FORBIDDEN, "this place is someone else's");
    }
    if let Some(msg) = update.problems() {
        return error(StatusCode::BAD_REQUEST, msg);
    }
    if let Err(resp) = authorize_plugin_item(&s, &user, &plugin, &media_type, &item_id).await {
        return resp;
    }

    update.media_type = media_type.clone();
    update.item_id = item_id;
    update.reached_at = Some(at);
    let types = Types::one(&media_type);
    let standing = if late {
        let query = ProgressQuery::one(&media_type, &update.item_id);
        let (answers, _) = progress_of(&s, &user, &types, &query).await;
        // One reached since in another copy of the title stands too.
        let copies = match shelves::place_in(&s, &user, (&plugin, &media_type, &update.item_id)).await {
            Ok(place) => place,
            Err(e) => return store_failed(e),
        };
        Some(Progress::merged(answers, &query).into_iter().map(|i| i.item).chain(copies).collect())
    } else {
        None
    };
    match places::settle(&s, &user, &plugin, &update, at, standing).await {
        Ok(None) => {}
        Ok(later) => return Json(ProgressWriteResult { later, ..Default::default() }).into_response(),
        Err(refused) => return refused,
    }
    let deadline = s.deadline();
    let plugins = accounts::of(&s, service::PROGRESS_WRITE, &types, &user).await;
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let (answers, failures) = fan_out(&plugins, deadline, |p| {
        s.breaker.call::<serde_json::Value, _>(who, p, service::PROGRESS_WRITE, &update, deadline)
    })
    .await;
    let mut updated: Vec<String> = answers.into_iter().map(|(plugin, _)| plugin).collect();
    updated.sort();
    Json(ProgressWriteResult { updated, failures, later: None }).into_response()
}
