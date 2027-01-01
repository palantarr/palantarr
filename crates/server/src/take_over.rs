//! A plugin taking over what another kept, once an admin says so: only from
//! one its manifest names (`Manifest::replaces`), and only once that one
//! has stopped, so nothing is written behind it. Settings, secrets and
//! approvals stay the other's: they were given to it.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use palantarr_api::{ReplacedPlugin, ReplacedPlugins};
use palantarr_store::take_over::CantTakeOver;

use crate::{
    api::{AppState, error},
    users::{Can, ToManagePlugins, store_failed},
};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/plugins/{id}/replaces", get(list))
        .route("/api/v1/plugins/{id}/replaces/{plugin}", post(take_over))
}

/// The plugins `id` replaces that keep something.
async fn replaced(s: &AppState, id: &str) -> palantarr_store::Result<Vec<ReplacedPlugin>> {
    // A device's plugins and documents come from the server it follows:
    // that's where one takes over.
    let Some(p) = s.registry.find(id).filter(|_| s.follows.is_none()) else { return Ok(vec![]) };
    if p.manifest.replaces.is_empty() {
        return Ok(vec![]);
    }
    let known = s.store.known_plugins().await?;
    let mut plugins = vec![];
    for plugin in &p.manifest.replaces {
        let documents = s.store.documents_kept(plugin).await?;
        if documents > 0 {
            let name = known.iter().find(|k| k.id == *plugin).map_or(plugin, |k| &k.name).clone();
            plugins.push(ReplacedPlugin {
                plugin: plugin.clone(),
                name,
                documents,
                running: s.registry.running(plugin),
            });
        }
    }
    Ok(plugins)
}

/// `GET /api/v1/plugins/{id}/replaces`: what it can take over.
async fn list(_: Can<ToManagePlugins>, State(s): State<AppState>, Path(id): Path<String>) -> Response {
    match replaced(&s, &id).await {
        Ok(plugins) => Json(ReplacedPlugins { plugins }).into_response(),
        Err(e) => store_failed(e),
    }
}

/// `POST /api/v1/plugins/{id}/replaces/{plugin}`: it takes over all that
/// `plugin` keeps, or nothing.
async fn take_over(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path((id, plugin)): Path<(String, String)>,
) -> Response {
    let from = match replaced(&s, &id).await {
        Ok(plugins) => plugins.into_iter().find(|r| r.plugin == plugin),
        Err(e) => return store_failed(e),
    };
    let (Some(to), Some(from)) = (s.registry.find(&id), from) else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{id} has nothing of {plugin}'s to take over"));
    };
    let (name, version) = (&to.manifest.name, to.manifest.data_version);
    if from.running {
        return error(StatusCode::CONFLICT, format!("{} is still running: stop it first", from.name));
    }
    let documents = match s.store.take_over(&plugin, &id, version).await {
        Ok(Ok(documents)) => documents,
        Ok(Err(CantTakeOver::Both(document))) => {
            let why = format!("{name} and {} both keep {document}, so nothing was moved", from.name);
            return error(StatusCode::CONFLICT, why);
        }
        Ok(Err(CantTakeOver::Newer(newer))) => {
            let why = format!(
                "{} wrote its data as version {newer}, and {name} reads up to version {version}: update {name} first",
                from.name
            );
            return error(StatusCode::CONFLICT, why);
        }
        Err(e) => return store_failed(e),
    };
    crate::telemetry::audit(
        &admin.id,
        "plugin.take_over",
        "plugin",
        &id,
        &format!("from={plugin} documents={documents}"),
    );
    if let Err(e) = crate::data_versions::taken_over(&s.store, &s.registry, &plugin, &id).await {
        // It's asked when it registers next: the store says it's to be.
        tracing::warn!(plugin = %id, error = %e, "a plugin that took over another's data wasn't asked to bring it forward yet");
    }
    s.changed(&plugin);
    s.changed(&id);
    Json(ReplacedPlugin { documents, ..from }).into_response()
}
