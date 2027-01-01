//! Each service's providers in an admin's order, best first, each switched
//! on or off. An offer's priority is only the default order: providers the
//! admin hasn't placed follow it, on if they have the deployment's word or
//! palantarr installed them (see `AppState::admitted`), and off otherwise.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{self, get},
};
use palantarr_api::{ProviderPref, ProviderView};
use palantarr_sdk::Failure;

use crate::{
    api::{AppState, error},
    registry::Plugin,
    sent::Sent,
    users::{Can, ToBrowse, ToManagePlugins},
};

/// The UI's: what's on, each service's providers and the plugins offering
/// none ([`crate::switches`]).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/providers/{service}", get(list).put(put))
        .route("/api/v1/plugins/{plugin}/switch", routing::put(crate::switches::put))
}

fn key(service: &str) -> String {
    format!("providers:{service}")
}

/// The admin's order for `service`: none placed if there's none kept.
pub(crate) async fn prefs(s: &AppState, service: &str) -> palantarr_store::Result<Vec<ProviderPref>> {
    Ok(s.store.instance_setting_as(&key(service)).await?.unwrap_or_default())
}

/// `providers` (in their default order) as the admin placed them, each
/// with whether it's on: one the admin hasn't placed, if it's `admitted`.
fn arrange(
    prefs: &[ProviderPref],
    mut providers: Vec<Arc<Plugin>>,
    admitted: impl Fn(&Plugin) -> bool,
) -> Vec<(Arc<Plugin>, bool)> {
    let mut out = Vec::with_capacity(providers.len());
    for pref in prefs {
        if let Some(pos) = providers.iter().position(|p| p.manifest.id == pref.plugin) {
            out.push((providers.remove(pos), pref.enabled));
        }
    }
    out.extend(providers.into_iter().map(|p| {
        let on = admitted(&p);
        (p, on)
    }));
    out
}

/// `providers` of `service` in the admin's order, those switched off left
/// out. While the order can't be read none is asked: each is a failure
/// saying so, rather than one the admin switched off asked again.
pub async fn ordered(
    s: &AppState,
    service: &str,
    providers: Vec<Arc<Plugin>>,
) -> Result<Vec<Arc<Plugin>>, Vec<Failure>> {
    match prefs(s, service).await {
        Ok(prefs) => Ok(arrange(&prefs, providers, |p| s.admitted(p))
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(p, _)| p)
            .collect()),
        Err(e) => {
            tracing::error!(error = %e, %service, "the provider order can't be read: none asked");
            let why = format!("the provider order for {service} can't be read: see the server log");
            Err(providers.iter().map(|p| Failure::new(p.manifest.id.clone(), why.clone())).collect())
        }
    }
}

/// Every live provider of `service`, in the admin's order, each with
/// whether it's on.
pub async fn all(s: &AppState, service: &str) -> palantarr_store::Result<Vec<(Arc<Plugin>, bool)>> {
    let live = crate::broker::select_providers(s.registry.live(), &[], service, &crate::broker::Types::All, None);
    Ok(arrange(&prefs(s, service).await?, live, |p| s.admitted(p)))
}

/// `GET /api/v1/providers/{service}`: its live providers, in order.
pub async fn list(_: Can<ToBrowse>, State(s): State<AppState>, Path(service): Path<String>) -> Response {
    match all(&s, &service).await {
        Ok(all) => Json(
            all.into_iter()
                .map(|(p, enabled)| ProviderView {
                    plugin: p.manifest.id.clone(),
                    name: p.manifest.name.clone(),
                    enabled,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, %service, "the provider order can't be read");
            error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
        }
    }
}

/// `PUT /api/v1/providers/{service}` (admins): replaces its order and switches.
pub async fn put(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(service): Path<String>,
    Sent(prefs): Sent<Vec<ProviderPref>>,
) -> Response {
    if !palantarr_sdk::is_capability_name(&service) {
        return error(StatusCode::BAD_REQUEST, "not a service's name");
    }
    if let Some(p) = prefs.iter().find(|p| !palantarr_sdk::is_id(&p.plugin)) {
        return error(StatusCode::BAD_REQUEST, format!("{:?} isn't a plugin's id", p.plugin));
    }
    let mut seen = std::collections::HashSet::new();
    let prefs: Vec<ProviderPref> = prefs.into_iter().filter(|p| seen.insert(p.plugin.clone())).collect();
    let val = serde_json::to_value(&prefs).unwrap_or_default();
    if let Err(e) = s.store.put_instance_setting(&key(&service), &val).await {
        tracing::error!(error = %e, "couldn't save the provider order");
        return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
    }
    if service == palantarr_sdk::service::ARTWORK {
        s.artwork_cache.clear();
    }
    let order: Vec<String> =
        prefs.iter().map(|p| format!("{}{}", p.plugin, if p.enabled { "" } else { " (off)" })).collect();
    crate::telemetry::audit(&admin.id, "providers", "service", &service, &format!("order=[{}]", order.join(",")));
    tracing::info!(by = %admin.id, %service, count = prefs.len(), "provider order updated");
    list(Can(admin, std::marker::PhantomData), State(s), Path(service)).await
}
