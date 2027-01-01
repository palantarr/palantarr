//! The names the UI is published on, and which a request may come in by.
//!
//! Without login, whoever reaches the UI's API is the one default user, so
//! a page rebound to it (DNS rebinding: an attacker's name, resolved to this
//! address) would be too. Such a request carries the attacker's name as its
//! `Host`; an IP address can't be rebound. So the API answers only by an
//! address, `localhost`, or a name the deployment says it's published on
//! (`PALANTARR_PUBLISHED_ON`). Behind a login the proxy decides.

use axum::{
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    api::{AppState, error},
    media_address,
};

/// `PALANTARR_PUBLISHED_ON`: comma-separated names or addresses, any case.
pub fn parse(published_on: Option<&str>) -> Vec<String> {
    published_on
        .unwrap_or_default()
        .split(',')
        .map(|on| on.trim().to_ascii_lowercase())
        .filter(|on| !on.is_empty())
        .collect()
}

/// This machine only: `localhost`, a `.localhost` name, or a loopback address.
pub fn loopback(name: &str) -> bool {
    localhost(name) || ip(name).is_some_and(|ip| ip.is_loopback())
}

fn localhost(name: &str) -> bool {
    name == "localhost" || name.ends_with(".localhost")
}

fn ip(name: &str) -> Option<std::net::IpAddr> {
    name.trim_start_matches('[').trim_end_matches(']').parse().ok()
}

/// The name in a `Host` header, without its port, in lower case.
fn name_of(host: &str) -> Option<String> {
    let authority: axum::http::uri::Authority = host.parse().ok()?;
    Some(authority.host().to_ascii_lowercase())
}

/// Whether a request that came in by `host` may be answered.
pub fn answers(host: Option<&str>, published_on: &[String]) -> bool {
    let Some(name) = host.and_then(name_of) else {
        return false;
    };
    localhost(&name) || ip(&name).is_some() || published_on.contains(&name)
}

/// Refuses, without login, a request by a name the UI isn't published on;
/// and one by the media address for anything but a grant, login or not.
pub async fn guard(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok());
    if media_address::came_by(s.media_address.address.as_deref(), host) {
        if media_address::serves(req.uri().path()) {
            return next.run(req).await;
        }
        return error(StatusCode::NOT_FOUND, "this address serves media alone");
    }
    if s.require_auth {
        return next.run(req).await;
    }
    if answers(host, &s.published_on) {
        return next.run(req).await;
    }
    tracing::warn!(host = host.unwrap_or_default(), "refused a request by a name the UI isn't published on");
    error(
        StatusCode::MISDIRECTED_REQUEST,
        "this palantarr isn't published by that name: add it to PALANTARR_PUBLISHED_ON",
    )
    .into_response()
}
