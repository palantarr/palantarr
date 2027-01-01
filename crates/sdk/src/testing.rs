//! A server for a plugin's tests to run against, in memory: it registers
//! plugins, keeps their store (with versions, conflicts, pages, queries, the
//! collections it allows and its largest document, as the real one), records
//! the events they send and the merged views they ask for (answering none)
//! and answers their brokered
//! calls and launches as the test says. Any plugin can be tested
//! against it alone. A grant is taken to be its user's id: what a call with
//! grant `ada` keeps for its user is `store_of("ada")`'s.
//!
//! ```ignore
//! let server = FakeServer::start().await;
//! server.within(async { plugin.do_something().await }).await;
//! ```
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use serde_json::{Value, json};

use crate::{
    BrokerRequest, BrokerResponse, DOC_MAX_BYTES, DocQuery, EmitEvent, Launch, LaunchRequest, LaunchState, OutputLine,
    PluginEvent, RequestFor, RequestOutcome, RequestStatus,
    plugin::ImageResponse,
    runtime::{self, Host},
    store_query::{COLLECTION_RULE, collection_ok},
};

mod file_sets;
mod files;
mod kept;
pub mod memory;
mod moving;
mod named;
mod people;
mod policy;

pub use moving::{Moving, cut};

/// A document's owner (empty: the plugin's own), collection and key.
type At = (String, String, String);

type Broker = Box<dyn Fn(&BrokerRequest) -> Result<BrokerResponse, String> + Send + Sync>;

type Providers = Box<dyn Fn(&str, Option<&str>) -> Vec<String> + Send + Sync>;

type Launches = Box<dyn Fn(&LaunchRequest) -> Result<FakeLaunch, (u16, String)> + Send + Sync>;

/// A request a plugin sent another through a [`FakeServer`]: to whom,
/// what, and for whom (the grant's user, or the one it named on its own
/// account).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentRequest {
    pub plugin: String,
    pub asked: RequestFor,
    pub grant: Option<String>,
}

/// What a launch a [`FakeServer`] answers does ([`FakeServer::answer_launches`]).
#[derive(Clone, Debug, Default)]
pub struct FakeLaunch {
    /// The lines it writes, each `(on standard error, text)`.
    pub lines: Vec<(bool, String)>,
    pub exit_code: i32,
    /// How many times it's said to be running, asked how it's going,
    /// before it has exited.
    pub running_for: usize,
}

/// A launch a [`FakeServer`] was asked for: what it does, how often it's
/// been asked about, and whether it was stopped.
struct Launching {
    asked: LaunchRequest,
    does: FakeLaunch,
    polled: usize,
    stopped: bool,
}

/// Another plugin's image, by its plugin and reference.
type Images = BTreeMap<(String, String), ImageResponse>;

/// A read of another plugin's image: its plugin, its reference, and the query.
pub type ImageRead = (String, String, BTreeMap<String, String>);

#[derive(Default)]
struct Shared {
    /// Documents by owner, collection and key: their value and version.
    docs: Mutex<BTreeMap<At, (Value, i64)>>,
    events: Mutex<Vec<EmitEvent>>,
    /// While set, every store call fails with this.
    failing: Mutex<Option<String>>,
    /// While set, every store write (put, delete) fails with this.
    failing_writes: Mutex<Option<String>>,
    broker: Mutex<Option<Broker>>,
    /// Who takes each capability (and media type), as `broker/providers`
    /// answers; unset, no one.
    providers: Mutex<Option<Providers>>,
    /// While set, every brokered call is refused as this permission (a
    /// capability) not approved.
    unapproved: Mutex<Option<String>>,
    /// The merged views asked for, each with its media types.
    views: Mutex<Vec<(String, Vec<String>)>>,
    /// The users each event (by id) is hidden from: the rest hear it.
    hidden: Mutex<BTreeMap<String, Vec<String>>>,
    /// The users each item (by id) is refused to by their policies: the
    /// rest may request it.
    refused: Mutex<BTreeMap<String, Vec<String>>>,
    /// The requests plugins sent, oldest first.
    sent: Mutex<Vec<SentRequest>>,
    images: Mutex<Images>,
    /// The images plugins read, oldest first.
    image_reads: Mutex<Vec<ImageRead>>,
    /// Answers launches; unset, there's no launcher.
    launches: Mutex<Option<Launches>>,
    /// The launches asked for, in order.
    launched: Mutex<Vec<Launching>>,
    /// What it keeps offline.
    offline: Mutex<kept::Offline>,
    /// Users' files by whose and digest, as much as there is of each.
    files: Mutex<BTreeMap<(String, String), Vec<u8>>>,
    cut_off: Mutex<files::CutOff>,
    /// Its plugins' file sets.
    file_sets: Mutex<file_sets::Files>,
    policies: policy::Policies,
    named: named::Named,
    people: people::People,
}

/// An in-memory server; see the module.
pub struct FakeServer {
    url: String,
    shared: Arc<Shared>,
    host: Host,
}

impl FakeServer {
    /// Listening on a loopback port.
    pub async fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let store = Router::new()
            .route("/api/v1/store/{scope}/{collection}", get(list).post(query))
            .route("/api/v1/store/{scope}/{collection}/{key}", get(read).put(write).delete(remove))
            .route("/api/v1/store/users", get(users))
            .route("/api/v1/store/users/{user}/{collection}", get(list).post(query))
            .route("/api/v1/store/users/{user}/{collection}/{key}", get(read).put(write).delete(remove))
            .layer(DefaultBodyLimit::max(DOC_MAX_BYTES));
        let app = Router::new()
            .route("/api/v1/plugins", post(named::registered))
            .route("/api/v1/settings/plugin", get(|| async { Json(json!({ "version": 1, "values": {} })) }))
            .merge(store)
            .route("/api/v1/me", get(people::me))
            .route("/api/v1/events", post(emitted))
            .route("/api/v1/events/{id}/hearers", post(hearers))
            .route("/api/v1/broker/call", post(brokered))
            .route("/api/v1/broker/providers", get(providers))
            .route("/api/v1/plugins/{plugin}/requests", post(requested))
            .route("/api/v1/plugins/{plugin}/requests/allowed", post(allowed))
            .route("/api/v1/plugin-images/{plugin}/{*reference}", get(plugin_image))
            .merge(kept::routes())
            .merge(files::routes())
            .merge(file_sets::routes())
            .merge(policy::routes())
            .route("/api/v1/launches", post(launch))
            .route("/api/v1/launches/{id}", get(launch_status))
            .route("/api/v1/launches/{id}/stop", post(stop_launch))
            .route("/api/v1/library/page", get(viewed))
            .route("/api/v1/search", get(viewed))
            .route("/api/v1/calendar", get(viewed))
            .layer(axum::middleware::from_fn_with_state(shared.clone(), files::cut_off))
            .with_state(shared.clone());
        let url = serve(app).await;
        let host = Host::new(&url, named::NOWHERE, None);
        FakeServer { url, shared, host }
    }

    /// Its plugin API.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// A host for a plugin registered with it.
    pub fn host(&self) -> Host {
        self.host.clone()
    }

    /// Runs `task` as a plugin of this server: [`runtime::host`] in it is
    /// [`Self::host`].
    pub async fn within<F: Future>(&self, task: F) -> F::Output {
        runtime::within(self.host(), task).await
    }

    /// Runs `task` as a plugin of a server of its own.
    pub async fn serving<F: Future>(task: F) -> F::Output {
        Self::start().await.within(task).await
    }

    /// The events plugins sent it, oldest first.
    pub fn events(&self) -> Vec<EmitEvent> {
        self.shared.events.lock().unwrap().clone()
    }

    /// The merged views (`library/page`, `search`, `calendar`) plugins asked
    /// for, oldest first, each with the media types asked (none: all).
    pub fn views(&self) -> Vec<(String, Vec<String>)> {
        self.shared.views.lock().unwrap().clone()
    }

    /// Hides the event `event_id` from `users`, as their policies would:
    /// [`Host::hearers`] leaves them out. Every other user hears every event.
    pub fn hide_event(&self, event_id: &str, users: &[&str]) {
        let users = users.iter().map(|u| (*u).to_owned()).collect();
        self.shared.hidden.lock().unwrap().insert(event_id.to_owned(), users);
    }

    /// Refuses item `item_id` to `users` by their policies from now on:
    /// they may not request it (`requests/allowed` says no, a request is
    /// refused as if it weren't there); anyone else may.
    pub fn refuse_item(&self, item_id: &str, users: &[&str]) {
        let users = users.iter().map(|u| (*u).to_owned()).collect();
        self.shared.refused.lock().unwrap().insert(item_id.to_owned(), users);
    }

    /// The requests plugins sent through it, oldest first: each taken
    /// (`requested`) unless refused.
    pub fn sent_requests(&self) -> Vec<SentRequest> {
        self.shared.sent.lock().unwrap().clone()
    }

    /// Fails every store call with `why` from now on; `None`, none.
    pub fn fail_store(&self, why: Option<&str>) {
        *self.shared.failing.lock().unwrap() = why.map(str::to_owned);
    }

    /// Fails every store write (put, delete) with `why` from now on, reads
    /// still answered; `None`, none.
    pub fn fail_store_writes(&self, why: Option<&str>) {
        *self.shared.failing_writes.lock().unwrap() = why.map(str::to_owned);
    }

    /// Answers brokered calls with `answer`: `Err` is the server failing.
    /// Unset, every call has no answers.
    pub fn answer_broker(
        &self,
        answer: impl Fn(&BrokerRequest) -> Result<BrokerResponse, String> + Send + Sync + 'static,
    ) {
        *self.shared.broker.lock().unwrap() = Some(Box::new(answer));
    }

    /// Answers who a brokered call would go to ([`Host::providers`]) with
    /// `answer`, given the capability and media type asked; unset, no one.
    pub fn answer_providers(&self, answer: impl Fn(&str, Option<&str>) -> Vec<String> + Send + Sync + 'static) {
        *self.shared.providers.lock().unwrap() = Some(Box::new(answer));
    }

    /// Serves `bytes` as `content_type` as another plugin's image
    /// `reference` ([`Host::plugin_image`]); any other is not found.
    pub fn image(&self, plugin: &str, reference: &str, content_type: &str, bytes: &[u8]) {
        self.serve_image(plugin, reference, ImageResponse::new(content_type, bytes.to_vec()));
    }

    /// Serves `image` (its headers too) as another plugin's image
    /// `reference` ([`Host::relayed_image`]); any other is not found.
    pub fn serve_image(&self, plugin: &str, reference: &str, image: ImageResponse) {
        self.shared.images.lock().unwrap().insert((plugin.to_owned(), reference.to_owned()), image);
    }

    /// The other plugins' images plugins read, oldest first, each with
    /// its query (the capability, media type and size asked).
    pub fn image_reads(&self) -> Vec<ImageRead> {
        self.shared.image_reads.lock().unwrap().clone()
    }

    /// Refuses brokered calls as `capability` not approved for the plugin,
    /// as the server does until an admin approves it.
    pub fn refuse_broker(&self, capability: &str) {
        *self.shared.unapproved.lock().unwrap() = Some(capability.to_owned());
    }

    /// Answers launches with `answer`: what each does, or its refusal (a
    /// status and why; a 403 is the program not approved, as
    /// `runs.<program>`). Unset, there's no launcher (501), as on a server
    /// in a container.
    pub fn answer_launches(
        &self,
        answer: impl Fn(&LaunchRequest) -> Result<FakeLaunch, (u16, String)> + Send + Sync + 'static,
    ) {
        *self.shared.launches.lock().unwrap() = Some(Box::new(answer));
    }

    /// The launches plugins asked for and were given, oldest first, each
    /// with whether it was stopped.
    pub fn launched(&self) -> Vec<(LaunchRequest, bool)> {
        self.shared.launched.lock().unwrap().iter().map(|l| (l.asked.clone(), l.stopped)).collect()
    }

    /// Launch `id` writes `text` now (on standard error if `stderr`), as
    /// a program does while it runs.
    pub fn launch_writes(&self, id: &str, stderr: bool, text: &str) {
        self.with_launch(id, |l| l.does.lines.push((stderr, text.to_owned())));
    }

    /// Launch `id` exits with `exit_code` now: it's said to have, asked next.
    pub fn launch_exits(&self, id: &str, exit_code: i32) {
        self.with_launch(id, |l| (l.does.running_for, l.does.exit_code) = (l.polled, exit_code));
    }

    fn with_launch(&self, id: &str, change: impl FnOnce(&mut Launching)) {
        let n: usize = id.strip_prefix("launch-").and_then(|n| n.parse().ok()).expect("a launch id: launch-<n>");
        change(self.shared.launched.lock().unwrap().get_mut(n - 1).expect("no such launch"));
    }

    /// `plugin`, served on a loopback port and registered with this server:
    /// a test calls it as the server would ([`Serving::call`]).
    pub async fn serve<P: runtime::Plugin>(&self, plugin: P) -> Serving {
        let bound = runtime::bind().await.expect("a loopback port");
        let url = bound.url.clone();
        let served = bound.serve(plugin, &self.url, None);
        served.host.register().await.expect("registered with the fake server");
        Serving { url, served: Some(served), http: Default::default() }
    }
}

/// A small deterministic generator (xorshift), so a failure is reproducible
/// from its seed (never 0).
pub struct Gen(pub u64);

impl Gen {
    #[allow(clippy::should_implement_trait)] // never ends
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// One of 0 to `n`, not itself.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// One of `from`.
    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// A plugin a [`FakeServer`] serves ([`FakeServer::serve`]); stopped when
/// dropped.
pub struct Serving {
    url: String,
    served: Option<runtime::Served>,
    http: crate::http::Client,
}

impl Serving {
    /// Where it listens.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Calls it at `path` (`/v1/app/...`, with any query) as the server
    /// would: for Ada (`ada@example.com`) with `permissions`
    /// (comma-separated), or for no one when `None`; with `body` as JSON.
    pub async fn call(
        &self,
        method: crate::http::Method,
        path: &str,
        permissions: Option<&str>,
        body: Option<&Value>,
    ) -> crate::http::Response {
        let mut req = self.http.request(method, format!("{}{path}", self.url)).header(crate::KEY_HEADER, "fake-key");
        if let Some(permissions) = permissions {
            req = req
                .header(crate::USER_HEADER, "ada@example.com")
                .header(crate::GRANT_HEADER, "ada@example.com")
                .header(crate::USER_PERMISSIONS_HEADER, permissions);
        }
        if let Some(body) = body {
            req = req.json(body).unwrap();
        }
        req.send().await.unwrap()
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if let Some(served) = self.served.take() {
            served.stop();
        }
    }
}

/// What the server answers a call on `collection` when it fails it: one it
/// wouldn't name, or while told to fail.
fn failed(s: &Shared, collection: &str) -> Option<Response> {
    if !collection_ok(collection) {
        return Some((StatusCode::BAD_REQUEST, Json(json!({ "error": COLLECTION_RULE }))).into_response());
    }
    let why = s.failing.lock().unwrap().clone()?;
    Some((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": why }))).into_response())
}

fn failed_write(s: &Shared, collection: &str) -> Option<Response> {
    failed(s, collection).or_else(|| {
        let why = s.failing_writes.lock().unwrap().clone()?;
        Some((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": why }))).into_response())
    })
}

/// Whose documents a store call reaches, and where: the plugin's own
/// (`plugin`), its caller's (`user`, by their grant) or a named user's
/// (`users/{user}`).
struct Reach {
    owner: String,
    collection: String,
    key: String,
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Reach {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &S) -> Result<Self, Response> {
        let Path(mut p) = Path::<BTreeMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let grant = parts.headers.get(crate::GRANT_HEADER).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let owner = match (p.remove("user"), p.remove("scope").as_deref()) {
            (Some(user), _) => user,
            (None, Some("plugin")) => String::new(),
            (None, Some("user")) => grant.ok_or_else(|| {
                (StatusCode::UNAUTHORIZED, Json(json!({ "error": "no grant for a user" }))).into_response()
            })?,
            _ => return Err(StatusCode::NOT_FOUND.into_response()),
        };
        Ok(Reach {
            owner,
            collection: p.remove("collection").unwrap_or_default(),
            key: p.remove("key").unwrap_or_default(),
        })
    }
}

impl Reach {
    fn at(self) -> At {
        (self.owner, self.collection, self.key)
    }
}

fn doc(key: &str, value: &Value, version: i64) -> Value {
    json!({ "key": key, "value": value, "version": version, "updated_at": Utc::now() })
}

#[derive(serde::Deserialize)]
struct Page {
    #[serde(default)]
    prefix: String,
    after: Option<String>,
    limit: Option<usize>,
}

async fn list(State(s): State<Arc<Shared>>, Reach { owner, collection, .. }: Reach, Query(q): Query<Page>) -> Response {
    if let Some(r) = failed(&s, &collection) {
        return r;
    }
    let limit = q.limit.unwrap_or(100).max(1);
    let docs = s.docs.lock().unwrap();
    let mut items: Vec<Value> = docs
        .iter()
        .filter(|((o, c, k), _)| *o == owner && *c == collection && k.starts_with(&q.prefix))
        .filter(|((_, _, k), _)| q.after.as_deref().is_none_or(|a| k.as_str() > a))
        .take(limit + 1)
        .map(|((_, _, k), (v, version))| doc(k, v, *version))
        .collect();
    let next = (items.len() > limit).then(|| {
        items.truncate(limit);
        items[limit - 1]["key"].as_str().unwrap_or_default().to_owned()
    });
    Json(json!({ "items": items, "next": next })).into_response()
}

async fn query(
    State(s): State<Arc<Shared>>,
    Reach { owner, collection, .. }: Reach,
    Json(q): Json<DocQuery>,
) -> Response {
    if let Some(r) = failed(&s, &collection) {
        return r;
    }
    let problems = q.problems();
    if !problems.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": problems.join("; ") }))).into_response();
    }
    let docs = s.docs.lock().unwrap();
    let mut found: Vec<(&String, &Value, i64)> = docs
        .iter()
        .filter(|((o, c, _), (v, _))| *o == owner && *c == collection && q.matches(v))
        .map(|((_, _, k), (v, version))| (k, v, *version))
        .collect();
    // In key order already: sorting is stable, so keys break ties.
    found.sort_by(|a, b| q.order(a.1, b.1));
    let total = found.len();
    let items: Vec<Value> = found
        .into_iter()
        .skip(q.offset as usize)
        .take(q.read_limit() as usize)
        .map(|(k, v, version)| doc(k, &q.project(v.clone()), version))
        .collect();
    Json(json!({ "items": items, "total": total })).into_response()
}

async fn read(State(s): State<Arc<Shared>>, reach: Reach) -> Response {
    let at = reach.at();
    if let Some(r) = failed(&s, &at.1) {
        return r;
    }
    match s.docs.lock().unwrap().get(&at) {
        Some((v, version)) => Json(doc(&at.2, v, *version)).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
    }
}

/// The conflict to answer if the write's expectation (`if-match`,
/// `if-none-match`) doesn't hold for a document at `version` (0: none).
fn conflict(headers: &HeaderMap, version: i64) -> Option<Response> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let holds = match (header("if-none-match"), header("if-match")) {
        (Some(_), _) => version == 0,
        (None, Some(want)) => want.trim_matches('"').parse::<i64>().is_ok_and(|w| w == version),
        (None, None) => true,
    };
    let current = (version > 0).then_some(version);
    (!holds).then(|| {
        (StatusCode::CONFLICT, Json(json!({ "error": "changed meanwhile", "current": current }))).into_response()
    })
}

async fn write(State(s): State<Arc<Shared>>, reach: Reach, headers: HeaderMap, Json(value): Json<Value>) -> Response {
    let at = reach.at();
    if let Some(r) = failed_write(&s, &at.1) {
        return r;
    }
    if let Some(refused) = files::not_held(&s, &at.0, &value) {
        return refused;
    }
    let mut docs = s.docs.lock().unwrap();
    let version = docs.get(&at).map_or(0, |(_, v)| *v);
    if let Some(conflict) = conflict(&headers, version) {
        return conflict;
    }
    s.named.wrote(&at, &value);
    docs.insert(at.clone(), (value, version + 1));
    Json(json!({ "key": at.2, "version": version + 1 })).into_response()
}

async fn remove(State(s): State<Arc<Shared>>, reach: Reach, headers: HeaderMap) -> Response {
    let at = reach.at();
    if let Some(r) = failed_write(&s, &at.1) {
        return r;
    }
    let mut docs = s.docs.lock().unwrap();
    let Some(version) = docs.get(&at).map(|(_, v)| *v) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(conflict) = conflict(&headers, version) {
        return conflict;
    }
    docs.remove(&at);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(serde::Deserialize)]
struct UsersOf {
    collection: String,
}

async fn users(State(s): State<Arc<Shared>>, Query(q): Query<UsersOf>) -> Response {
    if let Some(r) = failed(&s, &q.collection) {
        return r;
    }
    let docs = s.docs.lock().unwrap();
    let users: std::collections::BTreeSet<&String> =
        docs.keys().filter(|(o, c, _)| !o.is_empty() && *c == q.collection).map(|(o, _, _)| o).collect();
    Json(crate::StoreUsers { users: users.into_iter().cloned().collect() }).into_response()
}

async fn emitted(State(s): State<Arc<Shared>>, Json(event): Json<EmitEvent>) -> Json<PluginEvent> {
    let mut events = s.events.lock().unwrap();
    events.push(event.clone());
    Json(event.stamped(events.len().to_string(), "fake"))
}

/// Who of `users` would hear the event: those it isn't hidden from.
async fn hearers(
    State(s): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(users): Json<Vec<String>>,
) -> Json<Vec<String>> {
    let hidden = s.hidden.lock().unwrap().get(&id).cloned().unwrap_or_default();
    Json(users.into_iter().filter(|u| !hidden.contains(u)).collect())
}

/// The grant a call shows: its user's id (see the module).
fn grant_of(headers: &HeaderMap) -> Option<String> {
    headers.get(crate::GRANT_HEADER).and_then(|v| v.to_str().ok()).map(str::to_owned)
}

/// Whether `user` may request `item_id`: not refused them.
fn may_request(s: &Shared, user: Option<&str>, item_id: &str) -> bool {
    let refused = s.refused.lock().unwrap();
    !refused.get(item_id).is_some_and(|users| user.is_some_and(|u| users.iter().any(|r| r == u)))
}

async fn allowed(State(s): State<Arc<Shared>>, headers: HeaderMap, Json(asked): Json<RequestFor>) -> Json<Value> {
    let user = grant_of(&headers).or_else(|| asked.for_user.clone());
    Json(json!({ "allowed": may_request(&s, user.as_deref(), &asked.item.item_id) }))
}

/// A request, kept and taken unless refused.
async fn requested(
    State(s): State<Arc<Shared>>,
    Path(plugin): Path<String>,
    headers: HeaderMap,
    Json(asked): Json<RequestFor>,
) -> Response {
    let grant = grant_of(&headers);
    let user = grant.clone().or_else(|| asked.for_user.clone());
    if !may_request(&s, user.as_deref(), &asked.item.item_id) {
        let why = format!("{plugin}: no {} {} here", asked.item.media_type, asked.item.item_id);
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": why }))).into_response();
    }
    s.sent.lock().unwrap().push(SentRequest { plugin, asked, grant });
    Json(RequestOutcome { status: RequestStatus::Requested, message: None }).into_response()
}

/// A merged view, recorded and answered empty.
async fn viewed(
    State(s): State<Arc<Shared>>,
    uri: axum::http::Uri,
    Query(q): Query<BTreeMap<String, String>>,
) -> Json<Value> {
    let view = uri.path().trim_start_matches("/api/v1/").to_owned();
    let types = q.get("media_types").map(|t| t.split(',').map(str::to_owned).collect()).unwrap_or_default();
    s.views.lock().unwrap().push((view, types));
    let today = Utc::now().date_naive().to_string();
    let day = |k: &str| q.get(k).cloned().unwrap_or_else(|| today.clone());
    Json(json!({
        "start": day("start"), "end": day("end"),
        "entries": [], "items": [], "results": [], "fields": [], "failures": [],
        "rows": [], "total": 0, "offset": 0, "limit": 0, "facets": { "media_types": {}, "plugins": {}, "fields": {} },
    }))
}

async fn brokered(State(s): State<Arc<Shared>>, Json(asked): Json<BrokerRequest>) -> Response {
    if let Some(permission) = s.unapproved.lock().unwrap().clone() {
        let error = format!("not approved to use \"{permission}\": an admin approves it on the Plugins page");
        return (StatusCode::FORBIDDEN, Json(json!({ "error": error, "permission": permission }))).into_response();
    }
    let answered = s.broker.lock().unwrap().as_ref().map(|answer| answer(&asked));
    match answered {
        Some(Ok(answer)) => Json(answer).into_response(),
        Some(Err(why)) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": why }))).into_response(),
        None => Json(BrokerResponse::default()).into_response(),
    }
}

async fn providers(State(s): State<Arc<Shared>>, Query(q): Query<BTreeMap<String, String>>) -> Json<Vec<String>> {
    let (capability, media_type) = (q.get("capability").map_or("", String::as_str), q.get("media_types"));
    let answered =
        s.providers.lock().unwrap().as_ref().map(|answer| answer(capability, media_type.map(String::as_str)));
    Json(answered.unwrap_or_default())
}

async fn plugin_image(
    State(s): State<Arc<Shared>>,
    Path(at): Path<(String, String)>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    s.image_reads.lock().unwrap().push((at.0.clone(), at.1.clone(), query));
    let Some(image) = s.images.lock().unwrap().get(&at).cloned() else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "no such image" }))).into_response();
    };
    let headers = [("cache-control", image.cache_control), ("etag", image.etag)];
    let mut answer = ([("content-type", image.content_type)], image.body).into_response();
    for (name, value) in headers {
        if let Some(value) = value.and_then(|v| axum::http::HeaderValue::from_str(&v).ok()) {
            answer.headers_mut().insert(name, value);
        }
    }
    answer
}

async fn launch(State(s): State<Arc<Shared>>, Json(asked): Json<LaunchRequest>) -> Response {
    let answered = s.launches.lock().unwrap().as_ref().map(|answer| answer(&asked));
    let does = match answered {
        None => {
            let error = "no launcher here: only a server on the user's own machine runs programs";
            return (StatusCode::NOT_IMPLEMENTED, Json(json!({ "error": error }))).into_response();
        }
        Some(Err((403, error))) => {
            let permission = format!("runs.{}", asked.program);
            return (StatusCode::FORBIDDEN, Json(json!({ "error": error, "permission": permission }))).into_response();
        }
        Some(Err((status, error))) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            return (status, Json(json!({ "error": error }))).into_response();
        }
        Some(Ok(does)) => does,
    };
    let mut launched = s.launched.lock().unwrap();
    let id = format!("launch-{}", launched.len() + 1);
    let answer = Launch { id, program: asked.program.clone(), template: asked.template.clone(), ..Default::default() };
    launched.push(Launching { asked, does, polled: 0, stopped: false });
    (StatusCode::CREATED, Json(answer)).into_response()
}

/// Launch `id` (`launch-<n>`) as it is now, its lines after `after`, and
/// asked about once more if `polled`.
fn launch_now(s: &Shared, id: &str, after: u64, polled: bool) -> Option<Launch> {
    let n: usize = id.strip_prefix("launch-")?.parse().ok()?;
    let mut launched = s.launched.lock().unwrap();
    let l = launched.get_mut(n.checked_sub(1)?)?;
    let running = !l.stopped && l.polled < l.does.running_for;
    l.polled += usize::from(polled);
    let lines = l.does.lines.iter().enumerate().map(|(i, (stderr, text))| OutputLine {
        n: i as u64 + 1,
        stderr: *stderr,
        text: text.clone(),
    });
    let (state, exit_code) = match (l.stopped, running) {
        (true, _) => (LaunchState::Stopped, None),
        (false, true) => (LaunchState::Running, None),
        (false, false) => (LaunchState::Exited, Some(l.does.exit_code)),
    };
    Some(Launch {
        id: id.to_owned(),
        program: l.asked.program.clone(),
        template: l.asked.template.clone(),
        state,
        exit_code,
        lines: lines.filter(|line| line.n > after).collect(),
        ..Default::default()
    })
}

fn no_launch(id: &str) -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "error": format!("no launch {id} of yours") }))).into_response()
}

async fn launch_status(
    State(s): State<Arc<Shared>>,
    Path(id): Path<String>,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let after = q.get("after").and_then(|a| a.parse().ok()).unwrap_or(0);
    launch_now(&s, &id, after, true).map_or_else(|| no_launch(&id), |l| Json(l).into_response())
}

async fn stop_launch(State(s): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    let n = id.strip_prefix("launch-").and_then(|n| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(1));
    if let Some(n) = n
        && let Some(l) = s.launched.lock().unwrap().get_mut(n)
    {
        l.stopped = true;
    }
    launch_now(&s, &id, u64::MAX, false).map_or_else(|| no_launch(&id), |l| Json(l).into_response())
}

/// A request an [`Upstream`] was asked.
#[derive(Clone, Debug)]
pub struct Asked {
    pub method: String,
    /// Without the query.
    pub path: String,
    /// The raw query, without `?`; empty for none.
    pub query: String,
    /// Header names lower-case.
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Asked {
    /// Asked with `method` for `path` or under it.
    pub fn is(&self, method: &str, path: &str) -> bool {
        self.method.eq_ignore_ascii_case(method) && self.path.starts_with(path)
    }

    /// A header's value, by any case of its name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }

    /// A query parameter's value, decoded.
    pub fn query_value(&self, name: &str) -> Option<String> {
        let at = reqwest::Url::parse(&format!("http://upstream/?{}", self.query)).ok()?;
        at.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned())
    }

    /// The body as JSON (`null` when it isn't).
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The body as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// What an [`Upstream`] answers.
#[derive(Clone, Debug)]
pub struct Answer {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    /// A file this long in place of `body`, made as it's read.
    pub file: Option<u64>,
}

impl Answer {
    /// `200`, with `value` as JSON.
    pub fn json(value: impl serde::Serialize) -> Self {
        Self::text("application/json", serde_json::to_string(&value).unwrap_or_default())
    }

    /// `200`, with `body` as `content_type`.
    pub fn text(content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self { status: 200, content_type: content_type.into(), body: body.into(), headers: vec![], file: None }
    }

    /// `status`, with no body.
    pub fn status(status: u16) -> Self {
        Self { status, content_type: "text/plain".into(), body: vec![], headers: vec![], file: None }
    }

    /// `200`, with a file `size` long, whose bytes are made as they're read:
    /// of any size, for what holds a file it should pass on.
    pub fn file(content_type: &str, size: u64) -> Self {
        Self { file: Some(size), ..Self::text(content_type, vec![]) }
    }

    pub fn with_status(self, status: u16) -> Self {
        Self { status, ..self }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

type Answering = Arc<dyn Fn(Asked) -> std::pin::Pin<Box<dyn Future<Output = Answer> + Send>> + Send + Sync>;

/// How many files are being sent; one more for each [`Sending::one`].
#[derive(Clone, Default)]
struct Sending(Arc<std::sync::atomic::AtomicUsize>);

impl Sending {
    fn one(&self) -> Self {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.clone()
    }
}

/// One file sent, or its reader gone.
struct Sent(Sending);

impl Drop for Sent {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A fake of an outside service on a loopback port, answering each request
/// as `answer` says and keeping what it was asked.
pub struct Upstream {
    url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
    sending: Sending,
}

impl Upstream {
    pub async fn start(answer: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Self {
        Self::serving(move |asked| std::future::ready(answer(&asked))).await
    }

    /// As [`Upstream::start`], answering in its own time (passing each
    /// request on, say).
    pub async fn serving<F>(answer: impl Fn(Asked) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Answer> + Send + 'static,
    {
        let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
        let answer: Answering = Arc::new(move |asked| Box::pin(answer(asked)));
        let sending = Sending::default();
        let state = (answer, asked.clone(), sending.clone());
        let app = Router::new().fallback(answered).with_state(state);
        let url = serve(app).await;
        Upstream { url, asked, sending }
    }

    /// Where it listens, without a trailing slash.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Everything it was asked, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().map(|a| a.clone()).unwrap_or_default()
    }

    /// How many of its files ([`Answer::file`]) are being read now.
    pub fn sending(&self) -> usize {
        self.sending.0.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Lets go what it was asked so far, for a test that counts what a
    /// plugin holds, not this.
    pub fn forget_asked(&self) {
        *self.asked.lock().unwrap() = vec![];
    }
}

/// `size` bytes, a part made as each is asked for, `sending` held until the
/// last or its reader is gone.
fn made(size: u64, sending: Sent) -> impl futures::Stream<Item = Result<Vec<u8>, std::io::Error>> {
    const PART: u64 = 64 << 10;
    futures::stream::unfold((size, sending), |(left, sending)| async move {
        let part = left.min(PART);
        (part > 0).then(|| (Ok(vec![7; part as usize]), (left - part, sending)))
    })
}

/// What the fake server answers with, keeps of what it's asked and is sending.
type Answers = (Answering, Arc<Mutex<Vec<Asked>>>, Sending);

async fn answered(State((answer, asked, sending)): State<Answers>, request: axum::extract::Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX).await.map(|b| b.to_vec()).unwrap_or_default();
    let it = Asked {
        method: parts.method.to_string(),
        path: parts.uri.path().to_owned(),
        query: parts.uri.query().unwrap_or_default().to_owned(),
        headers: parts
            .headers
            .iter()
            .map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap_or_default().to_owned()))
            .collect(),
        body,
    };
    if let Ok(mut all) = asked.lock() {
        all.push(it.clone());
    }
    let a = answer(it).await;
    let mut out = Response::builder()
        .status(StatusCode::from_u16(a.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR))
        .header("content-type", a.content_type);
    for (k, v) in a.headers {
        out = out.header(k, v);
    }
    let body = match a.file {
        None => axum::body::Body::from(a.body),
        Some(size) => {
            out = out.header("content-length", size);
            axum::body::Body::from_stream(made(size, Sent(sending.one())))
        }
    };
    out.body(body).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// A test's own folder: new and empty, and removed when dropped.
pub struct TempDir(std::path::PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("palantarr-{label}-{}-{nanos}-{seq}", std::process::id()));
        // A process id comes round again: never one a past run left.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary folder");
        TempDir(path)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What's logged on this thread while it's held, as text ([`Logs::text`]):
/// a test of what fails being said. A `#[tokio::test]` runs on one thread.
pub struct Logs {
    out: Arc<Mutex<Vec<u8>>>,
    _held: tracing::subscriber::DefaultGuard,
}

impl Logs {
    pub fn capture() -> Self {
        Self::down_to(tracing::Level::INFO)
    }

    /// [`Logs::capture`], of `level` and above.
    pub fn down_to(level: tracing::Level) -> Self {
        // tracing caches each callsite's interest the first time it's hit:
        // hit by another thread with no subscriber while this one is being
        // set, it can be cached as never, and this capture miss it. A
        // global subscriber taking everything means no callsite is ever never.
        static EVERY_CALLSITE: std::sync::Once = std::sync::Once::new();
        EVERY_CALLSITE.call_once(|| {
            let _ = tracing::subscriber::set_global_default(Everything);
        });
        let out = Arc::new(Mutex::new(Vec::new()));
        let to = LogBuffer(out.clone());
        let subscriber = tracing_subscriber::fmt().with_writer(move || to.clone()).with_ansi(false);
        let subscriber = subscriber.with_max_level(level).finish();
        Logs { out, _held: tracing::subscriber::set_default(subscriber) }
    }

    /// Everything logged so far.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.out.lock().unwrap()).into_owned()
    }
}

/// Takes everything said, and keeps nothing. Not a `Registry`: that one
/// panics at a span it never saw, and a thread uncaptured closes one of a
/// capture's when it lets go of the last span within it, under its own
/// subscriber. A database's thread did, holding what the next to read then
/// waited on for good.
struct Everything;

impl tracing::Subscriber for Everything {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, _: &tracing::Event<'_>) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[derive(Clone)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `plugin`'s manifest, held sound: it's `id`'s, has no problems, and its
/// docs have a README.
pub fn sound_manifest(plugin: &impl runtime::Plugin, id: &str) -> crate::Manifest {
    let m = plugin.manifest();
    assert_eq!(m.id, id);
    assert_eq!(m.problems(), Vec::<String>::new());
    assert!(plugin.doc_file("README.md").is_some(), "{id} has a README");
    m
}

/// Asserts `m` declares no problems and requires exactly the settings
/// `required`, in order.
pub fn requires(m: &crate::Manifest, required: &[&str]) {
    assert!(m.problems().is_empty(), "{:?}", m.problems());
    let declared: Vec<_> = m.settings.iter().filter(|s| s.required).map(|s| s.id.as_str()).collect();
    assert_eq!(declared, required, "{}'s required settings", m.id);
}

/// What `library` answers, held to what `m` says of it: that it's
/// everyone's. Two users are answered the same, and something.
pub async fn everyones_library<E: std::fmt::Debug>(
    m: &crate::Manifest,
    library: impl AsyncFn() -> Result<Vec<crate::Item>, E>,
) -> Vec<crate::Item> {
    let said = m.offers.iter().find(|o| o.capability == crate::service::LIBRARY).is_some_and(|o| o.everyones);
    assert!(said, "{} says its library is everyone's", m.id);
    let asked = async |user: &str| runtime::Acting::of(user, user).run(library()).await.unwrap();
    let (ada, bob) = (asked("ada").await, asked("bob").await);
    assert!(!ada.is_empty(), "{} holds something", m.id);
    assert_eq!(json!(ada), json!(bob), "{}'s library is the same for two users", m.id);
    ada
}

/// The one item `plugin`'s library holds, a `media_type`, and the one
/// entry its calendar has in `month`: held to there being one of each.
pub async fn one_of_each<V: crate::integration::Views>(
    plugin: &V,
    c: &V::Config,
    media_type: &str,
    month: crate::CalendarQuery,
) -> (crate::Item, crate::CalendarEntry) {
    let mut library = plugin.library(c, crate::LibraryQuery::default()).await.unwrap();
    assert_eq!(library.len(), 1, "one item: {library:?}");
    assert_eq!(library[0].media_type, media_type);
    (library.remove(0), one_dated(plugin, c, month).await)
}

/// The one entry `plugin`'s calendar has in `month`: held to there being
/// one.
pub async fn one_dated<V: crate::integration::Views>(
    plugin: &V,
    c: &V::Config,
    month: crate::CalendarQuery,
) -> crate::CalendarEntry {
    let mut calendar = plugin.calendar(c, month).await.unwrap();
    assert_eq!(calendar.len(), 1, "one entry: {calendar:?}");
    calendar.remove(0)
}

/// What `plugin`'s `progress` lists, asked with nothing.
pub async fn progressed<W: crate::integration::Watching>(plugin: &W, c: &W::Config) -> Vec<Value> {
    let answer = plugin.progress(c, json!({})).await.unwrap();
    answer["items"].as_array().expect("its items").clone()
}

/// The bytes `plugin` serves for the asset `id`.
pub async fn asset_bytes<A: crate::integration::Assets>(plugin: &A, c: &A::Config, id: &str) -> Vec<u8> {
    plugin.asset(c, id, None).await.unwrap().bytes().await.unwrap().bytes
}

/// An item of `media_type` asked for its artwork by `ids` (scheme, id), for
/// `roles` (none: every role).
pub fn artwork_lookup(media_type: &str, ids: &[(&str, &str)], roles: Vec<crate::ArtworkRole>) -> crate::ArtworkLookup {
    crate::ArtworkLookup {
        media_type: media_type.into(),
        external_ids: ids.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        roles,
        ..Default::default()
    }
}

/// The cover `plugin` resolves for each of `items`, in order: none where it
/// has none.
pub async fn resolved_covers<A: crate::integration::Artwork>(
    plugin: &A,
    c: &A::Config,
    items: Vec<crate::ArtworkLookup>,
) -> Vec<Option<String>> {
    let got = plugin.artwork_resolve(c, crate::ArtworkResolveRequest { items }).await.expect("artwork resolves");
    got.into_iter().map(|mut m| m.roles.remove(&crate::ArtworkRole::Cover)).collect()
}

/// An item from `plugin`, its id its title, with `fields` (a JSON object).
pub fn item(
    plugin: &str,
    media_type: &str,
    title: &str,
    available: bool,
    fields: Value,
) -> crate::FromPlugin<crate::Item> {
    crate::FromPlugin {
        plugin: plugin.into(),
        item: crate::Item {
            id: title.into(),
            media_type: media_type.into(),
            title: title.into(),
            available,
            fields: serde_json::from_value(fields).expect("fields are an object"),
            ..Default::default()
        },
    }
}

/// Serves `app` on a loopback port for the rest of the test: its URL
/// (`http://127.0.0.1:<port>`).
pub async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");
    let url = format!("http://{}", listener.local_addr().expect("its address"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

/// How long what's meant to come is waited for: a machine however busy gets
/// there, so only what never comes takes it. A short limit is for what isn't
/// meant to come.
pub const COMES_IN: std::time::Duration = std::time::Duration::from_secs(60);

/// What `f` comes to, which it's meant to, within [`COMES_IN`]; else a
/// failure naming `what` never came.
pub async fn comes<T>(what: &str, f: impl Future<Output = T>) -> T {
    tokio::time::timeout(COMES_IN, f).await.unwrap_or_else(|_| panic!("not in {COMES_IN:?}: {what}"))
}

/// A folder that doesn't answer, as a share whose machine went away doesn't,
/// until it's [`back`](Self::back): what asks
/// [`answering`](crate::answering) of it is told so at once, so nothing need
/// be timed.
#[cfg(feature = "plugin")]
pub struct Hung {
    folder: std::path::PathBuf,
    /// Whose end lets the touch stuck on it go.
    held: std::sync::mpsc::Sender<()>,
}

#[cfg(feature = "plugin")]
impl Hung {
    pub async fn at(folder: &std::path::Path) -> Self {
        let (held, until) = std::sync::mpsc::channel::<()>();
        let stuck = move || until.recv().is_ok();
        let told = crate::answering::within(folder, std::time::Duration::from_millis(10), stuck).await;
        assert!(told.is_err(), "it doesn't answer");
        Self { folder: folder.to_path_buf(), held }
    }

    /// It answers again.
    pub async fn back(self) {
        drop(self.held);
        let answers = eventually(|| crate::answering::answers(&self.folder, COMES_IN), Result::is_ok).await;
        assert!(answers.is_ok(), "{answers:?}");
    }
}

/// Asks `probe` every 25 ms until `done` holds of its answer, for as long as
/// [`COMES_IN`]: the last answer, done or not, so the caller's assertion says
/// what it was.
pub async fn eventually<T, F: Future<Output = T>>(probe: impl FnMut() -> F, done: impl Fn(&T) -> bool) -> T {
    eventually_within(COMES_IN, std::time::Duration::from_millis(25), probe, done).await
}

/// [`eventually`], asking every `every` for up to `within`: for what takes
/// longer than a fake (a real upstream), never to wait a shorter while.
pub async fn eventually_within<T, F: Future<Output = T>>(
    within: std::time::Duration,
    every: std::time::Duration,
    mut probe: impl FnMut() -> F,
    done: impl Fn(&T) -> bool,
) -> T {
    let until = std::time::Instant::now() + within;
    loop {
        let answer = probe().await;
        if done(&answer) || std::time::Instant::now() >= until {
            return answer;
        }
        tokio::time::sleep(every).await;
    }
}

/// The client a test asks with: one for all it asks, so that a connection is
/// used again. A client each opens one each, and a closed one's port stays
/// taken for minutes: the suites run the machine out of them. Kept for its
/// runtime, which its connections end with.
#[cfg(feature = "plugin")]
pub fn client() -> reqwest::Client {
    use crate::sync::Locked as _;
    const KEPT: usize = 64;
    static CLIENTS: Mutex<Vec<(tokio::runtime::Id, reqwest::Client)>> = Mutex::new(vec![]);
    let runtime = tokio::runtime::Handle::current().id();
    let mut clients = CLIENTS.locked();
    if let Some((_, client)) = clients.iter().find(|(id, _)| *id == runtime) {
        return client.clone();
    }
    let client = reqwest::Client::new();
    clients.truncate(KEPT - 1);
    clients.insert(0, (runtime, client.clone()));
    client
}

/// A plugin's client whose first request panics, as a fault in the plugin's
/// own work would; every one after it is sent.
pub fn faulty_client() -> crate::http::Client {
    let faulty = std::sync::atomic::AtomicBool::new(true);
    crate::http::Client::builder()
        .only_where(move |_| {
            assert!(!faulty.swap(false, std::sync::atomic::Ordering::SeqCst), "a fault, as the test asked");
            true
        })
        .build()
}

/// What `begin` gives, run in a runtime of its own that's then gone with
/// every task begun there, wherever each had got to: as a server that's
/// stopped drops them.
pub async fn cut_off<T: Send + 'static>(begin: impl Future<Output = T> + Send + 'static) -> T {
    let mut threads = tokio::runtime::Builder::new_multi_thread();
    // One: with a second, a task is run again as what it waits on is
    // dropped, and ends by that failing, not cut off.
    let rt = threads.worker_threads(1).enable_all().build().unwrap();
    let begun = rt.spawn(begin).await.unwrap();
    let gone = move || rt.shutdown_timeout(std::time::Duration::from_secs(20));
    tokio::task::spawn_blocking(gone).await.unwrap();
    begun
}

/// Holds what several share the wait for to this: whoever is first, gone (a
/// page closed) at any point they wait at, leaves none of the rest waiting.
/// `begin` gives the first and the rest, afresh each time: the first is
/// dropped the first time it waits, then the second, until it's answered.
/// What the rest are answered each time is `held` to what it should be; one
/// never answered fails. How many points there were.
pub async fn first_leaves<F: Future, R: Future>(
    begin: impl AsyncFn() -> (F, Vec<R>),
    held: impl Fn(Vec<R::Output>),
) -> usize {
    first_leaves_within(COMES_IN, begin, held).await
}

/// [`first_leaves`], the rest answered `within`: for what gives up waiting by
/// itself, later than that.
pub async fn first_leaves_within<F: Future, R: Future>(
    within: std::time::Duration,
    begin: impl AsyncFn() -> (F, Vec<R>),
    held: impl Fn(Vec<R::Output>),
) -> usize {
    for point in 1.. {
        let (first, rest) = begin().await;
        let (mut first, mut rest) = (Box::pin(first), Box::pin(futures::future::join_all(rest)));
        let (mut waited, mut told) = (0, None);
        let answered = std::future::poll_fn(|cx| {
            if first.as_mut().poll(cx).is_ready() {
                return std::task::Poll::Ready(true);
            }
            waited += 1;
            if let (None, std::task::Poll::Ready(all)) = (&told, rest.as_mut().poll(cx)) {
                told = Some(all);
            }
            if waited >= point { std::task::Poll::Ready(false) } else { std::task::Poll::Pending }
        });
        let answered = answered.await;
        drop(first);
        held(match told {
            Some(all) => all,
            None => tokio::time::timeout(within, rest)
                .await
                .unwrap_or_else(|_| panic!("the first gone at wait {point}, the rest are never answered")),
        });
        if answered {
            return point;
        }
    }
    unreachable!("it's answered at some point")
}

/// An NDJSON answer's lines, each read as JSON (the Doctor's: each check,
/// then its summary).
pub fn ndjson(text: &str) -> Vec<Value> {
    text.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}"))).collect()
}

/// The Doctor's checks among its lines: those with an `id`.
pub fn doctor_checks(text: &str) -> Vec<Value> {
    ndjson(text).into_iter().filter(|l| l.get("id").is_some()).collect()
}

/// A command line of `words`, as a process is given its arguments.
pub fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

/// An environment holding just `pairs`, to read as a process's would be.
pub fn env(pairs: &[(&str, String)]) -> impl Fn(&str) -> Option<String> + use<> {
    let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
    move |k| pairs.iter().find(|(name, _)| name == k).map(|(_, v)| v.clone())
}
