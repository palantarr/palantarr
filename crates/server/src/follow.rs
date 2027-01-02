//! A server following another (`PALANTARR_FOLLOWS`): a device's, keeping
//! its user's documents in step with the server they use. Each pass pulls
//! the other's changes since its cursor, settling any it changed here too
//! by the collection's rule, then pushes its own since its cursor. A write
//! made here while the other can't be reached waits in the change log
//! until a pass gets through. Documents move as stored text, never read;
//! a collection kept on the device never leaves it.
//!
//! The rules ([`OnConflict`]), the device's copy against the server's:
//! - keep both: the server's keeps the key, the device's is written beside
//!   it at [`conflict_key`] (and pushed, so both sides have both);
//! - newest wins: the one written last, the other dropped;
//! - ask the plugin: `POST /v1/collections/{collection}/merge` with both,
//!   its answer kept on both sides.
//!
//! The user's settings, the core's own document, go each pass too, whole:
//! sent to `POST /api/v1/sync/settings`, merged there by top-level key (the
//! one written last wins), and the answer merged here the same way. Only
//! the top-level keys and when each was written are looked at. Refused
//! (`403`: the user's group there may not keep settings), they stay on this
//! device, and the pass goes on.
//!
//! What the user is shown of it ([`SyncStatus`], `GET /api/v1/sync/status`):
//! when a pass last got through, what waits to go, and why the last one
//! stopped short; `POST /api/v1/sync/now` runs one at once (before a game
//! starts and after it closes, say), answering the same.
//!
//! A server behind a login is called with the user's token there, asked for
//! at each call ([`SignedIn`]: the app's); sent to its sign-in page
//! instead, the status says to sign in again ([`SyncStatus::sign_in`]), and
//! what waits to go waits.
//!
//! A file a document names ([`palantarr_sdk::UserFile`]) goes before it,
//! both ways (see `followed::files`); one that can't be sent holds its
//! document here, and nothing else.
//!
//! Where the user got to in the server's items goes the same way, but the
//! server says which place stands, by when each was reached; one it won't
//! take is said ([`SyncStatus::refused_places`]) and holds up nothing (see
//! `followed::places`).
//!
//! A pass also reads what the server's plugins add to the app, shown here
//! too (see `followed`); and, given a folder ([`Follow::keeping_in`]), takes
//! the server's listing now and then, for its copy kept offline (see
//! [`crate::offline`]).

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode as Status,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use palantarr_api::{SEQ_HEADER, SyncChanges, SyncStatus, SyncWrite, SyncedSettings};
use palantarr_sdk::{MergeRequest, OnConflict, SyncedCopy, UserCollection, Written, conflict_key};
use palantarr_store::{
    plugin_data::Scope,
    sync::{Base, Change, Followed},
};
use reqwest::{Method, StatusCode, header};
use serde::{Deserialize, Serialize};

use palantarr_sdk::http::encode_component as enc;

use crate::{
    api::{AppState, error},
    auth::User,
    certificates::Trust,
    followed::{
        Sent,
        files::{self, Moved},
        history::{self, Met},
        media, passed, said, send, waits,
    },
    my_data::UNMATCHED,
    places::{PLACES, Place},
    users::{Can, ToManagePlugins},
};

pub use crate::followed::{FOLLOW_EVERY, run};

/// The most one answer from the server followed may hold.
const ANSWER_MAX: usize = 64 << 20;
/// How long it has to answer, or to take a connection.
const WAIT: Duration = Duration::from_secs(30);
/// The changes looked at for what waits to go, at most ([`SyncStatus::pending`]).
const PENDING_MAX: u32 = 1000;

/// A client for a server that may be behind a login: it follows a redirect
/// to the same path (to https, say), never one to a sign-in page, whose
/// answer would pass for the server's (see [`wants_login`]).
pub fn client() -> reqwest::ClientBuilder {
    /// More is a loop.
    const REDIRECTS_MAX: usize = 5;
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::custom(|next| {
        let same = next.previous().last().is_some_and(|from| from.path() == next.url().path());
        if same && next.previous().len() <= REDIRECTS_MAX { next.follow() } else { next.stop() }
    }))
}

/// The clients to call a server with, and to fetch its files.
fn clients(trust: &Trust) -> Result<(reqwest::Client, reqwest::Client), String> {
    let made = |builder| trust.on(builder, None)?.build().map_err(|e| format!("no HTTP client: {e}"));
    Ok((made(client().timeout(WAIT))?, made(client().connect_timeout(WAIT))?))
}

/// Whether `r`, answered to a [`client`], is a login's: sent to sign in, or
/// refused for not having.
pub fn wants_login(r: &reqwest::Response) -> bool {
    let status = r.status();
    status == StatusCode::UNAUTHORIZED || (status.is_redirection() && status != StatusCode::NOT_MODIFIED)
}

/// The user's login at a server followed that has one, kept and refreshed
/// by whoever signed them in there (the app).
#[async_trait::async_trait]
pub trait SignedIn: Send + Sync {
    /// The bearer token to call with now, refreshed if it's about to lapse;
    /// none when there's no login, or the provider refused to renew it.
    async fn token(&self) -> Result<Option<String>, String>;
}

/// The server followed, and whom for.
#[derive(Clone)]
pub struct Follow {
    /// Its address: the origin its app (and UI API) is served on.
    pub server: String,
    /// The user here whose documents follow them: a device's server has one.
    pub owner: String,
    /// The frontend there it was set up to open (an invite's), if any.
    pub(crate) profile: Option<String>,
    /// Passed on with every call, naming the user there (their login's token).
    headers: header::HeaderMap,
    /// Asked for a token on every call.
    login: Option<Arc<dyn SignedIn>>,
    /// Whether the last call it answered was sent to sign in.
    signed_out: Arc<AtomicBool>,
    /// Whether it last refused the user's settings.
    settings_refused: Arc<AtomicBool>,
    http: reqwest::Client,
    /// For files, which take as long as they take while they keep coming.
    files: reqwest::Client,
    /// What the user said of its certificates.
    pub(crate) trust: Trust,
    /// For what's elsewhere, wherever it redirects.
    elsewhere: reqwest::Client,
    /// The copy kept of it, given a folder (see [`crate::offline`]).
    offline: Option<Arc<crate::offline::Offline>>,
    /// Its media address, as it last told of it.
    pub(crate) media: Arc<crate::followed::media::Media>,
    /// Its plugins' screens, shown here (see `followed`).
    screens: Arc<crate::followed::Screens>,
    /// Whether this device hides other programs' files from its server.
    hides_others_files: bool,
    /// Its plugins this device runs itself.
    modules: Arc<crate::followed::Modules>,
    /// The places reached here it refused.
    refusals: Arc<crate::followed::Refusals>,
    /// One pass at a time.
    running: Arc<tokio::sync::Mutex<()>>,
    /// How the last passes went.
    last: Arc<Mutex<Last>>,
    /// Asked for a pass before its turn.
    pub(crate) soon: Arc<crate::followed::Soon>,
}

/// How the last passes went: when one was tried, when one last got through,
/// and why the last stopped short.
#[derive(Clone, Default)]
struct Last {
    tried: Option<DateTime<Utc>>,
    synced: Option<DateTime<Utc>>,
    error: Option<String>,
}

impl Follow {
    /// Following `server` for the user `owner` here.
    pub fn new(server: &str, owner: &str) -> Self {
        let (http, files) = clients(&Trust::default()).unwrap_or_default();
        let elsewhere = reqwest::Client::builder().timeout(WAIT).build().unwrap_or_default();
        Follow {
            server: server.trim_end_matches('/').to_owned(),
            owner: owner.to_owned(),
            profile: None,
            headers: header::HeaderMap::new(),
            login: None,
            signed_out: Arc::default(),
            settings_refused: Arc::default(),
            http,
            files,
            trust: Trust::default(),
            elsewhere,
            offline: None,
            media: Arc::default(),
            screens: Arc::default(),
            hides_others_files: false,
            modules: Arc::default(),
            refusals: Arc::default(),
            running: Arc::default(),
            last: Arc::default(),
            soon: Arc::default(),
        }
    }

    /// Taking what `trust` says of its certificates, its media address's too.
    pub fn trusting(mut self, trust: &Trust) -> Result<Self, String> {
        (self.http, self.files) = clients(trust)?;
        self.trust = trust.clone();
        Ok(self)
    }

    /// Passing on `value` as `name` with every call: how the user signs in there.
    pub fn passing_on(mut self, name: &'static str, value: &str) -> Result<Self, String> {
        let value = header::HeaderValue::from_str(value).map_err(|_| format!("{name}: not a header's value"))?;
        self.headers.insert(name, value);
        Ok(self)
    }

    /// Calling as `login` signs the user in there, asked on every call.
    pub fn signed_in_by(mut self, login: Arc<dyn SignedIn>) -> Self {
        self.login = Some(login);
        self
    }

    /// Opening the server's frontend `profile` there, kept with its screens
    /// (see `followed`); none, whatever its user is locked to.
    pub fn opening(mut self, profile: Option<String>) -> Self {
        self.profile = profile;
        self
    }

    /// On a device that `hides` the files other programs keep in its folders
    /// from this one, or doesn't: it takes no plugin for those.
    pub fn hiding_others_files(mut self, hides: bool) -> Self {
        self.hides_others_files = hides;
        self
    }

    /// Whether the device hides other programs' files.
    pub(crate) fn hides_others_files(&self) -> bool {
        self.hides_others_files
    }

    /// What sends `c` to `path`, taken only while the server still has `base`
    /// (nothing, when there's none).
    fn writing(&self, c: &Change, path: &str, base: Option<Base>) -> reqwest::RequestBuilder {
        let req = match &c.body {
            Some(text) => {
                self.call(Method::PUT, path).json(&SyncWrite { body: text.clone(), written_at: c.written_at })
            }
            None => self.call(Method::DELETE, path),
        };
        match base {
            Some(b) => req.header(header::IF_MATCH, format!("\"{}\"", b.remote)),
            None => req.header(header::IF_NONE_MATCH, "*"),
        }
    }

    /// Keeping a copy of the server in `dir` (see [`crate::offline`]): its
    /// listing, and the items kept offline, checked now; thumbnails of art
    /// for titles not held, to `art_cap` bytes; and its plugins' screens as
    /// last seen.
    pub fn keeping_in(mut self, dir: &std::path::Path, art_cap: u64) -> Result<Self, String> {
        self.offline = Some(Arc::new(crate::offline::Offline::open(dir, art_cap)?));
        self.screens = Arc::new(crate::followed::Screens::kept_in(dir));
        Ok(self)
    }

    /// The copy kept of the server, if any.
    pub fn offline(&self) -> Option<&Arc<crate::offline::Offline>> {
        self.offline.as_ref()
    }

    /// Its plugins' screens, as last seen.
    pub(crate) fn screens(&self) -> &crate::followed::Screens {
        &self.screens
    }

    /// The places reached here it refused.
    pub(crate) fn refusals(&self) -> &crate::followed::Refusals {
        &self.refusals
    }

    /// Once what's under way in taking its plugins is done.
    pub async fn modules_settled(&self) {
        self.modules.settled().await;
    }

    /// The server, as it's named to the user: its address, less the scheme.
    pub(crate) fn host(&self) -> &str {
        self.server.split_once("://").map_or(self.server.as_str(), |(_, host)| host)
    }

    /// `PALANTARR_FOLLOWS` (the server's address) and
    /// `PALANTARR_FOLLOWS_TOKEN` (the user's bearer token there, passed on):
    /// for the one user of a server without login, a device's.
    pub fn from_env(var: impl Fn(&str) -> Option<String>, require_auth: bool) -> Result<Option<Self>, String> {
        let Some(server) = var("PALANTARR_FOLLOWS").map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if !(server.starts_with("https://") || server.starts_with("http://")) {
            return Err(format!("PALANTARR_FOLLOWS={server:?}: the server's address, http(s)://host[:port]"));
        }
        if require_auth {
            return Err(
                "PALANTARR_FOLLOWS is for a device's server, of one user: not with PALANTARR_REQUIRE_AUTH".into()
            );
        }
        let follow = Follow::new(&server, crate::auth::DEFAULT_USER);
        match var("PALANTARR_FOLLOWS_TOKEN") {
            Some(token) => follow.passing_on("authorization", &format!("Bearer {}", token.trim())).map(Some),
            None => Ok(Some(follow)),
        }
    }

    /// A call to `path` on the server, to [`Follow::send`].
    pub(crate) fn call(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http.request(method, format!("{}{path}", self.server))
    }

    /// The same for a file, which takes as long as it takes while it keeps
    /// coming.
    pub(crate) fn call_for_file(&self, path: &str) -> reqwest::RequestBuilder {
        self.files.get(format!("{}{path}", self.server))
    }

    /// A call to `url` elsewhere: nothing of the user's passed on.
    pub(crate) fn elsewhere(&self, url: &str) -> reqwest::RequestBuilder {
        self.elsewhere.get(url)
    }

    /// `path`'s answer on the server, read to `max` bytes.
    pub(crate) async fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str, max: usize) -> Result<T, String> {
        let r = self.answered(self.call(Method::GET, path)).await?;
        crate::body::json(r, max).await.map_err(|e| format!("{}'s {path}: {e}", self.server))
    }

    /// [`Follow::get_json`], none when the user may not read it there or it
    /// isn't there.
    pub(crate) async fn get_json_if_let<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        max: usize,
    ) -> Result<Option<T>, String> {
        let r = self.send(self.call(Method::GET, path)).await?;
        if matches!(r.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
            tracing::debug!(server = %self.server, %path, status = %r.status(), "not the user's to read there");
            return Ok(None);
        }
        let r = self.succeeded(r).await?;
        crate::body::json(r, max).await.map(Some).map_err(|e| format!("{}'s {path}: {e}", self.server))
    }

    /// The file at `path` on the server, its body still to come.
    pub(crate) async fn get_file(&self, path: &str) -> Result<reqwest::Response, String> {
        self.answered(self.call_for_file(path)).await
    }

    /// `req` sent as the user there, with their token as it is now; an
    /// answer that wants them to sign in is an error.
    pub(crate) async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
        self.ask(req).await.map_err(|e| e.said(&self.server))
    }

    /// [`Follow::send`], saying why there's no answer. What it sends on to
    /// its media address is fetched from there (see `followed::media`), or
    /// by its own, if it can't be and the server lets it.
    pub(crate) async fn ask(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, NoAnswer> {
        let (client, req) = req.build_split();
        let req = req.map_err(NoAnswer::unreached)?;
        let asked = reqwest::RequestBuilder::from_parts;
        let (url, method) = (req.url().clone(), req.method().clone());
        // Of what's asked, only which part goes on.
        let headers: header::HeaderMap = [header::RANGE, header::IF_RANGE]
            .into_iter()
            .filter_map(|name| req.headers().get(&name).cloned().map(|value| (name, value)))
            .collect();
        let r = self.ask_there(asked(client.clone(), req)).await?;
        let Some(at) = media::sent_on(&r) else { return Ok(r) };
        let failed = match self.by_grant(&at, &headers).await {
            Ok(r) => return Ok(r),
            Err(e) => e,
        };
        let again = client.request(method, media::by_app(url)).headers(headers);
        let r = self.ask_there(again).await?;
        if media::sent_on(&r).is_some() { Err(failed) } else { Ok(r) }
    }

    /// [`Follow::ask`], of the server itself: a redirect is the answer.
    pub(crate) async fn ask_there(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, NoAnswer> {
        let token = match &self.login {
            Some(login) => login.token().await.map_err(NoAnswer::Login)?,
            None => None,
        };
        let req = req.headers(self.headers.clone());
        let req = match token {
            Some(token) => req.bearer_auth(token),
            None => req,
        };
        let r = req.send().await.map_err(NoAnswer::unreached)?;
        let signed_out = wants_login(&r) && media::sent_on(&r).is_none();
        self.signed_out.store(signed_out, Ordering::Relaxed);
        if signed_out {
            return Err(NoAnswer::SignIn(r.status().as_u16()));
        }
        Ok(r)
    }

    /// `req` sent, and answered with success.
    async fn answered(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
        let r = self.send(req).await?;
        self.succeeded(r).await
    }

    /// `r`, if it's a success.
    async fn succeeded(&self, r: reqwest::Response) -> Result<reqwest::Response, String> {
        if !r.status().is_success() {
            return Err(format!("{} refused: {}", self.server, crate::body::refusal(r).await));
        }
        Ok(r)
    }

    /// Notes whether it `refused` the user's settings: true when that's
    /// news, so it's said once, not each pass.
    fn settings_newly_refused(&self, refused: bool) -> bool {
        !self.settings_refused.swap(refused, Ordering::Relaxed) && refused
    }

    /// Notes how a pass that ended now went.
    fn noted(&self, report: &PassReport) {
        let now = Utc::now();
        match self.last.lock() {
            Ok(mut last) => {
                last.tried = Some(now);
                last.error.clone_from(&report.error);
                if report.error.is_none() {
                    last.synced = Some(now);
                }
            }
            Err(_) => tracing::error!("following: its status is poisoned, not kept"),
        }
    }
}

/// Why the server followed gave no answer to a call.
#[derive(Debug)]
pub(crate) enum NoAnswer {
    /// It couldn't be reached, or didn't answer in time: `sent` when the
    /// call may have got there all the same.
    Unreached { why: String, sent: bool },
    /// It wants the user to sign in again: the status it said so with.
    SignIn(u16),
    /// The user's login there couldn't be renewed now: nothing was sent.
    Login(String),
    /// Its media address couldn't be reached from here.
    Media { address: String, why: String },
}

impl NoAnswer {
    fn unreached(e: reqwest::Error) -> Self {
        NoAnswer::Unreached { sent: !e.is_connect(), why: crate::body::unanswered(e) }
    }

    /// It took too long to start answering.
    pub(crate) fn late() -> Self {
        NoAnswer::Unreached { why: "no answer in time".into(), sent: true }
    }

    /// What's in front of it answered that it can't.
    pub(crate) fn gateway(status: StatusCode) -> Self {
        NoAnswer::Unreached { why: format!("HTTP {status}"), sent: true }
    }

    /// In words, for the status and the log.
    pub(crate) fn said(&self, server: &str) -> String {
        match self {
            NoAnswer::Unreached { why, .. } => format!("{server} unreachable: {why}"),
            NoAnswer::SignIn(status) => format!("{server} wants a login: sign in again (HTTP {status})"),
            NoAnswer::Login(e) => e.clone(),
            NoAnswer::Media { address, why } => {
                format!("{address}, where {server} has its media, can't be reached: {why}")
            }
        }
    }
}

/// What a pass did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PassReport {
    /// Changes taken from the server followed.
    pub pulled: usize,
    /// Changes sent to it.
    pub pushed: usize,
    /// Documents changed on both sides, settled by their rule.
    pub conflicts: usize,
    /// Why it stopped short; what's left goes next pass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl AppState {
    /// Follows `follow`'s server (see [`run`]).
    pub fn following(self, follow: Follow) -> Self {
        tracing::info!(server = %follow.server, "following a server: the user's documents are kept in step");
        AppState { follows: Some(follow), ..self }
    }
}

/// `GET /api/v1/sync/status` and `POST /api/v1/sync/now`, on the UI's port.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sync/status", get(read_status))
        .route("/api/v1/sync/now", post(sync_now))
        .route("/api/v1/sync/plugins/{plugin}", post(take_plugin))
}

async fn read_status(_user: User, State(s): State<AppState>) -> Response {
    answer(status(&s).await)
}

/// What a pass asked for does besides.
#[derive(Deserialize)]
struct SyncNow {
    /// The server's listing and its copies of what's kept are read
    /// whenever they last were: the user's own asking, not a viewer's.
    #[serde(default)]
    look: bool,
}

/// A pass now, trying again what of its plugins failed and the places it
/// refused, then the status.
async fn sync_now(_user: User, State(s): State<AppState>, Query(asked): Query<SyncNow>) -> Response {
    if let Some(f) = &s.follows {
        f.modules.again();
        f.refusals.again();
        if let (true, Some(copy)) = (asked.look, f.offline()) {
            copy.look_again();
        }
    }
    said(&pass(&s).await);
    answer(status(&s).await)
}

/// `POST /api/v1/sync/plugins/{plugin}`: installs, or updates, a plugin the
/// server followed offers for this device's user to ask for; then the
/// status, which says how it goes.
async fn take_plugin(
    Can(user, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(plugin): Path<String>,
) -> Response {
    if !s.follows.as_ref().is_some_and(|f| f.modules.ask(&s, f, &plugin)) {
        return error(Status::NOT_FOUND, format!("no server followed offers {plugin}"));
    }
    crate::telemetry::audit(&user.id, "plugin.install", "plugin", &plugin, "from the server followed");
    answer(status(&s).await)
}

fn answer(status: Result<SyncStatus, String>) -> Response {
    match status {
        Ok(status) => Json(status).into_response(),
        Err(e) => error(Status::INTERNAL_SERVER_ERROR, e),
    }
}

/// The following's status (see [`SyncStatus`]).
pub async fn status(state: &AppState) -> Result<SyncStatus, String> {
    let Some(f) = &state.follows else { return Ok(SyncStatus::default()) };
    let last = f.last.lock().map(|l| l.clone()).unwrap_or_default();
    let cursor = state.store.sync_cursor(&f.server, &f.owner).await.map_err(stored)?;
    let changes = state.store.changes_since(&f.owner, cursor.pushed, PENDING_MAX).await.map_err(stored)?;
    let uncounted = changes.more;
    let mut pending_by_plugin = BTreeMap::<String, usize>::new();
    for c in changes {
        if matches!(waiting(state, f, &c).await?, Waits::Yes(_)) {
            *pending_by_plugin.entry(c.plugin).or_default() += 1;
        }
    }
    Ok(SyncStatus {
        following: Some(f.server.clone()),
        last_tried: last.tried,
        last_synced: last.synced,
        pending: pending_by_plugin.values().sum(),
        pending_by_plugin,
        uncounted,
        error: last.error,
        sign_in: f.signed_out.load(Ordering::Relaxed),
        plugins: f.modules.shown(state, f).await,
        refused_places: f.refusals.shown(f.screens().user().as_deref()),
        passed_places: passed::shown(state, f).await?,
    })
}

/// One pass: pull, then push. A server following none does nothing.
pub async fn pass(state: &AppState) -> PassReport {
    let Some(follow) = state.follows.clone() else { return PassReport::default() };
    let _one = follow.running.lock().await;
    let mut p = Pass { s: state, f: &follow, report: PassReport::default(), failed: None };
    let done = match p.pull().await {
        Ok(()) => p.push().await,
        Err(e) => Err(e),
    };
    let done = match done {
        Ok(()) => p.settings().await,
        Err(e) => Err(e),
    };
    // The listing is taken whether or not the screens could be.
    let screens = if done.is_ok() { follow.screens().take(&follow).await } else { Ok(()) };
    if done.is_ok() {
        follow.modules.take(state, &follow);
    }
    if let (Some(copy), Some(keep)) = (follow.offline(), follow.screens().keeps()) {
        copy.starting_with(&keep).await;
    }
    let done = match (done, follow.offline()) {
        (Ok(()), Some(copy)) if copy.listing_due() => copy.take_listing(&follow).await,
        (done, _) => done,
    };
    if let (Ok(()), Some(copy)) = (&done, follow.offline()) {
        copy.tend(state, &follow);
    }
    if let Err(e) = done.and(screens).and(p.failed.take().map_or(Ok(()), Err)) {
        p.report.error = Some(e);
    }
    follow.noted(&p.report);
    p.report
}

/// Where `c`'s document is kept here, for `f`.
pub(crate) fn followed<'c>(f: &'c Follow, c: &'c Change) -> Followed<'c> {
    Followed {
        server: &f.server,
        scope: Scope { plugin: &c.plugin, owner: &f.owner },
        collection: &c.collection,
        key: &c.key,
    }
}

/// Whether a change here waits to be sent.
pub(crate) enum Waits {
    No,
    /// Not now: the pass goes on, and looks again next time.
    Held,
    /// Now, with its base there.
    Yes(Option<Base>),
}

/// Whether `c` waits to be sent to `f`'s server: its collection follows
/// the user, and it changed here since last in step. A plugin never
/// registered here: what it declared isn't known, so nothing of it leaves,
/// but where the user got to in its items ([`PLACES`], the server's own).
pub(crate) async fn waiting(s: &AppState, f: &Follow, c: &Change) -> Result<Waits, String> {
    let place = c.collection == PLACES;
    if c.collection == UNMATCHED {
        // It waits for a title on this server: on another it's another.
        return Ok(Waits::No);
    }
    if !place && !s.registry.user_collection(&c.plugin, &c.collection).is_some_and(|d| d.follows_user()) {
        return Ok(Waits::No);
    }
    let base = s.store.sync_base(followed(f, c)).await.map_err(stored)?;
    Ok(match changed_here(base, Some(c)) {
        false => Waits::No,
        true if place => waits(f, c, base),
        true => Waits::Yes(base),
    })
}

/// A document's copy: its last change here, or the server's.
fn copy(c: Option<&Change>) -> SyncedCopy {
    SyncedCopy { body: c.and_then(|c| c.body.clone()), written_at: c.map_or_else(Utc::now, |c| c.written_at) }
}

/// Whether the document changed here since it was last in step: written
/// with none in step, deleted since, or at another version.
fn changed_here(base: Option<Base>, here: Option<&Change>) -> bool {
    match (base, here.filter(|c| c.body.is_some())) {
        (None, None) => false,
        (None, Some(_)) | (Some(_), None) => true,
        (Some(b), Some(c)) => c.version != b.local,
    }
}

/// `c` as the server sent it, as the store keeps one.
fn theirs(c: palantarr_api::SyncChange) -> Change {
    Change {
        seq: c.seq,
        plugin: c.plugin,
        collection: c.collection,
        key: c.key,
        version: c.version,
        written_at: c.written_at,
        body: c.body,
    }
}

struct Pass<'a> {
    s: &'a AppState,
    f: &'a Follow,
    report: PassReport,
    /// Why something that couldn't go now didn't, the pass going on.
    failed: Option<String>,
}

/// What came of a change looked at to push.
enum Pushed {
    /// It went, or there was nothing to send.
    On,
    /// It's looked at again next pass.
    Held,
    /// Changed there too: the next pull settles it.
    Stop,
}

impl Pass<'_> {
    /// Where `c`'s document is kept here.
    fn at<'c>(&'c self, c: &'c Change) -> Followed<'c> {
        followed(self.f, c)
    }

    /// How `c`'s collection travels by its plugin here; none, a plugin
    /// never registered here.
    fn declared(&self, c: &Change) -> Option<UserCollection> {
        self.s.registry.user_collection(&c.plugin, &c.collection)
    }

    // --- Pulling ---

    async fn pull(&mut self) -> Result<(), String> {
        let store = &self.s.store;
        loop {
            let mut cursor = store.sync_cursor(&self.f.server, &self.f.owner).await.map_err(stored)?;
            let page: SyncChanges = self.changes_after(cursor.pulled).await?;
            if history::begun_again(self.s, self.f, cursor, page.runs).await? {
                continue;
            }
            for c in page.changes.into_iter().map(theirs) {
                let seq = c.seq;
                self.apply(&c, cursor.common).await?;
                if self.s.store.sync_base(self.at(&c)).await.map_err(stored)?.is_some_and(|b| b.remote == c.version) {
                    store.sync_seen_at(self.at(&c), seq, false).await.map_err(stored)?;
                }
                cursor.pulled = seq;
                store.set_sync_cursor(&self.f.server, &self.f.owner, cursor).await.map_err(stored)?;
            }
            cursor.pulled = cursor.pulled.max(page.next);
            store.set_sync_cursor(&self.f.server, &self.f.owner, cursor).await.map_err(stored)?;
            if !page.more {
                if cursor.common.is_some() {
                    store.sync_all_met(&self.f.server, &self.f.owner).await.map_err(stored)?;
                }
                return files::fetch_missing(self.s, self.f).await;
            }
        }
    }

    async fn changes_after(&self, since: i64) -> Result<SyncChanges, String> {
        let runs = self.s.store.sync_runs(&self.f.server, &self.f.owner).await.map_err(stored)?;
        let run = runs.last().map(|r| format!("&run={}", enc(&r.id))).unwrap_or_default();
        self.f.get_json(&format!("/api/v1/sync/changes?since={since}{run}"), ANSWER_MAX).await
    }

    /// Takes the server's change `c`, settling it by its rule where the
    /// document changed here too. A collection kept on this device is left.
    async fn apply(&mut self, c: &Change, common: Option<i64>) -> Result<(), String> {
        let declared = self.declared(c).unwrap_or_else(|| UserCollection::new(&c.collection));
        if !declared.follows_user() {
            return Ok(());
        }
        let at = self.at(c);
        let base = self.s.store.sync_base(at).await.map_err(stored)?;
        let base = match history::met(self.s, self.f, c, base, common).await? {
            Met::As(base) => base,
            Met::Settled => return Ok(()),
        };
        if base.is_some_and(|b| b.remote == c.version) {
            // What this side sent, or took already.
            return Ok(());
        }
        if base.is_none() && c.body.is_none() {
            // Deleted there, never in step here: the deletion this side
            // sent, or of a document it never had. One here since is new.
            return Ok(());
        }
        if let Some(file) = files::named(self.s, c)
            && let Moved::Not(why) = files::fetch(self.s, self.f, &c.plugin, &file).await?
        {
            // Looked for again each pass; the document says there is one.
            tracing::warn!(plugin = %c.plugin, key = %c.key, %why, "following: a file didn't come with its document");
        }
        let here = self.s.store.last_change(at.scope, at.collection, at.key).await.map_err(stored)?;
        if !changed_here(base, here.as_ref()) {
            return self.take(c, here.as_ref()).await;
        }
        if here.as_ref().and_then(|h| h.body.as_ref()) == c.body.as_ref() {
            // Changed alike on both sides.
            let base = here.filter(|h| h.body.is_some()).map(|h| Base { local: h.version, remote: c.version });
            return self.s.store.set_sync_base(at, base).await.map_err(stored);
        }
        self.report.conflicts += 1;
        if c.collection == PLACES {
            // The server says which stands, as it's sent: if it's this
            // one, the server's gives way.
            if let Some(stands) = here.as_ref().and_then(Place::of) {
                passed::note(self.s, self.f, c, stands).await?;
            }
            return self.send_over(c).await;
        }
        match declared.rule() {
            OnConflict::NewestWins => self.newest_wins(c, here.as_ref()).await,
            OnConflict::AskPlugin => self.ask_plugin(c, here.as_ref()).await,
            OnConflict::KeepBoth | OnConflict::Unknown => self.keep_both(c, here.as_ref()).await,
        }
    }

    /// Makes the server's copy this side's, unless it changed here meanwhile.
    async fn take(&mut self, c: &Change, here: Option<&Change>) -> Result<(), String> {
        let at = self.at(c);
        let live = here.filter(|h| h.body.is_some()).map(|h| h.version);
        let store = &self.s.store;
        let taken = match &c.body {
            Some(text) => store
                .put_text(at.scope, at.collection, at.key, text, c.written_at, Some(live.unwrap_or(0)))
                .await
                .map_err(stored)?
                .map(|local| Some(Base { local, remote: c.version })),
            None => match live {
                Some(v) => {
                    store.delete_doc(at.scope, at.collection, at.key, Some(v)).await.map_err(stored)?.map(|_| None)
                }
                // Gone here already.
                None => return store.set_sync_base(at, None).await.map_err(stored),
            },
        };
        let base = taken.map_err(|_| format!("{}/{}/{} changed here meanwhile", c.plugin, c.collection, c.key))?;
        store.set_sync_base(at, base).await.map_err(stored)?;
        self.report.pulled += 1;
        Ok(())
    }

    /// The server's copy keeps the key; this side's, if it has one, is
    /// written beside it, to be pushed as a document of its own.
    async fn keep_both(&mut self, c: &Change, here: Option<&Change>) -> Result<(), String> {
        if let Some(h) = here
            && let Some(text) = &h.body
        {
            let at = self.at(c);
            let kept = conflict_key(&c.key, h.written_at);
            // Written whatever is there: it can't conflict.
            let _ = self
                .s
                .store
                .put_text(at.scope, at.collection, &kept, text, h.written_at, None)
                .await
                .map_err(stored)?;
        }
        self.take(c, here).await
    }

    /// The copy written last: the server's taken, or this side's sent over it.
    async fn newest_wins(&mut self, c: &Change, here: Option<&Change>) -> Result<(), String> {
        match here {
            Some(h) if h.written_at > c.written_at => self.send_over(c).await,
            _ => self.take(c, here).await,
        }
    }

    /// Both copies to the plugin; its answer kept here and sent over the server's.
    async fn ask_plugin(&mut self, c: &Change, here: Option<&Change>) -> Result<(), String> {
        let request = MergeRequest { key: c.key.clone(), device: copy(here), server: copy(Some(c)) };
        let merged = crate::sync::merged(self.s, &c.plugin, &c.collection, &request).await?;
        let at = self.at(c);
        let live = here.filter(|h| h.body.is_some()).map(|h| h.version);
        let store = &self.s.store;
        let kept = match (&merged.body, live) {
            (Some(text), _) => {
                store.put_text(at.scope, at.collection, at.key, text, Utc::now(), Some(live.unwrap_or(0))).await
            }
            (None, Some(v)) => store.delete_doc(at.scope, at.collection, at.key, Some(v)).await.map(|r| r.map(|_| 0)),
            (None, None) => Ok(Ok(0)),
        };
        kept.map_err(stored)?.map_err(|_| format!("{}/{}/{} changed here meanwhile", c.plugin, c.collection, c.key))?;
        if merged.body.is_none() && c.body.is_none() {
            return store.set_sync_base(at, None).await.map_err(stored);
        }
        self.send_over(c).await
    }

    /// Marks this side's copy to be pushed over the server's `c`: at its
    /// version, or, deleted there, as a document it doesn't have.
    async fn send_over(&self, c: &Change) -> Result<(), String> {
        let base = c.body.as_ref().map(|_| Base { local: 0, remote: c.version });
        self.s.store.set_sync_base(self.at(c), base).await.map_err(stored)
    }

    // --- Settings ---

    /// The user's settings sent, merged there, and the answer merged here:
    /// each top-level key the one written last. Keys taken count as pulled.
    /// Where the user may not keep settings there, they stay here.
    async fn settings(&mut self) -> Result<(), String> {
        let store = &self.s.store;
        let (settings, written_at) = store.stamped_settings(&self.f.owner).await.map_err(stored)?;
        let sent = self.f.call(Method::POST, "/api/v1/sync/settings").json(&SyncedSettings { settings, written_at });
        let r = self.f.send(sent).await?;
        let refused = r.status() == StatusCode::FORBIDDEN;
        if self.f.settings_newly_refused(refused) {
            tracing::info!(server = %self.f.server, "following: the user may not keep settings there: they stay here");
        }
        if refused {
            return Ok(());
        }
        let r = self.f.succeeded(r).await?;
        let theirs: SyncedSettings = crate::body::json(r, ANSWER_MAX).await?;
        let (_, _, taken) =
            store.merge_settings(&self.f.owner, &theirs.settings, &theirs.written_at).await.map_err(stored)?;
        self.report.pulled += taken;
        Ok(())
    }

    // --- Pushing ---

    /// Sends what changed here since the cursor, which stays before the
    /// first change held.
    async fn push(&mut self) -> Result<(), String> {
        let store = &self.s.store;
        let mut cursor = store.sync_cursor(&self.f.server, &self.f.owner).await.map_err(stored)?;
        let (mut looked, mut held) = (cursor.pushed, false);
        loop {
            let page = store.changes_since(&self.f.owner, looked, 100).await.map_err(stored)?;
            if page.is_empty() {
                return Ok(());
            }
            for c in page {
                match self.push_one(&c).await? {
                    Pushed::On => {}
                    Pushed::Held => held = true,
                    Pushed::Stop => return Ok(()),
                }
                looked = c.seq;
                if !held {
                    cursor.pushed = looked;
                    store.set_sync_cursor(&self.f.server, &self.f.owner, cursor).await.map_err(stored)?;
                }
            }
        }
    }

    /// Sends the place `c` left; one the server won't or can't take now
    /// is held.
    async fn push_place(&mut self, c: &Change) -> Result<Pushed, String> {
        match send(self.s, self.f, c).await? {
            Sent::Settled(_) => {
                self.report.pushed += 1;
                return Ok(Pushed::On);
            }
            // Said beside the status.
            Sent::Refused(..) => {}
            Sent::Failed(why) => self.failed = Some(why),
        }
        Ok(Pushed::Held)
    }

    /// Sends `c` if it changed here and travels.
    async fn push_one(&mut self, c: &Change) -> Result<Pushed, String> {
        let base = match waiting(self.s, self.f, c).await? {
            Waits::No => return Ok(Pushed::On),
            Waits::Held => return Ok(Pushed::Held),
            Waits::Yes(_) if c.collection == PLACES => return self.push_place(c).await,
            Waits::Yes(base) => base,
        };
        if let Some(file) = files::named(self.s, c)
            && let Moved::Not(why) = files::send(self.s, self.f, &c.plugin, &file).await?
        {
            self.failed = Some(why);
            return Ok(Pushed::Held);
        }
        let at = self.at(c);
        let path = format!("/api/v1/sync/docs/{}/{}/{}", enc(&c.plugin), enc(&c.collection), enc(&c.key));
        let r = self.f.send(self.f.writing(c, &path, base)).await?;
        let seq = r.headers().get(SEQ_HEADER).and_then(|v| v.to_str().ok()?.parse().ok());
        let now = match (r.status(), &c.body) {
            (StatusCode::CONFLICT, _) => return Ok(Pushed::Stop),
            (s, Some(_)) if s.is_success() => {
                let w: Written = crate::body::json(r, ANSWER_MAX).await?;
                Some(Base { local: c.version, remote: w.version })
            }
            (s, None) if s.is_success() || s == StatusCode::NOT_FOUND => None,
            _ => return Err(format!("{} refused {path}: {}", self.f.server, crate::body::refusal(r).await)),
        };
        self.s.store.set_sync_base(at, now).await.map_err(stored)?;
        if let Some(seq) = seq {
            self.s.store.sync_seen_at(at, seq, true).await.map_err(stored)?;
        }
        self.report.pushed += 1;
        Ok(Pushed::On)
    }
}

pub(crate) fn stored(e: impl std::fmt::Display) -> String {
    tracing::error!(error = %e, "following: storage");
    "storage failed: see the server log".into()
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::env;

    use super::*;

    #[test]
    fn settings_refused_are_said_once_until_taken_again() {
        let f = Follow::new("http://a", "default");
        let said: Vec<bool> = [false, true, true, false, true].map(|r| f.settings_newly_refused(r)).into();
        assert_eq!(said, [false, true, false, false, true]);
    }

    /// Unchanged (`304`) isn't a redirect to sign in, and one to the same
    /// path (to https, say) is followed; a sign-in page isn't.
    #[tokio::test]
    async fn only_a_logins_answer_wants_a_login() {
        use axum::response::Redirect;
        let here = palantarr_sdk::testing::serve(Router::new().route("/page", get(|| async { "here" }))).await;
        let moved = format!("{here}/page");
        let app = Router::new()
            .route("/page", get(move || async move { Redirect::permanent(&moved) }))
            .route("/same", get(|| async { Status::NOT_MODIFIED }))
            .route("/refused", get(|| async { Status::FORBIDDEN }))
            .route("/none", get(|| async { Status::UNAUTHORIZED }))
            .route("/start", get(|| async { Redirect::to("/page") }));
        let url = palantarr_sdk::testing::serve(app).await;
        let http = client().build().unwrap();
        for (path, wants) in [("page", false), ("same", false), ("refused", false), ("none", true), ("start", true)] {
            let r = http.get(format!("{url}/{path}")).send().await.unwrap();
            assert_eq!(wants_login(&r), wants, "{path}: {}", r.status());
        }
        assert_eq!(http.get(format!("{url}/page")).send().await.unwrap().text().await.unwrap(), "here");
    }

    #[test]
    fn a_server_follows_another_only_when_told_and_for_its_one_user() {
        assert!(Follow::from_env(env(&[]), false).unwrap().is_none());
        let told = env(&[("PALANTARR_FOLLOWS", "https://palantarr.example/".into())]);
        let f = Follow::from_env(&told, false).unwrap().unwrap();
        assert_eq!((f.server.as_str(), f.owner.as_str()), ("https://palantarr.example", crate::auth::DEFAULT_USER));
        assert!(f.headers.is_empty());
        let refused = Follow::from_env(&told, true).err().unwrap();
        assert!(refused.contains("PALANTARR_REQUIRE_AUTH"), "{refused}");
        let not_an_address = env(&[("PALANTARR_FOLLOWS", "palantarr.example".into())]);
        assert!(Follow::from_env(not_an_address, false).is_err());
        let with_token = env(&[
            ("PALANTARR_FOLLOWS", "http://10.0.0.2:8080".into()),
            ("PALANTARR_FOLLOWS_TOKEN", " t0ken\n".into()),
        ]);
        let f = Follow::from_env(with_token, false).unwrap().unwrap();
        assert_eq!(f.headers.get("authorization").unwrap(), "Bearer t0ken");
    }
}
