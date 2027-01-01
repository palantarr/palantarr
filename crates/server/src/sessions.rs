//! Viewers that open as a session ([`ViewerOpen::Session`]): started, kept
//! alive and ended for a user and an item, and the stream between the
//! plugin and the app's player, passed on unread.
//!
//! A session is its user's alone, and is opened under the same permission
//! and policies as a file ([`authorize_item`]), asked again each time it's
//! kept alive. A clear no ends it. An answer that can't be had (a policy
//! that's down, the plugin itself) doesn't keep it alive: it ends when its
//! time is up, so an outage shorter than that interrupts no one, and
//! nothing runs on unchecked for longer.
//!
//! The stream is opened by a grant in its path (`/api/v1/session-grants/`),
//! as a file is ([`crate::downloads`]): the player's sandboxed frame has no
//! login. The grant is good while the session runs, and for that alone.
//!
//! Sessions are kept in memory. One a restarted server forgot ends at the
//! plugin, which isn't told it's still open.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderName, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures::future::join_all;
use palantarr_api::{OpenSession, SessionOpened};
use palantarr_sdk::{
    API_VERSION, FromPlugin, ItemRef, SESSION_ALIVE_EVERY_SECS, SESSION_ENDS_AFTER_SECS, SessionInputs, SessionPlace,
    SessionRequest, SessionStart, SessionState, ViewerOpen, http::encode_component, sync::Locked as _,
};
use tokio_util::sync::CancellationToken;

use crate::{
    api::{AppState, error},
    auth::User,
    downloads::authorize_item,
    grants::{Lease, token},
    media::{self, PLUGIN_TIMEOUT, Who},
    media_address::{self, ByQuery},
    registry::Plugin,
    sent::Sent,
    users::{Can, Needs, ToPlay},
    viewers::viewer_for,
};

/// Where a stream's grant is spent.
pub(crate) const GRANTS: &str = "/api/v1/session-grants/";

/// What a WebSocket's opening says, each way: passed on, so that the two
/// ends agree on it with each other.
const HANDSHAKE: [HeaderName; 5] = [
    header::SEC_WEBSOCKET_KEY,
    header::SEC_WEBSOCKET_VERSION,
    header::SEC_WEBSOCKET_PROTOCOL,
    header::SEC_WEBSOCKET_EXTENSIONS,
    header::SEC_WEBSOCKET_ACCEPT,
];

/// The sessions running, by the id their user knows them by.
#[derive(Clone, Default)]
pub struct Sessions {
    running: Arc<Mutex<HashMap<String, Session>>>,
}

#[derive(Clone)]
struct Session {
    /// The [`User::id`] it's for.
    user: String,
    plugin: String,
    viewer: String,
    item: FromPlugin<ItemRef>,
    /// The plugin's own id for it.
    theirs: String,
    grant: String,
    lease: Lease,
    /// Cancelled when it's over, and so whatever streams it.
    over: CancellationToken,
    /// Its newest stream's, cancelled when another is opened.
    stream: CancellationToken,
}

impl Sessions {
    fn add(&self, session: Session) -> String {
        let id = token();
        self.running.locked().insert(id.clone(), session);
        id
    }

    /// `user`'s session `id` in that viewer, while it runs.
    fn of(&self, user: &User, (plugin, viewer, id): (&str, &str, &str), now: Instant) -> Option<Session> {
        let running = self.running.locked();
        let session = running.get(id)?;
        let theirs = session.user == user.id && session.plugin == plugin && session.viewer == viewer;
        (theirs && session.lease.runs(now)).then(|| session.clone())
    }

    /// Keeps `id` alive: whether it still ran.
    fn renew(&self, id: &str, now: Instant) -> bool {
        self.running.locked().get_mut(id).is_some_and(|session| session.lease.renew(now))
    }

    /// The session `grant` streams, while it runs.
    fn granted(&self, grant: &str, now: Instant) -> Option<Session> {
        self.running.locked().values().find(|s| s.grant == grant && s.lease.runs(now)).cloned()
    }

    /// `grant`'s session has a new stream, closing the one before: what
    /// closes it, or `None` if the session is over.
    fn streaming(&self, grant: &str) -> Option<CancellationToken> {
        let mut running = self.running.locked();
        let session = running.values_mut().find(|s| s.grant == grant)?;
        session.stream.cancel();
        session.stream = session.over.child_token();
        Some(session.stream.clone())
    }

    /// Forgets `id`, closing its stream.
    fn remove(&self, id: &str) {
        if let Some(session) = self.running.locked().remove(id) {
            session.over.cancel();
        }
    }

    /// Forgets those whose time is up, closing their streams.
    fn expired(&self, now: Instant) -> Vec<Session> {
        let mut running = self.running.locked();
        let over: Vec<String> = running.iter().filter(|(_, s)| !s.lease.runs(now)).map(|(id, _)| id.clone()).collect();
        let over: Vec<Session> = over.iter().filter_map(|id| running.remove(id)).collect();
        over.iter().for_each(|session| session.over.cancel());
        over
    }
}

/// Ends the sessions not kept alive, telling their plugins.
pub async fn expire(s: &AppState) {
    let over = s.sessions.expired(s.clock().now());
    join_all(over.iter().map(|session| async move {
        tracing::info!(plugin = %session.plugin, viewer = %session.viewer, "session not kept alive: ended");
        if let Err(e) = tell_ended(s, session).await {
            tracing::warn!(plugin = %session.plugin, error = %e, "a plugin wasn't told its session ended");
        }
    }))
    .await;
}

/// `POST /api/v1/viewers/{plugin}/{viewer}/sessions`: opens an item in a
/// session viewer.
pub async fn start(
    Can(user, _): Can<ToPlay>,
    State(s): State<AppState>,
    Path((plugin, viewer)): Path<(String, String)>,
    Query(ByQuery { by }): Query<ByQuery>,
    Sent(asked): Sent<OpenSession>,
) -> Response {
    let (p, declared) = match viewer_for(&s, &user, &plugin, &viewer) {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if declared.open != ViewerOpen::Session {
        return error(StatusCode::BAD_REQUEST, format!("viewer {viewer} doesn't open as a session"));
    }
    if let Some(why) = p.unconfigured() {
        return error(StatusCode::CONFLICT, format!("{plugin}: {why}"));
    }
    if let Some(why) = asked.place.as_ref().and_then(SessionPlace::problems) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, why);
    }
    let Some(owner) = s.registry.find(&asked.item.plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {}", asked.item.plugin));
    };
    if let Err(refused) = authorize_item(&s, &user, &owner, &asked.item.item).await {
        return refused;
    }
    // A stream has no size: it's large.
    let address = match media_address::for_file(&s, &asked.item.item.media_type, None, by).await {
        Ok(address) => address,
        Err(refused) => return refused,
    };
    let request = SessionRequest {
        viewer: viewer.clone(),
        item: asked.item,
        size: asked.size,
        ends_after_secs: SESSION_ENDS_AFTER_SECS,
        place: asked.place,
    };
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let (theirs, inputs) = match media::post::<SessionStart, _>(who, &p, "sessions", &request).await {
        Ok(SessionStart::Started { id, inputs }) => (id, inputs),
        Ok(SessionStart::Full { message }) => return Json(SessionOpened::Full { message }).into_response(),
        Ok(SessionStart::Unknown) => {
            return error(StatusCode::BAD_GATEWAY, format!("{plugin}: an answer this server doesn't know"));
        }
        Err(e) => return error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    };
    let mut opened = started(&s, &user, request, (plugin, theirs), inputs);
    if let (SessionOpened::Started { url, .. }, Some(address)) = (&mut opened, address) {
        // The address as a WebSocket's: http is ws, and https wss.
        *url = format!("{}{url}", address.replacen("http", "ws", 1));
    }
    Json(opened).into_response()
}

/// Keeps the session `theirs` of `plugin`, started as `request` asked.
fn started(
    s: &AppState,
    user: &User,
    request: SessionRequest,
    (plugin, theirs): (String, String),
    inputs: SessionInputs,
) -> SessionOpened {
    let item = &request.item;
    let what = format!("{}:{}:{}", item.plugin, item.item.media_type, item.item.item_id);
    crate::telemetry::audit(&user.id, "open_session", "item", &what, &format!("{plugin}:{}", request.viewer));
    let grant = token();
    let over = CancellationToken::new();
    let id = s.sessions.add(Session {
        user: user.id.clone(),
        plugin,
        viewer: request.viewer,
        item: request.item,
        theirs,
        grant: grant.clone(),
        lease: Lease::new(s.clock().now(), Duration::from_secs(SESSION_ENDS_AFTER_SECS)),
        stream: over.child_token(),
        over,
    });
    SessionOpened::Started { id, url: format!("{GRANTS}{grant}"), alive_every_secs: SESSION_ALIVE_EVERY_SECS, inputs }
}

/// `POST /api/v1/viewers/{plugin}/{viewer}/sessions/{id}/alive`: the user
/// has it open still, and may.
pub async fn alive(
    user: User,
    State(s): State<AppState>,
    Path((plugin, viewer, id)): Path<(String, String, String)>,
) -> Response {
    let ended = |message: Option<String>| Json(SessionState::Ended { message }).into_response();
    let Some(session) = s.sessions.of(&user, (&plugin, &viewer, &id), s.clock().now()) else {
        return ended(None);
    };
    let Some(p) = s.registry.find(&plugin) else {
        return error(StatusCode::BAD_GATEWAY, format!("{plugin} isn't running"));
    };
    match may_still(&s, &user, &p, &session).await {
        Ok(true) => {}
        Ok(false) => {
            s.sessions.remove(&id);
            if let Err(e) = tell_ended(&s, &session).await {
                tracing::warn!(%plugin, error = %e, "a plugin wasn't told its session ended");
            }
            return ended(Some("You may no longer open this".into()));
        }
        Err(why) => return error(StatusCode::BAD_GATEWAY, why),
    }
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let path = format!("sessions/{}/alive", encode_component(&session.theirs));
    match media::post::<SessionState, _>(who, &p, &path, &()).await {
        Ok(SessionState::Ended { message }) => {
            s.sessions.remove(&id);
            ended(message)
        }
        Ok(_) if s.sessions.renew(&id, s.clock().now()) => Json(SessionState::Running).into_response(),
        Ok(_) => ended(None),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

/// Whether the user may have `session` open still; an error when that can't
/// be said.
async fn may_still(s: &AppState, user: &User, p: &Plugin, session: &Session) -> Result<bool, String> {
    let declared = p.manifest.viewers.iter().find(|v| v.id == session.viewer);
    let permitted = ToPlay::NEEDS.iter().any(|needed| user.can(*needed))
        && declared.is_some_and(|v| v.needs.as_deref().is_none_or(|n| user.may(n)));
    if !permitted {
        return Ok(false);
    }
    let owner = &session.item.plugin;
    let owner = s.registry.find(owner).ok_or_else(|| format!("{owner} isn't running"))?;
    let seen = media::may_see(s, user, &owner, &session.item.item).await.map_err(|why| why.to_string())?;
    Ok(seen.allowed && !seen.missing)
}

/// `DELETE /api/v1/viewers/{plugin}/{viewer}/sessions/{id}`: the user closed
/// it. One already over is no error.
pub async fn end(
    user: User,
    State(s): State<AppState>,
    Path((plugin, viewer, id)): Path<(String, String, String)>,
) -> Response {
    let Some(session) = s.sessions.of(&user, (&plugin, &viewer, &id), s.clock().now()) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    s.sessions.remove(&id);
    match tell_ended(&s, &session).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

/// Tells the plugin `session` is over.
async fn tell_ended(s: &AppState, session: &Session) -> Result<(), String> {
    let p = s.registry.find(&session.plugin).ok_or("it isn't running")?;
    let url = format!("{}/{API_VERSION}/sessions/{}", p.url, encode_component(&session.theirs));
    let told = p.call(s.registry.http(), Method::DELETE, &url).timeout(PLUGIN_TIMEOUT).send().await;
    let answer = told.map_err(crate::body::unanswered)?;
    if answer.status().is_success() { Ok(()) } else { Err(crate::body::refusal(answer).await.to_string()) }
}

/// `GET /api/v1/session-grants/{token}`: a session's stream, a WebSocket
/// between the player and the plugin. The server opens it and then copies
/// bytes both ways, unread, until either end or the session closes it.
pub async fn stream(State(s): State<AppState>, Path(grant): Path<String>, mut req: Request) -> Response {
    let Some(session) = s.sessions.granted(&grant, s.clock().now()) else {
        return error(StatusCode::NOT_FOUND, "unknown or ended session");
    };
    let websocket = req.headers().get(header::UPGRADE).is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"));
    if !websocket {
        return error(StatusCode::UPGRADE_REQUIRED, "a session's stream is a WebSocket");
    }
    let theirs = match plugin_stream(&s, &session, req.headers()).await {
        Ok(answer) => answer,
        Err(e) => return error(StatusCode::BAD_GATEWAY, format!("{}: {e}", session.plugin)),
    };
    let Some(closed) = s.sessions.streaming(&grant) else {
        return error(StatusCode::NOT_FOUND, "unknown or ended session");
    };
    let mut answer = Response::new(Body::empty());
    *answer.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    *answer.headers_mut() = handshake(theirs.headers());
    let ours = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        let carried = closed.run_until_cancelled(carry(ours, theirs)).await;
        if let Some(Err(e)) = carried {
            tracing::debug!(plugin = %session.plugin, error = %e, "a session's stream was cut");
        }
    });
    answer
}

/// Opens the plugin's side of `session`'s stream, as the player asked.
async fn plugin_stream(s: &AppState, session: &Session, asked: &HeaderMap) -> Result<reqwest::Response, String> {
    let p = s.registry.find(&session.plugin).ok_or("it isn't running")?;
    let url = format!("{}/{API_VERSION}/sessions/{}/stream", p.url, encode_component(&session.theirs));
    let ask = p.call(s.registry.http(), Method::GET, &url).headers(handshake(asked)).send();
    let answer = tokio::time::timeout(PLUGIN_TIMEOUT, ask).await.map_err(|_| "it took too long to answer")?;
    let answer = answer.map_err(crate::body::unanswered)?;
    match answer.status() {
        StatusCode::SWITCHING_PROTOCOLS => Ok(answer),
        status if status.is_success() => Err(format!("it opened no stream: HTTP {status}")),
        _ => Err(format!("it opened no stream: {}", crate::body::refusal(answer).await)),
    }
}

/// The part of `headers` that opens a WebSocket.
fn handshake(headers: &HeaderMap) -> HeaderMap {
    let mut out: HeaderMap =
        HANDSHAKE.iter().filter_map(|name| Some((name.clone(), headers.get(name)?.clone()))).collect();
    out.insert(header::CONNECTION, header::HeaderValue::from_static("upgrade"));
    out.insert(header::UPGRADE, header::HeaderValue::from_static("websocket"));
    out
}

/// Copies between the player and the plugin until either closes.
async fn carry(ours: hyper::upgrade::OnUpgrade, theirs: reqwest::Response) -> Result<(), String> {
    let ours = ours.await.map_err(|e| e.to_string())?;
    let mut theirs = theirs.upgrade().await.map_err(|e| e.to_string())?;
    let mut ours = hyper_util::rt::TokioIo::new(ours);
    tokio::io::copy_bidirectional(&mut ours, &mut theirs).await.map(|_| ()).map_err(|e| e.to_string())
}
