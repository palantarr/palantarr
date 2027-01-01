//! Plugins' file sets between a server and the devices that follow it. A
//! server hands them over (`GET`/`POST
//! /api/v1/file-sets/{plugin}/{set}/state/{path}`, and
//! `…/files/{path}`), of the plugins it has for devices, as approved there,
//! to who may keep things offline. A device fetches them from there alone,
//! never from the address the plugin declares, and holds them to the size
//! and digest its own copy of the plugin does.
//!
//! What's kept with an item ([`have`]) goes with the last one needing it.

use std::{path::Path, time::Duration};

use axum::{
    Json, Router,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_sdk::{Manifest, NeededFile, SetFile, SetFileState, http::encode_component as enc};
use reqwest::Method;

use super::{Asked, Kept, allowed, fetches_grant, handed};
use crate::{
    api::{AppState, error},
    follow::Follow,
    program_downloads::{self, Pin},
    programs::Refused,
    users::{Can, ToKeepOffline},
};

const AT: &str = "/api/v1/file-sets";
/// How often it's asked how far a file being fetched has got.
const EVERY: Duration = Duration::from_millis(500);
/// How long the server may take to fetch one itself.
const FETCHING: Duration = Duration::from_secs(30 * 60);
/// The most its answer about one may hold.
const STATE_MAX: usize = 64 << 10;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(&format!("{AT}/{{plugin}}/{{set}}/state/{{*path}}"), get(state).post(fetch))
        .route(&format!("{AT}/{{plugin}}/{{set}}/files/{{*path}}"), get(read))
}

// --- Handing them over ---

type At = UrlPath<(String, String, String)>;

/// The file asked for, of a plugin `user` is shown that's for devices.
async fn asked(s: &AppState, user: &crate::auth::User, at: &(String, String, String)) -> Result<Asked, Refused> {
    let (plugin, set, path) = at;
    let shown = crate::frontends::plugins_shown(s, user).await.map_err(Box::new)?;
    let found = s.registry.find(plugin).filter(|p| p.manifest.on_devices.takes_it() && shown(&p.manifest));
    let p = found
        .ok_or_else(|| Box::new(error(StatusCode::NOT_FOUND, format!("there's no plugin {plugin} for a device"))))?;
    allowed(s, &p.manifest, set, path).await
}

async fn state(Can(user, _): Can<ToKeepOffline>, State(s): State<AppState>, UrlPath(at): At) -> Response {
    match asked(&s, &user, &at).await {
        Ok(a) => Json(a.kept.state(&a.file, &a.at).await).into_response(),
        Err(refused) => *refused,
    }
}

async fn fetch(Can(user, _): Can<ToKeepOffline>, State(s): State<AppState>, UrlPath(at): At) -> Response {
    match asked(&s, &user, &at).await {
        Ok(a) => Json(a.fetched().await).into_response(),
        Err(refused) => *refused,
    }
}

async fn read(
    Can(user, _): Can<ToKeepOffline>,
    State(s): State<AppState>,
    UrlPath(at): At,
    headers: HeaderMap,
) -> Response {
    match asked(&s, &user, &at).await {
        Ok(a) => handed(&a, &headers).await,
        Err(refused) => *refused,
    }
}

// --- Having them, on a device ---

/// Where a device has one from: the server it follows, by its place there.
#[derive(Clone)]
pub(super) struct There {
    f: Follow,
    /// The plugin, the set and the file's path.
    of: [String; 3],
}

impl There {
    pub(super) fn new(f: &Follow, plugin: &str, set: &str, path: &str) -> There {
        There { f: f.clone(), of: [plugin, set, path].map(str::to_owned) }
    }

    fn url(&self, what: &str) -> String {
        let [plugin, set, path] = &self.of;
        let path: Vec<_> = path.split('/').map(enc).collect();
        format!("{AT}/{}/{}/{what}/{}", enc(plugin), enc(set), path.join("/"))
    }

    async fn state(&self, method: Method) -> Result<SetFileState, String> {
        let r = self.f.send(self.f.call(method, &self.url("state"))).await?;
        if !r.status().is_success() {
            return Err(format!("{}: {}", self.f.host(), crate::body::refusal(r).await.error));
        }
        crate::body::json(r, STATE_MAX).await.map_err(|e| format!("{}: {e}", self.f.server))
    }

    /// `file` had from there to `part`, once that server has it.
    pub(super) async fn fetched(&self, file: &SetFile, part: &Path, got: &(dyn Fn(u64) + Sync)) -> Result<u64, String> {
        let since = tokio::time::Instant::now();
        let mut state = self.state(Method::POST).await?;
        while !state.held {
            if !state.fetching || since.elapsed() > FETCHING {
                let why = state.failed.unwrap_or_else(|| "it stopped fetching it".into());
                return Err(format!("{} couldn't fetch it: {why}", self.f.host()));
            }
            tokio::time::sleep(EVERY).await;
            state = self.state(Method::GET).await?;
        }
        if state.size != file.size {
            return Err(format!("{} has another version of it", self.f.host()));
        }
        let coming = self.f.get_file(&self.url("files")).await?;
        let pin = Pin { url: "", sha256: &file.sha256, size: Some(file.size) };
        program_downloads::taken(coming, pin, part, got).await
    }
}

/// `needed` of the plugin of `m`, here once this answers: its digest and
/// size. `got` is told how much of it there is, as it comes.
pub(crate) async fn have(
    s: &AppState,
    m: &Manifest,
    needed: &NeededFile,
    got: impl Fn(&SetFileState) + Send + Sync,
) -> Result<(String, u64), String> {
    let asked = match allowed(s, m, &needed.set, &needed.path).await {
        Ok(asked) => asked,
        Err(refused) => return Err(said(*refused).await),
    };
    let mut state = asked.fetched().await;
    while !state.held {
        if !state.fetching {
            return Err(state.failed.unwrap_or_else(|| "it's no longer wanted".into()));
        }
        got(&state);
        tokio::time::sleep(EVERY / 5).await;
        state = asked.kept.state(&asked.file, &asked.at).await;
    }
    Ok((asked.file.sha256, asked.file.size))
}

/// What a refusal says.
async fn said(refused: Response) -> String {
    let status = refused.status();
    // told: the refusal, by its status.
    let bytes = axum::body::to_bytes(refused.into_body(), STATE_MAX).await.unwrap_or_default();
    serde_json::from_slice::<palantarr_sdk::ErrorBody>(&bytes).map_or_else(|_| status.to_string(), |e| e.error)
}

/// Whether `plugin`'s `set` was never decided on here: on a device,
/// its server's to approve.
pub(super) async fn undecided(s: &AppState, plugin: &str, set: &str) -> bool {
    matches!(s.store.grant(plugin, &fetches_grant(set)).await, Ok(None))
}

/// Lets go the file of this digest, had from the server followed.
pub(crate) async fn let_go(s: &AppState, plugin: &str, set: &str, sha256: &str) {
    if s.follows.is_none() || !undecided(s, plugin, set).await {
        return;
    }
    if let Some(kept) = &s.file_sets.0 {
        let sha256 = sha256.to_owned();
        Kept::remove(kept, &kept.dir.join(plugin).join(set), move |name| name == sha256).await;
    }
}
