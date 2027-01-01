//! Custom frontends (portals), with plugin-provided premade defaults: a
//! profile of the app for some people.
//!
//! One generic mechanism for dedicated, stripped-down frontends (`/f/<slug>`):
//! - Admins can enable or clone premade frontends declared in any live
//!   plugin's `Manifest::frontends`, or compose their own from any views and
//!   widgets ([`admin`]).
//! - Per-group lock-in binds non-admin members of a group to a specific
//!   frontend; the server enforces scope on UI API routes ([`scope`]) so
//!   out-of-scope endpoints return `403 Forbidden` (never CSS-only hiding).
//! - One may be of some media types alone. Who asks through it, or is locked
//!   to it, is shown those ([`types_for`]): every merged view, download and
//!   event, and every plugin acting for them, is narrowed where the policies
//!   are asked (`policy::verdicts_of`), never by hiding.
//! - A device keeping a copy of a server opens its user's frontend there from
//!   its definition as last seen (`followed::frontend`), offline too.

mod admin;
mod scope;
mod show;

use std::collections::BTreeSet;

use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post, put},
};
use palantarr_api::{CustomFrontend, GroupFrontendLock};
use palantarr_sdk::FillKind;
use serde::{Deserialize, Serialize};

pub use self::scope::scope_middleware;
use self::scope::{Scope, asked_through};
pub(crate) use self::show::shown_to;
use crate::{
    api::{AppState, error},
    auth::User,
    broker::Types,
};

/// `/api/v1/frontends...`, and a public one's `/api/v1/public/frontends/{slug}/...`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/frontends", get(admin::list).post(admin::create))
        .route("/api/v1/frontends/locks", put(admin::set_locks))
        .route("/api/v1/frontends/premade/{plugin}/{id}", post(admin::enable_premade))
        .route("/api/v1/frontends/{slug}", get(show::definition).put(admin::update).delete(admin::delete))
        .route("/api/v1/frontends/{slug}/bootstrap", get(show::bootstrap))
        .route("/api/v1/public/frontends/{slug}/bootstrap", get(show::public_bootstrap))
        .route("/api/v1/public/frontends/{slug}/ui/{plugin}/{*path}", get(show::public_ui_file))
        .route("/api/v1/public/frontends/{slug}/app/{plugin}/{*path}", get(show::public_app))
        .route("/api/v1/public/frontends/{slug}/fills/{plugin}/{id}", get(show::public_fill_data))
}

/// `instance_settings` key holding persisted custom frontends and group locks.
pub const FRONTENDS_KEY: &str = "custom_frontends";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct StoredFrontends {
    #[serde(default)]
    frontends: Vec<CustomFrontend>,
    #[serde(default)]
    locks: Vec<GroupFrontendLock>,
}

async fn read_stored(store: &palantarr_store::Store) -> Result<StoredFrontends, String> {
    store.instance_setting_as(FRONTENDS_KEY).await.map(Option::unwrap_or_default).map_err(|e| e.to_string())
}

/// The frontends and locks kept; a failure logged, answered as one.
#[allow(clippy::result_large_err)]
async fn load_stored(store: &palantarr_store::Store) -> Result<StoredFrontends, Response> {
    read_stored(store).await.map_err(|e| {
        tracing::error!(error = %e, "frontends read failed");
        error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
    })
}

/// A change refused: its status and why.
type Refusal = (StatusCode, String);

/// Reads, changes and keeps the frontends and locks as one: changes at
/// once queue, and none writes over another's. A refusal from `change`
/// keeps nothing and is answered; a failure logged, answered as one.
#[allow(clippy::result_large_err)]
async fn change_stored<T>(
    store: &palantarr_store::Store,
    change: impl FnOnce(&mut StoredFrontends) -> Result<T, Refusal>,
) -> Result<T, Response> {
    match store.update_instance_setting_as(FRONTENDS_KEY, change).await {
        Ok(changed) => changed.map_err(|(status, why)| error(status, why)),
        Err(e) => {
            tracing::error!(error = %e, "frontends write failed");
            Err(error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log"))
        }
    }
}

/// The enabled frontend `slug`, if `user` may use it: `missing` if there
/// is none. On a device, one of the server it follows is the user's there,
/// as last seen.
#[allow(clippy::result_large_err)]
async fn open_to(
    s: &AppState,
    user: &User,
    slug: &str,
    missing: impl FnOnce() -> Response,
) -> Result<CustomFrontend, Response> {
    let stored = load_stored(&s.store).await?;
    let Some(fe) = stored.frontends.into_iter().find(|f| f.slug == slug && f.enabled) else {
        return crate::followed::frontend(s, user).await.filter(|fe| fe.slug == slug).ok_or_else(missing);
    };
    if !user_allowed(user, &fe) {
        return Err(error(StatusCode::FORBIDDEN, format!("you do not have access to frontend {slug:?}")));
    }
    Ok(fe)
}

fn user_allowed(user: &User, frontend: &CustomFrontend) -> bool {
    if user.may("manage_plugins") || frontend.allowed_groups.is_empty() {
        return true;
    }
    frontend.allowed_groups.iter().any(|g| g.eq_ignore_ascii_case(&user.group))
}

/// The frontend `user` is locked to: their group's, if it's enabled and
/// they may use it, and they are not an admin. Locks that can't be read
/// refuse (503): never unlocked by a failure.
#[allow(clippy::result_large_err)]
pub async fn locked_frontend(s: &AppState, user: &User) -> Result<Option<CustomFrontend>, Response> {
    if user.may("manage_plugins") || user.group.is_empty() {
        return Ok(None);
    }
    let stored = read_stored(&s.store).await.map_err(|e| {
        tracing::error!(error = %e, user = %user.id, "frontend locks unreadable: refused");
        error(StatusCode::SERVICE_UNAVAILABLE, "frontend locks can't be read: see the server log")
    })?;
    let Some(lock) = stored.locks.into_iter().find(|l| l.group.eq_ignore_ascii_case(&user.group)) else {
        return Ok(None);
    };
    let fe = stored.frontends.into_iter().find(|f| f.slug == lock.frontend_slug && f.enabled);
    Ok(fe.filter(|fe| user_allowed(user, fe)))
}

/// The slug of the frontend `user` is locked to (`locked_frontend`).
#[allow(clippy::result_large_err)]
pub async fn locked_frontend_for(s: &AppState, user: &User) -> Result<Option<String>, Response> {
    Ok(locked_frontend(s, user).await?.map(|fe| fe.slug))
}

/// The media types `user` is shown, asking with `headers`: those of the
/// frontend they're locked to, else of the one they ask through. One they
/// can't open narrows nothing here: [`scope_middleware`] refuses the call.
#[allow(clippy::result_large_err)]
pub async fn types_for(s: &AppState, user: &User, headers: &HeaderMap) -> Result<Types, Response> {
    let mut fe = locked_frontend(s, user).await?;
    if let (None, Some(slug)) = (&fe, asked_through(headers)) {
        fe = open_to(s, user, &slug, || error(StatusCode::FORBIDDEN, "no such frontend")).await.ok(); // told: by scope_middleware, refusing the call
    }
    Ok(fe.map(|fe| Types::listed(&fe.media_types)).unwrap_or_default())
}

/// Whether the plugin of `manifest` is listed for `user`, by the frontend
/// they're locked to: every one, when they aren't.
#[allow(clippy::result_large_err)]
pub(crate) async fn plugins_shown(
    s: &AppState,
    user: &User,
) -> Result<impl Fn(&palantarr_sdk::Manifest) -> bool + use<>, Response> {
    let locked = match locked_frontend(s, user).await? {
        Some(fe) => Some((Scope::of(s, user, &fe).await, fe)),
        None => None,
    };
    Ok(move |m: &palantarr_sdk::Manifest| locked.as_ref().is_none_or(|(scope, fe)| scope.lists(fe, m)))
}

/// Returns every currently enabled custom frontend with `public: true` (for Doctor).
pub async fn public_frontends(store: &palantarr_store::Store) -> Result<Vec<CustomFrontend>, String> {
    let stored = read_stored(store).await?;
    Ok(stored.frontends.into_iter().filter(|f| f.enabled && f.public).collect())
}

pub fn frontend_has_plugin(fe: &CustomFrontend, plugin: &str) -> bool {
    fe.views.iter().any(|v| v.plugin == plugin) || fe.widgets.iter().any(|w| w.plugin == plugin)
}

fn theme_plugin_ids(s: &AppState) -> BTreeSet<String> {
    s.registry
        .live()
        .into_iter()
        .filter(|p| {
            p.manifest.fills.iter().any(|f| f.slot == "shell.theme" && f.content.kind() == FillKind::Stylesheet)
        })
        .map(|p| p.manifest.id.clone())
        .collect()
}

/// Takes the group `group`, removed, out of the frontends and locks naming
/// it. A frontend open to it alone is left to the admins: an empty list
/// would open it to everyone.
#[allow(clippy::result_large_err)]
pub(crate) async fn forget_group(s: &AppState, group: &str) -> Result<(), Response> {
    change_stored(&s.store, |stored| {
        stored.locks.retain(|l| !l.group.eq_ignore_ascii_case(group));
        for fe in &mut stored.frontends {
            let named = fe.allowed_groups.len();
            fe.allowed_groups.retain(|g| !g.eq_ignore_ascii_case(group));
            if fe.allowed_groups.is_empty() && named > 0 {
                fe.allowed_groups.push("admin".into());
            }
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    pub(super) fn a_frontend(allow_search: bool) -> CustomFrontend {
        serde_json::from_value(json!({
            "slug": "desk", "name": "Desk", "allow_search": allow_search,
            "views": [{ "plugin": "calendar", "view": "main" }],
            "widgets": [{ "plugin": "stats", "widget": "count", "w": 2, "h": 1 }]
        }))
        .unwrap()
    }
}
