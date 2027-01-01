//! Writes from this app only. A visitor's browser sends another site's form
//! or `fetch` here too (with no login, as the one default user; with one,
//! with their cookie when it can), but it says where the request comes
//! from: `Sec-Fetch-Site`, or at least `Origin`. A write from anywhere but
//! this app's own pages, or the desktop and mobile apps, is refused. A
//! client that isn't a browser says neither, and isn't a visitor's.
//! A plugin's app is held to the same, reads too: what its GETs do is the
//! plugin's code, and only this app's pages call it. So are the reads that
//! do something: opening a viewer (its plugin's code) and the Doctor (it
//! asks every plugin).
//!
//! A body is JSON: a form (`text/plain`, urlencoded, multipart) is what a
//! page can send another site without asking, so none is taken for one,
//! nor a request saying it's one, with a body or without.

use axum::{
    extract::Request,
    http::{HeaderMap, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::api::{APP_ORIGINS, error};

/// Whether a write with these headers comes from this app.
fn from_this_app(h: &HeaderMap) -> bool {
    let get = |name| h.get(name).and_then(|v| v.to_str().ok());
    let origin = get(header::ORIGIN.as_str());
    if origin.is_some_and(|o| APP_ORIGINS.contains(&o)) {
        return true;
    }
    if let Some(site) = get("sec-fetch-site") {
        return matches!(site, "same-origin" | "none");
    }
    match origin {
        // A browser without `Sec-Fetch-Site`: its origin is ours, name and
        // port (an origin's scheme's default where either leaves it out).
        Some(origin) => get(header::HOST.as_str()).is_some_and(|host| same_origin(origin, host)),
        None => true,
    }
}

/// Whether `origin` is the site at `host` (a `Host` header).
fn same_origin(origin: &str, host: &str) -> bool {
    let (Ok(origin), Ok(host)) = (origin.parse::<axum::http::Uri>(), host.parse::<axum::http::uri::Authority>()) else {
        return false;
    };
    let default = match origin.scheme_str() {
        Some("http") => 80,
        Some("https") => 443,
        _ => return false,
    };
    origin.host().is_some_and(|name| name.eq_ignore_ascii_case(host.host()))
        && origin.port_u16().unwrap_or(default) == host.port_u16().unwrap_or(default)
}

/// Whether what's written to `path` is a user's own bytes.
fn takes_bytes(path: &str) -> bool {
    path.starts_with(crate::user_files::SYNCED) || path == crate::my_data::UPLOAD
}

/// Whether a request's body, if it has one or says what it is, is JSON; or,
/// to a user's `files`, bytes that say they are. No form can send either.
fn body_expected(h: &HeaderMap, files: bool) -> bool {
    let sized = h.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    let has_body = sized.is_some_and(|n| n > 0) || (sized.is_none() && h.contains_key(header::TRANSFER_ENCODING));
    let Some(kind) = h.get(header::CONTENT_TYPE) else {
        return !has_body;
    };
    let kind = kind.to_str().unwrap_or_default();
    let essence = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    (files && essence == "application/octet-stream")
        || essence == "application/json"
        || (essence.starts_with("application/") && essence.ends_with("+json"))
}

/// Whether a read of `path` does something: a call to a plugin's app,
/// opening a viewer, or the Doctor.
fn does_something(path: &str) -> bool {
    let plugin_app = path
        .strip_prefix("/api/v1/plugins/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(_, rest)| rest.starts_with("app/"));
    plugin_app || path.starts_with("/api/v1/viewers/") || path == "/api/v1/doctor"
}

/// Refuses a write, or a read that does something, from another site, and
/// a body that isn't JSON.
pub async fn guard(req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        if *req.method() != Method::OPTIONS && does_something(req.uri().path()) && !from_this_app(req.headers()) {
            tracing::warn!(path = %req.uri().path(), "refused a read that does something, from another site");
            return error(StatusCode::FORBIDDEN, "a read that does something, from another site").into_response();
        }
        return next.run(req).await;
    }
    if !from_this_app(req.headers()) {
        tracing::warn!(method = %req.method(), path = %req.uri().path(), "refused a write from another site");
        return error(StatusCode::FORBIDDEN, "a write from another site").into_response();
    }
    if !body_expected(req.headers(), takes_bytes(req.uri().path())) {
        return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "a body is JSON (Content-Type: application/json)")
            .into_response();
    }
    next.run(req).await
}
