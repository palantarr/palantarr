//! Calls to a plugin for a user: who it's for, sent, traced and answered.

use std::{future::Future, time::Instant};

use palantarr_sdk::API_VERSION;
use serde::Serialize;

use super::PLUGIN_TIMEOUT;
use crate::{
    auth::{GRANT_HEADER, USER_GROUP_HEADER, USER_HEADER, USER_NAME_HEADER, USER_PERMISSIONS_HEADER, User},
    body::CallFailed,
    grants::Grants,
    registry::Plugin,
};

/// Who a call to a plugin is for: the user, and so the grant the plugin
/// gets to act for them (see `crate::grants`).
#[derive(Clone, Copy)]
pub struct Who<'a> {
    pub http: &'a reqwest::Client,
    pub user: &'a User,
    pub grants: &'a Grants,
}

impl Who<'_> {
    /// The request, with who it's for and the plugin's grant to act for them.
    fn request(self, method: reqwest::Method, p: &Plugin, path: &str) -> reqwest::RequestBuilder {
        self.request_to(method, p, &format!("{}/{API_VERSION}/{path}", p.url))
    }

    /// The same, to a URL already built (and encoded).
    pub fn request_to(self, method: reqwest::Method, p: &Plugin, url: &str) -> reqwest::RequestBuilder {
        self.stream_to(method, p, url).timeout(PLUGIN_TIMEOUT)
    }

    /// The same request with no total timeout, for a file that takes as
    /// long as it takes: the caller times its answer and each chunk.
    pub fn stream_to(self, method: reqwest::Method, p: &Plugin, url: &str) -> reqwest::RequestBuilder {
        p.call(self.http, method, url)
            .header(USER_HEADER, &self.user.id)
            .header(USER_NAME_HEADER, &self.user.name)
            .header(USER_GROUP_HEADER, &self.user.group)
            .header(USER_PERMISSIONS_HEADER, permission_list(&self.user.permissions))
            .header(GRANT_HEADER, self.grant(p))
    }

    /// The grant `p` acts for the user with: for a call a plugin made for
    /// them, with no more than it had (see `crate::grants`).
    fn grant(self, p: &Plugin) -> String {
        let ceiling = self.user.via.is_some().then_some(self.user.permissions.as_slice());
        self.grants.issue_within(&p.manifest.id, self.user, ceiling)
    }
}

/// `GET` a plugin endpoint for a user. The request is built now, so the call
/// owns everything it needs.
pub fn get<T: serde::de::DeserializeOwned, Q: Serialize>(
    who: Who,
    p: &Plugin,
    path: &str,
    query: &Q,
) -> impl Future<Output = Result<T, CallFailed>> + use<T, Q> {
    let req = who.request(reqwest::Method::GET, p, path).query(query);
    sent(p.manifest.id.clone(), crate::telemetry::path_label(path), None, req, None)
}

/// Asks a plugin for `service` (`POST /v1/capabilities/{service}`) for a
/// user.
pub fn call<T: serde::de::DeserializeOwned, B: Serialize>(
    who: Who,
    p: &Plugin,
    service: &str,
    body: &B,
) -> impl Future<Output = Result<T, CallFailed>> + use<T, B> {
    let req = capability_request(who, p, service, body);
    sent(p.manifest.id.clone(), crate::telemetry::capability_label(&p.manifest, service), None, req, None)
}

/// Asks a plugin for `service` as the server itself: for no user, so with
/// no grant to act for one.
pub fn call_as_server<T: serde::de::DeserializeOwned, B: Serialize>(
    http: &reqwest::Client,
    p: &Plugin,
    service: &str,
    body: &B,
) -> impl Future<Output = Result<T, CallFailed>> + use<T, B> {
    let url = format!("{}/{API_VERSION}/{}", p.url, capability_path(service));
    let req = p.call(http, reqwest::Method::POST, &url).json(body).timeout(PLUGIN_TIMEOUT);
    sent(p.manifest.id.clone(), crate::telemetry::capability_label(&p.manifest, service), None, req, None)
}

/// `POST` JSON to a plugin endpoint for a user.
pub fn post<T: serde::de::DeserializeOwned, B: Serialize>(
    who: Who,
    p: &Plugin,
    path: &str,
    body: &B,
) -> impl Future<Output = Result<T, CallFailed>> + use<T, B> {
    let req = who.request(reqwest::Method::POST, p, path).json(body);
    sent(p.manifest.id.clone(), crate::telemetry::path_label(path), None, req, None)
}

/// Sends `req` to `plugin`, traced and counted under `cap`; `brokered`
/// names the capability a broker call passes on, and `budget` what the
/// answers to the call it's part of may hold together.
pub(crate) async fn sent<T: serde::de::DeserializeOwned>(
    plugin: String,
    cap: String,
    brokered: Option<String>,
    req: reqwest::RequestBuilder,
    budget: Option<crate::body::Budget>,
) -> Result<T, CallFailed> {
    let answer = async move { crate::body::plugin_answer_within(req.send().await, budget.as_ref()).await };
    traced(plugin, cap, brokered, answer).await
}

/// `POST /v1/capabilities/{service}` to `p` for `who`, not sent yet.
pub(super) fn capability_request<B: Serialize>(
    who: Who,
    p: &Plugin,
    service: &str,
    body: &B,
) -> reqwest::RequestBuilder {
    who.request(reqwest::Method::POST, p, &capability_path(service)).json(body)
}

/// `capabilities/{service}`, encoded.
fn capability_path(service: &str) -> String {
    format!("capabilities/{}", palantarr_sdk::http::encode_component(service))
}

/// `call` to `plugin`, traced and counted under `cap`.
pub(super) async fn traced<T>(
    plugin: String,
    cap: String,
    brokered: Option<String>,
    call: impl Future<Output = Result<T, CallFailed>>,
) -> Result<T, CallFailed> {
    let started = Instant::now();
    let span = tracing::info_span!(
        "plugin.call",
        %plugin,
        capability = %cap,
        broker.capability = brokered,
        outcome = tracing::field::Empty,
        timed_out = tracing::field::Empty,
    );
    let res = {
        use tracing::Instrument as _;
        call.instrument(span.clone()).await
    };
    let outcome = res.as_ref().map_or_else(crate::telemetry::failed_call, |_| "ok");
    span.record("outcome", outcome);
    span.record("timed_out", outcome == "timeout");
    crate::telemetry::record_plugin_call(&plugin, &cap, outcome, started.elapsed());
    res
}

/// Permissions as the header carries them: `browse,request`.
fn permission_list(ps: &[crate::users::Permission]) -> String {
    ps.iter().map(|p| p.name()).collect::<Vec<_>>().join(",")
}
