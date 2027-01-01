//! The modules of the plugins a device runs itself, or its user may install
//! there ([`Manifest::on_devices`]), for a device keeping a copy of this server:
//! which there are, each by its digest and size (`GET /api/v1/modules`),
//! and one of them (`GET /api/v1/modules/{plugin}`). For who may keep
//! things offline, and, of a user locked to a frontend, those it lists.
//!
//! A plugin in the server's own host: the module it runs. One elsewhere
//! serves its own (`GET /v1/module`). One with none isn't offered, nor is
//! one that's off here.
//!
//! [`Manifest::on_devices`]: palantarr_sdk::Manifest::on_devices

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_api::{DeviceModule, DeviceModules};
use palantarr_sdk::{API_VERSION, http::encode_component as enc};
use reqwest::Method;

use crate::{
    api::{AppState, error},
    body::{CallFailed, WASM_MAX},
    broker::on,
    registry::Plugin,
    users::{Can, ToKeepOffline},
};

/// Where they're listed.
pub(crate) const MODULES: &str = "/api/v1/modules";
/// How long a plugin has to say what its module is.
const SAYING: Duration = Duration::from_secs(10);
/// How long one has to hand it over.
const HANDING: Duration = Duration::from_secs(60);

pub fn routes() -> Router<AppState> {
    Router::new().route(MODULES, get(list)).route("/api/v1/modules/{plugin}", get(module))
}

/// Where `plugin`'s is, on a server.
pub(crate) fn path(plugin: &str) -> String {
    format!("{MODULES}/{}", enc(plugin))
}

/// A module, by its digest (hex) and size.
struct Known {
    sha256: String,
    size: u64,
}

async fn list(Can(user, _): Can<ToKeepOffline>, State(s): State<AppState>) -> Response {
    let shown = match crate::frontends::plugins_shown(&s, &user).await {
        Ok(shown) => shown,
        Err(refused) => return refused,
    };
    let theirs: Vec<_> =
        on(&s).await.into_iter().filter(|p| p.manifest.on_devices.takes_it() && shown(&p.manifest)).collect();
    let known = futures::future::join_all(theirs.iter().map(|p| known(&s, p))).await;
    let mut answer = DeviceModules::default();
    for (p, known) in theirs.iter().zip(known) {
        let m = &p.manifest;
        match known {
            Ok(Some(known)) => answer.modules.push(DeviceModule {
                plugin: m.id.clone(),
                name: m.name.clone(),
                version: m.version.clone(),
                sha256: known.sha256,
                size_bytes: known.size,
                on_devices: m.on_devices,
            }),
            Ok(None) => tracing::debug!(plugin = %m.id, "for devices, but it has no module here: not offered"),
            Err(e) => {
                tracing::warn!(plugin = %m.id, error = %e, "a plugin for devices didn't say what its module is");
                answer.failures.push(e.of(m.id.clone()));
            }
        }
    }
    Json(answer).into_response()
}

async fn module(Can(user, _): Can<ToKeepOffline>, State(s): State<AppState>, Path(plugin): Path<String>) -> Response {
    let shown = match crate::frontends::plugins_shown(&s, &user).await {
        Ok(shown) => shown,
        Err(refused) => return refused,
    };
    let none = || error(StatusCode::NOT_FOUND, format!("{plugin} has no module for a device"));
    let theirs = |p: &Arc<Plugin>| p.manifest.id == plugin && p.manifest.on_devices.takes_it() && shown(&p.manifest);
    let Some(p) = on(&s).await.into_iter().find(theirs) else {
        return none();
    };
    match bytes(&s, &p).await {
        Ok(Some(bytes)) => handed(bytes),
        Ok(None) => none(),
        Err(e) => {
            tracing::warn!(%plugin, error = %e, "a plugin's module couldn't be handed over");
            error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}"))
        }
    }
}

/// A module as it's answered: never run or shown by a browser.
fn handed(bytes: Vec<u8>) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/wasm")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CONTENT_DISPOSITION, "attachment")
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::ETAG, palantarr_sdk::http::digest_tag(&bytes))
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// What `p`'s module is, if it has one.
async fn known(s: &AppState, p: &Plugin) -> Result<Option<Known>, CallFailed> {
    if let Some(hosted) = s.host.module(&p.manifest.id).await {
        let Some(file) = hosted.file else { return Ok(None) };
        let size = tokio::fs::metadata(&file).await.map_err(|e| format!("its module's file: {e}"))?.len();
        return Ok(Some(Known { sha256: hosted.sha256, size }));
    }
    let Some(r) = asked(s, p, Method::HEAD, SAYING).await? else { return Ok(None) };
    said(r.headers())
        .map(Some)
        .ok_or_else(|| "its module's tag isn't its digest, or its size isn't said".to_owned().into())
}

/// The digest and size an answer's headers say.
fn said(headers: &HeaderMap) -> Option<Known> {
    let text = |name| headers.get(name)?.to_str().ok();
    let sha256 = text(header::ETAG)?.trim_matches('"').strip_prefix("sha256:")?;
    let whole = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let size = text(header::CONTENT_LENGTH)?.parse().ok()?;
    whole.then(|| Known { sha256: sha256.to_ascii_lowercase(), size })
}

/// `p`'s module, if it has one.
async fn bytes(s: &AppState, p: &Plugin) -> Result<Option<Vec<u8>>, CallFailed> {
    if let Some(hosted) = s.host.module(&p.manifest.id).await {
        let Some(file) = hosted.file else { return Ok(None) };
        return Ok(Some(tokio::fs::read(&file).await.map_err(|e| format!("its module's file: {e}"))?));
    }
    let Some(r) = asked(s, p, Method::GET, HANDING).await? else { return Ok(None) };
    Ok(Some(crate::body::read(r, WASM_MAX).await?))
}

/// `p`'s answer about its module; none when it has none (or doesn't know
/// the question).
async fn asked(
    s: &AppState,
    p: &Plugin,
    method: Method,
    wait: Duration,
) -> Result<Option<reqwest::Response>, CallFailed> {
    let url = format!("{}/{API_VERSION}/module", p.url.trim_end_matches('/'));
    let r = p.call(s.registry.http(), method, &url).timeout(wait).send().await.map_err(CallFailed::unreached)?;
    match r.status() {
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::METHOD_NOT_ALLOWED => Ok(None),
        status if status.is_success() => Ok(Some(r)),
        _ => Err(crate::body::refusal(r).await),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_is_known_by_a_whole_digest_and_its_size() {
        let headers = |tag: &str, length: Option<&str>| {
            let mut h = HeaderMap::new();
            h.insert(header::ETAG, tag.parse().unwrap());
            if let Some(length) = length {
                h.insert(header::CONTENT_LENGTH, length.parse().unwrap());
            }
            h
        };
        let digest = "AB".repeat(32);
        let known = said(&headers(&format!("\"sha256:{digest}\""), Some("12"))).unwrap();
        assert_eq!((known.sha256, known.size), (digest.to_lowercase(), 12));
        assert!(said(&headers("\"0123456789abcdef\"", Some("12"))).is_none(), "another kind of tag");
        assert!(said(&headers("\"sha256:abc\"", Some("12"))).is_none(), "cut short");
        assert!(said(&headers(&format!("\"sha256:{digest}\""), None)).is_none(), "no size");
    }
}
