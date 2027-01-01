//! Requests, for a plugin acting for a user (by their grant, or named on
//! its own account): whether the user may see an item, and asking another
//! plugin for it or where it stands.

use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use palantarr_api::RequestedItems;
use palantarr_sdk::{FromPlugin, Item, ItemRef, ItemStatus, PolicyItem, RequestFor, RequestOutcome, service};

use super::{Failure, Who, call};
use crate::{
    api::{AppState, error},
    auth::{PluginCaller, User},
    broker::Types,
    registry::Plugin,
    users::{Can, Permission, ToBrowse},
};

/// What the policies say of one plugin's item for a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub allowed: bool,
    /// The plugin looked the item up and has no such item.
    pub missing: bool,
}

/// `GET /api/v1/requested`: what the user asked for, from every plugin
/// that takes requests ([`service::REQUESTED`]), with who couldn't say.
pub async fn requested(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Json<RequestedItems> {
    let asked = super::with(&s, service::REQUESTED, &Types::All, &user).await;
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let (answers, failures) = super::fan_out(&asked, s.deadline(), |p| {
        call::<Vec<FromPlugin<ItemRef>>, _>(who, p, service::REQUESTED, &serde_json::json!({}))
    })
    .await;
    let items = answers.into_iter().flat_map(|(_, items)| items).filter(|i| user.types.has(&i.item.media_type));
    let items = items.collect();
    Json(RequestedItems { items, failures })
}

/// Why an item couldn't be checked.
pub enum Unchecked {
    /// The plugin that has it couldn't look it up.
    Lookup(String),
    /// A policy couldn't answer.
    Policy(Failure),
}

impl std::fmt::Display for Unchecked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unchecked::Lookup(why) => f.write_str(why),
            Unchecked::Policy(p) => write!(f, "{}: {}", p.plugin, p.error),
        }
    }
}

/// What a plugin asks of another's requests (a [`RequestFor`]): for whom,
/// and so how the plugin that has the item is asked about it, and the item.
pub struct Asking {
    user: User,
    lookup: Lookup,
    item: ItemRef,
}

impl FromRequest<AppState> for Asking {
    type Rejection = Response;

    async fn from_request(req: Request, s: &AppState) -> Result<Self, Response> {
        let (mut parts, body) = req.into_parts();
        let caller = PluginCaller::from_request_parts(&mut parts, s).await?;
        let user = User::from_request_parts(&mut parts, s).await;
        let headers = parts.headers.clone();
        let Json(asked) = Json::<RequestFor>::from_request(Request::from_parts(parts, body), s)
            .await
            .map_err(IntoResponse::into_response)?;
        let (user, lookup) = asking_for(s, &caller, &headers, user, &asked).await?;
        Ok(Asking { user, lookup, item: asked.item })
    }
}

/// Whom the plugin that has an item is asked about it for.
#[derive(Clone, Copy)]
enum Lookup {
    /// The user, with a grant to act for them.
    ForUser,
    /// No one: the server asks, for a plugin asking on its own account.
    AsServer,
}

/// Whether the policies let the user see `p`'s `item` (and so request it,
/// download it, or hear of it), and it's of a media type they're shown. Its
/// rating comes from the plugin that has
/// it (`lookup`), not from whoever asks; a plugin that can't say, or doesn't
/// have it, leaves it unrated. With no policy covering its media type it
/// isn't looked up.
pub async fn may_see(s: &AppState, user: &User, p: &Plugin, item: &ItemRef) -> Result<Seen, Unchecked> {
    seen_by(s, user, Lookup::ForUser, p, item).await
}

/// [`may_see`], `p` asked about the item as `lookup` says.
async fn seen_by(s: &AppState, user: &User, lookup: Lookup, p: &Plugin, item: &ItemRef) -> Result<Seen, Unchecked> {
    if !user.types.has(&item.media_type) {
        return Ok(Seen { allowed: false, missing: false });
    }
    let policies = crate::policy::Policies::in_force(s).await;
    if !policies.cover(&item.media_type) {
        return Ok(Seen { allowed: true, missing: false });
    }
    let who = match lookup {
        Lookup::ForUser => Some(Who { http: s.registry.http(), user, grants: &s.grants }),
        Lookup::AsServer => None,
    };
    let (asked, missing) = described(s, who, p, item).await?;
    let verdicts = crate::policy::verdicts_of(&policies, s, user, s.deadline(), vec![asked]).await;
    match verdicts.failures.into_iter().next() {
        Some(f) => Err(Unchecked::Policy(f)),
        None => Ok(Seen { allowed: verdicts.allowed.first() == Some(&true), missing }),
    }
}

/// `p`'s `item` as the policies are told of it, as `p` describes it
/// (`lookup`) for `who`, or for no one (as the server); and whether `p`
/// has no such item. A plugin without `lookup` leaves it unrated.
pub async fn described(
    s: &AppState,
    who: Option<Who<'_>>,
    p: &Plugin,
    item: &ItemRef,
) -> Result<(PolicyItem, bool), Unchecked> {
    let found = if p.manifest.offers(service::LOOKUP) {
        let looked_up = match who {
            Some(who) => call::<Option<Item>, _>(who, p, service::LOOKUP, item).await,
            None => super::call_as_server::<Option<Item>, _>(s.registry.http(), p, service::LOOKUP, item).await,
        };
        Some(looked_up.map_err(|e| Unchecked::Lookup(format!("{}: couldn't check the item: {e}", p.manifest.id)))?)
    } else {
        None
    };
    let missing = matches!(found, Some(None));
    let found = found.flatten();
    let asked = PolicyItem {
        plugin: p.manifest.id.clone(),
        media_type: item.media_type.clone(),
        item_id: item.item_id.clone(),
        content_rating: found.as_ref().and_then(|i| i.content_rating.clone()),
        fields: found.map(|i| i.fields).unwrap_or_default(),
    };
    Ok((asked, missing))
}

/// `POST /api/v1/plugins/{plugin}/requests/allowed` (plugin port): whether
/// the user may request the item from `plugin`, by the policies, for a
/// plugin that keeps requests before sending them on: `{"allowed": bool}`.
/// The user is the grant's, or the one it names on its own account
/// ([`asking_for`]).
pub async fn request_allowed_for(State(s): State<AppState>, Path(plugin): Path<String>, a: Asking) -> Response {
    match seen_at(&s, &a.user, a.lookup, &plugin, &a.item).await {
        Ok((_, seen)) => Json(serde_json::json!({ "allowed": seen.allowed })).into_response(),
        Err(refused) => refused,
    }
}

/// `POST /api/v1/plugins/{plugin}/requests` (plugin port): asks `plugin`
/// for the item, for the user ([`asking_for`]): as them with their grant,
/// or, for one named on the plugin's own account, as the server, with no
/// one's grant.
pub async fn request_from(State(s): State<AppState>, Path(plugin): Path<String>, a: Asking) -> Response {
    let Asking { user, lookup, item } = &a;
    let lookup = *lookup;
    let p = match seen_at(&s, user, lookup, &plugin, item).await {
        Ok((p, Seen { allowed: true, .. })) => p,
        Ok((p, _)) => return not_here(&p, item),
        Err(refused) => return refused,
    };
    let taken = match lookup {
        Lookup::ForUser => {
            let who = Who { http: s.registry.http(), user, grants: &s.grants };
            call::<RequestOutcome, _>(who, &p, service::REQUEST, item).await
        }
        Lookup::AsServer => {
            super::call_as_server::<RequestOutcome, _>(s.registry.http(), &p, service::REQUEST, item).await
        }
    };
    match taken {
        Ok(o) => {
            s.media_cache.invalidate(&plugin);
            tracing::info!(user = %user.id, via = ?user.via, %plugin, item = %item.item_id, status = ?o.status, "requested");
            Json(o).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

/// Whom a plugin asks another's requests for, and so how the plugin that
/// has the item is asked about it: the user whose grant it shows, who may
/// request (asked for them); or, on its own account (no grant), the user
/// it names (`for_user`), one it may act for (`users::acted_for`) who may
/// request, with its need of `request` approved for the item's media type
/// (asked as the server).
#[allow(clippy::result_large_err)]
async fn asking_for(
    s: &AppState,
    caller: &PluginCaller,
    headers: &HeaderMap,
    user: Result<User, Response>,
    asked: &RequestFor,
) -> Result<(User, Lookup), Response> {
    let granted = crate::auth::acting_for(headers, user);
    let lookup = if granted.is_some() {
        Lookup::ForUser
    } else {
        let consumer = crate::broker::calling(s, caller).map_err(|refused| *refused)?;
        crate::broker::approved_need(s, &consumer, service::REQUEST, Some(&asked.item.media_type))
            .await
            .map_err(|refused| *refused)?;
        Lookup::AsServer
    };
    let user = crate::users::asked_for(s, &caller.plugin, granted, asked.for_user.as_deref()).await?;
    if !user.can(Permission::Request) {
        return Err(error(StatusCode::FORBIDDEN, format!("{} may not do this (Request)", user.group)));
    }
    Ok((user, lookup))
}

/// `POST /api/v1/plugins/{plugin}/requests/status` (plugin port): where
/// `plugin` says these items stand. Accepts either a user grant (enforcing
/// `request` permission) or a registered plugin's own key for background
/// scheduled refresh jobs.
pub async fn request_status_from(
    caller: PluginCaller,
    headers: HeaderMap,
    State(s): State<AppState>,
    Path(plugin): Path<String>,
    user: Result<User, Response>,
    Json(items): Json<Vec<ItemRef>>,
) -> Response {
    let user = match crate::auth::acting_for(&headers, user) {
        Some(Ok(user)) => Some(user),
        Some(Err(refused)) => return refused,
        None => None,
    };
    let user = if let Some(u) = user {
        if !u.can(Permission::Request) {
            return error(StatusCode::FORBIDDEN, "your group cannot do that");
        }
        u
    } else {
        // For itself, with no one signed in, as any broker call: only with
        // its need approved, for each media type asked about, and so
        // nothing for nothing. The target hears from the server, with no
        // user and no grant to act for one.
        let consumer = match crate::broker::calling(&s, &caller) {
            Ok(p) => p,
            Err(refused) => return *refused,
        };
        if items.is_empty() {
            return Json(Vec::<ItemStatus>::new()).into_response();
        }
        for mt in types_of(&items) {
            if let Err(refused) = crate::broker::approved_need(&s, &consumer, service::REQUEST_STATUS, Some(mt)).await {
                return *refused;
            }
        }
        let p = match taker(&s, &[caller.plugin.as_str()], &plugin, &types_of(&items)).await {
            Ok(p) => p,
            Err((status, why)) => return error(status, why),
        };
        return match super::call_as_server::<Vec<ItemStatus>, _>(s.registry.http(), &p, service::REQUEST_STATUS, &items)
            .await
        {
            Ok(st) => Json(st).into_response(),
            Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
        };
    };
    let p = match taker(&s, &asking(&user), &plugin, &types_of(&items)).await {
        Ok(p) => p,
        Err((status, why)) => return error(status, why),
    };
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    match s.media_cache.request_status(who, &p, &items).await {
        Ok(st) => Json(st).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

/// The plugin `id` taking requests for `item`, and whether the user may
/// see it there.
#[allow(clippy::result_large_err)]
async fn seen_at(
    s: &AppState,
    user: &User,
    lookup: Lookup,
    id: &str,
    item: &ItemRef,
) -> Result<(Arc<Plugin>, Seen), Response> {
    let p = taker(s, &asking(user), id, &[&item.media_type]).await.map_err(|(status, why)| error(status, why))?;
    let seen =
        seen_by(s, user, lookup, &p, item).await.map_err(|why| error(StatusCode::BAD_GATEWAY, why.to_string()))?;
    Ok((p, seen))
}

/// The plugin acting for `user`, if one is: never asked on their behalf.
fn asking(user: &User) -> Vec<&str> {
    user.via.as_deref().into_iter().collect()
}

/// The media types of `items`, each once.
fn types_of(items: &[ItemRef]) -> Vec<&str> {
    let mut types: Vec<&str> = items.iter().map(|i| i.media_type.as_str()).collect();
    types.sort_unstable();
    types.dedup();
    types
}

/// The plugin `id`, serving requests (`broker::serving`) for each of
/// `media_types`, and none of `asking` (the plugin calling). Where requests
/// stand is asked of whoever takes them (`service::REQUEST_STATUS`).
async fn taker(
    s: &AppState,
    asking: &[&str],
    id: &str,
    media_types: &[&str],
) -> Result<Arc<Plugin>, (StatusCode, String)> {
    let mut taking = None;
    for t in media_types {
        let serving =
            crate::broker::serving(s, asking, service::REQUEST, &Types::one(t), None).await.map_err(|_| {
                (StatusCode::SERVICE_UNAVAILABLE, "the provider order can't be read: see the server log".to_owned())
            })?;
        if let Some((_, why)) = serving.unready.iter().find(|(p, _)| p.manifest.id == id) {
            return Err((StatusCode::CONFLICT, format!("{id}: {why}")));
        }
        let Some(p) = serving.ready.into_iter().find(|p| p.manifest.id == id) else {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("no plugin {id} taking requests for {t}")));
        };
        taking = Some(p);
    }
    taking.ok_or_else(|| (StatusCode::UNPROCESSABLE_ENTITY, format!("no items to ask {id} about")))
}

/// A user may not request what they couldn't see: that answers as if the
/// item weren't there.
fn not_here(p: &Plugin, item: &ItemRef) -> Response {
    error(StatusCode::UNPROCESSABLE_ENTITY, format!("{}: no {} {} here", p.manifest.id, item.media_type, item.item_id))
}
