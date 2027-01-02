//! Plugin event stream, browser SSE live updates, and plugin event
//! subscriptions with bounded retries.

use std::{
    collections::{HashMap, VecDeque},
    convert::Infallible,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use chrono::Utc;
use futures::stream::{Stream, StreamExt as _};
use palantarr_api::CustomFrontend;
use palantarr_sdk::{
    API_VERSION, EmitEvent, ItemRef, PluginEvent, PolicyItem, event_matches, events::HEARERS_MAX, is_capability_name,
};
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::{
    api::{AppState, error},
    auth::{PluginCaller, User},
    media::PLUGIN_TIMEOUT,
    registry::Plugin,
    users::{Can, ToBrowse},
};
use palantarr_sdk::sync::{Locked as _, RwLocked as _};

const BUS_CAPACITY: usize = 256;
const RECENT_CAPACITY: usize = 100;
/// How many events a plugin may send at once, and how often it earns
/// another.
const EMIT_BURST: u32 = 100;
const EMIT_EVERY: Duration = Duration::from_millis(50);

/// A published event, and its item as its plugin describes it to the
/// policies: looked up once, as the server, for every browser deciding
/// whether its user hears of it.
pub struct Published {
    pub event: PluginEvent,
    /// None inside: the plugin couldn't describe it (or is gone).
    described: tokio::sync::OnceCell<Option<PolicyItem>>,
}

impl Published {
    fn new(event: PluginEvent) -> Self {
        Published { event, described: tokio::sync::OnceCell::new() }
    }
}

/// What a plugin may still send: a bucket of [`EmitLimit::burst`], one
/// more each [`EmitLimit::every`].
#[derive(Clone, Copy)]
struct EmitLimit {
    burst: u32,
    every: Duration,
}

struct Bucket {
    left: u32,
    since: Instant,
}

/// In-memory event bus fanning plugin events out to connected SSE browsers and
/// keeping a small ring buffer for `Last-Event-ID` reconnect catch-up.
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<Arc<Published>>,
    recent: Arc<RwLock<VecDeque<Arc<Published>>>>,
    boot_prefix: Arc<String>,
    seq: Arc<AtomicU64>,
    retry_delays: Arc<Vec<Duration>>,
    /// How long one delivery may take before it's tried again.
    delivery_timeout: Duration,
    /// True once the server is stopping: open streams end, so shutdown
    /// doesn't wait on browsers that never hang up.
    closing: Arc<tokio::sync::watch::Sender<bool>>,
    limit: EmitLimit,
    buckets: Arc<Mutex<HashMap<String, Bucket>>>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(vec![Duration::from_millis(200), Duration::from_millis(600)])
    }
}

impl EventBus {
    pub fn new(retry_delays: Vec<Duration>) -> Self {
        let (tx, _) = broadcast::channel(BUS_CAPACITY);
        let boot_prefix = format!("{}", Utc::now().timestamp_millis());
        EventBus {
            tx,
            recent: Arc::new(RwLock::new(VecDeque::with_capacity(RECENT_CAPACITY))),
            boot_prefix: Arc::new(boot_prefix),
            seq: Arc::new(AtomicU64::new(0)),
            retry_delays: Arc::new(retry_delays),
            delivery_timeout: PLUGIN_TIMEOUT,
            closing: Arc::new(tokio::sync::watch::Sender::new(false)),
            limit: EmitLimit { burst: EMIT_BURST, every: EMIT_EVERY },
            buckets: Default::default(),
        }
    }

    /// Lets a plugin send `burst` events at once, and one more each `every`.
    pub fn with_emit_limit(mut self, burst: u32, every: Duration) -> Self {
        self.limit = EmitLimit { burst, every };
        self
    }

    /// Waits `timeout` on a delivery (not [`PLUGIN_TIMEOUT`]) before trying
    /// it again.
    pub fn with_delivery_timeout(mut self, timeout: Duration) -> Self {
        self.delivery_timeout = timeout;
        self
    }

    /// Ends every open stream, now and for any opened after: the server is
    /// stopping, and browsers reconnect to the next one.
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// True once the server is stopping ([`EventBus::close`]).
    pub(crate) fn closing(&self) -> tokio::sync::watch::Receiver<bool> {
        self.closing.subscribe()
    }

    /// Stamps `id` and `at`, records the event in the ring buffer, and
    /// broadcasts it to all active SSE subscribers.
    pub fn publish(&self, plugin: &str, emit: EmitEvent) -> PluginEvent {
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let event = emit.stamped(format!("{}-{n}", self.boot_prefix), plugin);
        let published = Arc::new(Published::new(event.clone()));
        {
            let mut recent = self.recent.writing();
            if recent.len() >= RECENT_CAPACITY {
                recent.pop_front();
            }
            recent.push_back(published.clone());
        }
        let _ = self.tx.send(published);
        event
    }

    /// Whether `plugin` may send another event now: taking it if so.
    fn may_emit(&self, plugin: &str) -> bool {
        let EmitLimit { burst, every } = self.limit;
        let mut buckets = self.buckets.locked();
        let b = buckets.entry(plugin.to_owned()).or_insert_with(|| Bucket { left: burst, since: Instant::now() });
        let earned = u32::try_from(b.since.elapsed().as_nanos() / every.as_nanos().max(1)).unwrap_or(u32::MAX);
        if earned > 0 {
            b.left = b.left.saturating_add(earned).min(burst);
            b.since = if b.left == burst { Instant::now() } else { b.since + every * earned };
        }
        let ok = b.left > 0;
        b.left = b.left.saturating_sub(1);
        ok
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Arc<Published>> {
        self.tx.subscribe()
    }

    /// The event `id`, if it's still in the ring buffer.
    fn find(&self, id: &str) -> Option<Arc<Published>> {
        self.recent.reading().iter().find(|e| e.event.id == id).cloned()
    }

    /// Events published after `last_id` that are still in the ring buffer.
    fn since(&self, last_id: &str) -> Vec<Arc<Published>> {
        let recent = self.recent.reading();
        let Some(pos) = recent.iter().position(|e| e.event.id == last_id) else {
            return vec![];
        };
        recent.iter().skip(pos + 1).cloned().collect()
    }

    pub fn retry_delays(&self) -> &[Duration] {
        &self.retry_delays
    }
}

/// `POST /api/v1/events` (plugin port): plugin emits a change event.
///
/// The core invalidates caches for the emitting plugin, broadcasts the stamped
/// event to SSE browsers, and asynchronously delivers it to every other live
/// plugin with an approved subscription matching `event.kind` (see
/// [`subscribers`]). A kind the SDK keeps to the plugins offering a
/// capability (`events::sent_only_offering`) is refused from any plugin not
/// serving it (`broker::serves`: offering it, switched on and set up), and
/// a plugin sending faster than the bus's limit is refused.
pub async fn emit(caller: PluginCaller, State(s): State<AppState>, Json(body): Json<EmitEvent>) -> Response {
    if !is_capability_name(&body.kind) {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("invalid event kind {:?}: use lower-case letters, digits, '.', '-' or '_'", body.kind),
        );
    }
    if palantarr_sdk::events::needs_media_type(&body.kind) && body.media_type.as_deref().is_none_or(str::is_empty) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{} needs its media type", body.kind));
    }
    // Of its media type, or of none: by a plugin offering it for that type.
    let types = crate::broker::Types::of(body.media_type.as_deref());
    // Switched on and set up: one that's off is asked for none, so ends none.
    if let Some(offering) = palantarr_sdk::events::sent_only_offering(&body.kind)
        && !crate::broker::serves(&s, &caller.plugin, offering, &types).await
    {
        tracing::warn!(plugin = %caller.plugin, kind = %body.kind, "event refused: not its to send");
        let of = body.media_type.as_deref().map(|t| format!(" for {t}")).unwrap_or_default();
        return error(
            StatusCode::FORBIDDEN,
            format!(
                "{} can't send {}: only a plugin offering {offering}{of}, switched on and set up, can",
                caller.plugin, body.kind
            ),
        );
    }
    if !s.events.may_emit(&caller.plugin) {
        tracing::warn!(plugin = %caller.plugin, kind = %body.kind, "event refused: sent too fast");
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            format!("{} sends events too fast: try again later", caller.plugin),
        );
    }
    s.changed(&caller.plugin);
    Json(told(&s, &caller.plugin, body).await).into_response()
}

/// Publishes `event` as of `plugin`, to the browsers and to every plugin
/// that hears it.
pub(crate) async fn told(s: &AppState, plugin: &str, event: EmitEvent) -> PluginEvent {
    let published = s.events.publish(plugin, event);
    tracing::info!(
        plugin = %published.plugin,
        event_id = %published.id,
        kind = %published.kind,
        media_type = ?published.media_type,
        item_id = ?published.item_id,
        "plugin event published"
    );

    for (target, with_users) in subscribers(s, plugin, &published.kind).await {
        let http = s.registry.http().clone();
        let event = if with_users { published.clone() } else { PluginEvent { users: vec![], ..published.clone() } };
        let delays = s.events.retry_delays().to_vec();
        let timeout = s.events.delivery_timeout;
        tokio::spawn(async move {
            deliver_with_retries(&http, &target, &event, &delays, timeout).await;
        });
    }
    published
}

/// `POST /api/v1/events/{id}/hearers` (plugin port): which of the users
/// (ids) in the body would hear the event live (`heard_by`), for a plugin
/// that hears it and tells users of it its own way. A user never signed in,
/// or who may not browse, hears nothing. Nor, for a plugin that may not list
/// users (`manage_users`), one it keeps nothing for: it learns of no one
/// else. `404` once the server no longer holds the event; `403` for a
/// plugin that doesn't hear it; `413` past [`HEARERS_MAX`] users.
pub async fn hearers(
    caller: PluginCaller,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(users): Json<Vec<String>>,
) -> Response {
    if users.len() > HEARERS_MAX {
        return error(StatusCode::PAYLOAD_TOO_LARGE, format!("at most {HEARERS_MAX} users at once"));
    }
    let Some(heard) = s.events.find(&id) else {
        return error(StatusCode::NOT_FOUND, format!("event {id} is no longer held"));
    };
    let kind = &heard.event.kind;
    let hearing = subscribers(&s, &heard.event.plugin, kind).await;
    let Some(&(_, with_users)) = hearing.iter().find(|(p, _)| p.manifest.id == caller.plugin) else {
        return error(StatusCode::FORBIDDEN, format!("{} doesn't hear {kind}", caller.plugin));
    };
    let mut hear = vec![];
    for id in users {
        if !with_users && !crate::users::kept_for(&s, &caller.plugin, &id).await {
            continue;
        }
        let Some(user) = crate::users::known(&s, &id).await else { continue };
        let Ok(frontend) = crate::frontends::locked_frontend(&s, &user).await else { continue };
        if heard_by(&s, &user, frontend.as_ref(), &heard).await {
            hear.push(id);
        }
    }
    Json(hear).into_response()
}

/// The grant an admin approves for a plugin to hear the events its
/// subscription `pattern` matches.
pub fn hears_grant(pattern: &str) -> String {
    format!("{}{pattern}", palantarr_sdk::Manifest::HEARS_APPROVAL)
}

/// The live, configured plugins other than `emitter` with a subscription
/// matching `kind` that an admin approved; and, for each, whether it's told
/// the event's `users`: only one acting with `manage_users`.
async fn subscribers(s: &AppState, emitter: &str, kind: &str) -> Vec<(Arc<Plugin>, bool)> {
    let approved = match s.store.all_capability_grants().await {
        Ok(stored) => stored,
        Err(e) => {
            tracing::error!(error = %e, "subscription approvals: the event reaches no plugin");
            return vec![];
        }
    };
    let hears = |p: &Plugin| {
        p.manifest.subscriptions.iter().filter(|pat| event_matches(pat, kind)).any(|pat| {
            let grant = hears_grant(pat);
            approved.iter().any(|g| g.consumer == p.manifest.id && g.capability == grant && g.approved)
        })
    };
    let mut found = vec![];
    for p in s.registry.live() {
        if p.manifest.id == emitter || p.unconfigured().is_some() || !hears(&p) {
            continue;
        }
        let manage_users = crate::users::Permission::ManageUsers;
        let with_users = crate::users::scoped_to_plugin(s, &p.manifest.id, vec![manage_users]).await == [manage_users];
        found.push((p, with_users));
    }
    found
}

async fn deliver_with_retries(
    http: &reqwest::Client,
    target: &Plugin,
    event: &PluginEvent,
    retry_delays: &[Duration],
    timeout: Duration,
) {
    let url = format!("{}/{API_VERSION}/events", target.url);
    let max_attempts = retry_delays.len() + 1;
    for attempt in 1..=max_attempts {
        let started = Instant::now();
        let span = tracing::info_span!(
            "plugin.event_deliver",
            plugin = %target.manifest.id,
            event_id = %event.id,
            kind = %event.kind,
            attempt,
            outcome = tracing::field::Empty,
        );
        let req = target.call(http, reqwest::Method::POST, &url).json(event).timeout(timeout);
        let res = {
            use tracing::Instrument as _;
            async {
                let r = req.send().await.map_err(crate::body::CallFailed::unreached)?;
                if r.status().is_success() { Ok(()) } else { Err(crate::body::refusal(r).await) }
            }
            .instrument(span.clone())
            .await
        };
        match res {
            Ok(()) => {
                span.record("outcome", "ok");
                crate::telemetry::record_plugin_call(&target.manifest.id, "events", "ok", started.elapsed());
                return;
            }
            Err(e) => {
                let outcome = crate::telemetry::failed_call(&e);
                span.record("outcome", outcome);
                crate::telemetry::record_plugin_call(&target.manifest.id, "events", outcome, started.elapsed());
                if attempt < max_attempts {
                    let wait = retry_delays[attempt - 1];
                    tracing::warn!(
                        plugin = %target.manifest.id,
                        event_id = %event.id,
                        kind = %event.kind,
                        attempt,
                        error = %e,
                        retry_in_ms = wait.as_millis() as u64,
                        "event delivery failed; retrying"
                    );
                    tokio::time::sleep(wait).await;
                } else {
                    tracing::warn!(
                        plugin = %target.manifest.id,
                        event_id = %event.id,
                        kind = %event.kind,
                        attempts = max_attempts,
                        error = %e,
                        "event delivery exhausted retries"
                    );
                }
            }
        }
    }
}

#[derive(Deserialize)]
pub struct StreamQuery {
    pub last_event_id: Option<String>,
}

/// `GET /api/v1/events` (UI port): Server-Sent Events stream pushing live
/// plugin events to connected browsers without polling: those its user may
/// hear of (`heard_by`).
///
/// Events are sent as unnamed `data: <json>` frames (with `id: <event.id>`) so
/// browsers receive every plugin-defined event kind via `EventSource.onmessage`
/// without the UI hardcoding event names.
pub async fn stream(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<StreamQuery>,
) -> Response {
    let last_id =
        last_event_id(&headers).map(str::to_owned).or_else(|| q.last_event_id.filter(|v| !v.trim().is_empty()));

    // Subscribe BEFORE reading the backlog so nothing is lost between replay and live.
    let rx = s.events.subscribe();
    let backlog = last_id.as_deref().map(|id| s.events.since(id)).unwrap_or_default();
    let last_replayed = backlog.last().map(|e| e.event.id.clone());

    let frontend = match crate::frontends::locked_frontend(&s, &user).await {
        Ok(frontend) => frontend,
        Err(refused) => return refused,
    };
    let closing = s.events.closing();
    let stream = event_stream(backlog, last_replayed, rx, closing).filter_map(move |ev| {
        let (s, user, frontend) = (s.clone(), user.clone(), frontend.clone());
        async move {
            heard_by(&s, &user, frontend.as_ref(), &ev).await.then(|| Ok::<_, Infallible>(to_sse_event(&ev.event)))
        }
    });
    sse(stream)
}

/// The last event a browser opening its stream again had, if it says.
pub(crate) fn last_event_id(headers: &HeaderMap) -> Option<&str> {
    headers.get("last-event-id").and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty())
}

/// `stream` as an answer: kept open, and passed on as it comes.
pub(crate) fn sse(stream: impl Stream<Item = Result<Event, Infallible>> + Send + 'static) -> Response {
    let sse = Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)).text("ping"));
    let mut resp = sse.into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    // Tell nginx not to buffer the SSE stream so frames arrive immediately.
    resp.headers_mut().insert(HeaderName::from_static("x-accel-buffering"), HeaderValue::from_static("no"));
    resp
}

/// Whether `user` hears of `heard`: it's for them (or everyone), from a
/// plugin of the frontend they're locked to (if they are), and about
/// nothing they aren't shown, by its media type or the policies. Its item is described by its plugin
/// once for everyone, asked as the server: the emitter is never handed a
/// listener's grant. Unsure is no: a policy that can't answer, or an item
/// its plugin couldn't describe (or that's gone).
async fn heard_by(s: &AppState, user: &User, frontend: Option<&CustomFrontend>, heard: &Published) -> bool {
    let ev = &heard.event;
    if !ev.users.is_empty() && !ev.users.contains(&user.id) {
        return false;
    }
    if frontend.is_some_and(|fe| !crate::frontends::frontend_has_plugin(fe, &ev.plugin)) {
        return false;
    }
    let (Some(media_type), Some(item_id)) = (&ev.media_type, &ev.item_id) else {
        return true;
    };
    if !user.types.has(media_type) {
        return false;
    }
    let policies = crate::policy::Policies::in_force(s).await;
    if !policies.cover(media_type) {
        return true;
    }
    let described = heard
        .described
        .get_or_init(|| async {
            let p = s.registry.find(&ev.plugin)?;
            let item = ItemRef { media_type: media_type.clone(), item_id: item_id.clone(), ..Default::default() };
            crate::media::described(s, None, &p, &item)
                .await
                .inspect_err(|e| tracing::warn!(plugin = %ev.plugin, error = %e, "what an event is about can't be read: those with policies aren't told of it"))
                .ok()
                .map(|(item, _)| item)
        })
        .await;
    let Some(item) = described else {
        return false;
    };
    let verdicts = crate::policy::verdicts_of(&policies, s, user, s.deadline(), vec![item.clone()]).await;
    verdicts.allowed.first() == Some(&true)
}

/// The bus's events from `backlog` on, until the server stops.
fn event_stream(
    backlog: Vec<Arc<Published>>,
    last_replayed: Option<String>,
    rx: broadcast::Receiver<Arc<Published>>,
    closing: tokio::sync::watch::Receiver<bool>,
) -> impl Stream<Item = Arc<Published>> {
    let queued = VecDeque::from(backlog);
    let state = (queued, last_replayed, rx, closing);
    futures::stream::unfold(state, |(mut queued, mut skip_until, mut rx, mut closing)| async move {
        if *closing.borrow() {
            return None;
        }
        if let Some(ev) = queued.pop_front() {
            return Some((ev, (queued, skip_until, rx, closing)));
        }
        loop {
            let next = tokio::select! {
                next = rx.recv() => next,
                _ = closing.wait_for(|c| *c) => return None,
            };
            match next {
                Ok(ev) => {
                    if let Some(ref last) = skip_until {
                        if ev.event.id == *last {
                            skip_until = None;
                            continue;
                        }
                        // Once we've moved past the replayed prefix, stop skipping.
                        skip_until = None;
                    }
                    return Some((ev, (queued, skip_until, rx, closing)));
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::debug!(skipped = n, "SSE subscriber lagged");
                    skip_until = None;
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

/// An event as a browser gets it: what changed, never the data (a request's
/// title and requester, an item's details): refreshing, a browser fetches
/// what its user may see.
fn to_sse_event(ev: &PluginEvent) -> Event {
    let seen = serde_json::json!({
        "id": ev.id,
        "kind": ev.kind,
        "plugin": ev.plugin,
        "media_type": ev.media_type,
        "at": ev.at,
    });
    Event::default().id(ev.id.clone()).data(seen.to_string())
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{
        Item, Manifest, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery,
        runtime::{self, Plugin, PluginError},
        service,
        testing::{first_leaves, serve},
    };

    use super::*;
    use crate::registry::Registry;

    /// Things, and a policy that lets them all be heard of.
    struct Things;

    #[async_trait::async_trait]
    impl Plugin for Things {
        fn manifest(&self) -> Manifest {
            Manifest {
                media_types: vec![MediaType::new("thing", "Things")],
                offers: [service::LOOKUP, service::POLICY].map(OfferedCapability::new).into(),
                ..Manifest::new("things", "Things", "1")
            }
        }
        async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
            Ok(Some(Item { id: id.into(), media_type: media_type.into(), ..Default::default() }))
        }
        async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
            Ok(PolicyAnswer { allowed: vec![true; q.items.len()] })
        }
    }

    /// Each browser's stream waits on the one look at what an event is of.
    #[tokio::test]
    async fn a_browser_closed_as_an_event_is_looked_up_leaves_the_rest_to_hear_it() {
        let store = palantarr_store::Store::in_memory().await.unwrap();
        let s = AppState::new(Registry::new(), store, None, false);
        let url = serve(runtime::router(Arc::new(Things))).await;
        s.registry.register(&url, Default::default(), None, None, None).await.unwrap();
        let user = User::named("ada", "Ada", true);
        let begin = async || {
            let event = PluginEvent {
                id: "1".into(),
                kind: "thing.changed".into(),
                plugin: "things".into(),
                media_type: Some("thing".into()),
                item_id: Some("7".into()),
                payload: serde_json::Value::Null,
                users: vec![],
                at: Utc::now(),
            };
            let heard = Arc::new(Published::new(event));
            let hears = || {
                let (s, user, heard) = (s.clone(), user.clone(), heard.clone());
                async move { heard_by(&s, &user, None, &heard).await }
            };
            (hears(), vec![hears(), hears()])
        };
        let points = first_leaves(begin, |all| assert_eq!(all, [true, true]));
        assert!(points.await > 1);
    }
}
