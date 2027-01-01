//! A user's settings: one JSON document the UI reads and writes (whole, or
//! a key at a time), kept per user, and exportable as a file (export and import).

use axum::{
    Json,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use palantarr_store::{ImportError, Settings, SettingsBundle};
use serde::Deserialize;

use crate::{
    api::{AppState, error},
    plugin_store::store_failed,
    users::{Can, ToBrowse, ToKeepSettings, ToManagePlugins},
};

/// Their settings; `{}` until they save any.
pub async fn get(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>) -> Response {
    match s.store.settings(&user.id).await {
        Ok(settings) => Json(settings).into_response(),
        Err(e) => store_failed(e),
    }
}

/// Replaces their settings with the object sent.
pub async fn put(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Json(settings): Json<Settings>,
) -> Response {
    match s.store.put_settings(&user.id, &settings).await {
        Ok(()) => Json(settings).into_response(),
        Err(e) => store_failed(e),
    }
}

/// Changes only the keys sent (a `null` removes one), atomically: two
/// changes at once to different keys both land. Answers the whole settings.
pub async fn patch(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Json(patch): Json<Settings>,
) -> Response {
    match s.store.patch_settings(&user.id, &patch).await {
        Ok(settings) => Json(settings).into_response(),
        Err(e) => store_failed(e),
    }
}

/// Their settings as a file to download.
pub async fn export(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>) -> Response {
    match s.store.settings(&user.id).await {
        Ok(settings) => (
            [(header::CONTENT_DISPOSITION, "attachment; filename=\"palantarr-settings.json\"")],
            Json(SettingsBundle::new(&user.id, &crate::version::version(), settings)),
        )
            .into_response(),
        Err(e) => store_failed(e),
    }
}

#[derive(Deserialize)]
pub struct ImportQuery {
    /// Make the file the whole of their settings; otherwise add only what
    /// they don't have.
    #[serde(default)]
    replace: bool,
}

/// An exported file, into the user sending it (whoever it was exported from).
pub async fn import(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Query(q): Query<ImportQuery>,
    body: String,
) -> Response {
    match s.store.import_settings(&user.id, &body, q.replace).await {
        Ok(summary) => {
            tracing::info!(user = %user.id, settings = summary.settings, replaced = summary.replaced, "settings imported");
            Json(summary).into_response()
        }
        Err(ImportError::Store(e)) => store_failed(e),
        Err(e) => error(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()),
    }
}

const HOME_DEFAULT_KEY: &str = "home_default";

/// The instance-wide default Home dashboard layout, or `null` when none is set.
pub async fn get_home_default(Can(_, _): Can<ToBrowse>, State(s): State<AppState>) -> Response {
    match s.store.instance_setting_as::<serde_json::Value>(HOME_DEFAULT_KEY).await {
        Ok(value) => Json(value).into_response(),
        Err(e) => store_failed(e),
    }
}

/// Replaces (or clears, when `null`) the instance-wide default Home layout (admins only).
pub async fn put_home_default(
    Can(user, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Json(value): Json<Option<serde_json::Value>>,
) -> Response {
    let result = match &value {
        Some(v) if !v.is_null() => s.store.put_instance_setting(HOME_DEFAULT_KEY, v).await,
        _ => s.store.delete_instance_setting(HOME_DEFAULT_KEY).await,
    };
    match result {
        Ok(()) => {
            let cleared = value.as_ref().is_none_or(serde_json::Value::is_null);
            crate::telemetry::audit(
                &user.id,
                "home.default",
                "instance",
                HOME_DEFAULT_KEY,
                &format!("cleared={cleared}"),
            );
            Json(value).into_response()
        }
        Err(e) => store_failed(e),
    }
}
