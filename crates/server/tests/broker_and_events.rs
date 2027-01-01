//! The broker and events through a real server:
//! - The generic capability broker (`merge`, `one`, `all`), priority & tag
//!   routing, self-exclusion, failure reporting, inter-plugin grant policy
//!   (each declared need refused until an admin approves it), approve/deny,
//!   and RBAC.
//! - The plugin event stream (`POST /api/v1/events`), wildcard/exact
//!   subscriptions with bounded retries and self-exclusion, live browser SSE
//!   (`GET /api/v1/events`) with `Last-Event-ID` replay, and scheduled jobs
//!   (interval + cron, one SQLite lease per slot however many runners tick,
//!   run history, and admin manual trigger).

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_api::{BrokerGrantsView, JobRunDetails, JobRunView, JobsOverview};
use palantarr_sdk::{
    BrokerRequest, BrokerResponse, DispatchMode, EmitEvent, JobOutcome, Manifest, NeededCapability, OfferedCapability,
    PluginEvent, ScheduledJob,
    runtime::{self, Host, Plugin, PluginError},
    testing::eventually,
};
use palantarr_server::{api, events::EventBus, jobs::JobScheduler, registry::Registry};
use serde_json::{Value, json};

// ── Test plugins ─────────────────────────────────────────────────────

struct ProviderPlugin {
    id: String,
    offers: Vec<OfferedCapability>,
    fail: bool,
    answer: Value,
    seen_users: Arc<Mutex<Vec<Option<String>>>>,
}

#[async_trait]
impl Plugin for ProviderPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.clone(),
            name: self.id.clone(),
            version: "1.0.0".into(),
            offers: self.offers.clone(),
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        self.seen_users.lock().unwrap().push(runtime::caller().map(|c| c.user));
        if self.fail {
            return Err(PluginError::Upstream(format!("{} failed on {capability}", self.id)));
        }
        Ok(json!({
            "from": self.id,
            "capability": capability,
            "echo": payload,
            "extra": self.answer,
        }))
    }
}

struct ConsumerPlugin {
    id: String,
    offers: Vec<OfferedCapability>,
    needs: Vec<NeededCapability>,
}

#[async_trait]
impl Plugin for ConsumerPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.clone(),
            name: "Consumer".into(),
            version: "1.0.0".into(),
            offers: self.offers.clone(),
            needs: self.needs.clone(),
            ..Default::default()
        }
    }

    async fn handle_capability(&self, _capability: &str, _payload: Value) -> Result<Value, PluginError> {
        Ok(json!({ "self": true }))
    }
}

#[derive(Default)]
struct EventSubscriberPlugin {
    id: String,
    subscriptions: Vec<String>,
    acts_with: Vec<String>,
    received: Arc<Mutex<Vec<PluginEvent>>>,
}

#[async_trait]
impl Plugin for EventSubscriberPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.clone(),
            name: self.id.clone(),
            version: "1.0.0".into(),
            subscriptions: self.subscriptions.clone(),
            acts_with: self.acts_with.clone(),
            ..Default::default()
        }
    }

    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.received.lock().unwrap().push(event);
        Ok(())
    }
}

struct JobPlugin {
    id: String,
    jobs: Vec<ScheduledJob>,
    runs: Arc<AtomicUsize>,
}

#[async_trait]
impl Plugin for JobPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.clone(),
            name: "Job Runner".into(),
            version: "1.0.0".into(),
            jobs: self.jobs.clone(),
            ..Default::default()
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        let count = self.runs.fetch_add(1, Ordering::SeqCst) + 1;
        match id {
            "rss-sync" => Ok(JobOutcome::ok(format!("synced run #{count}"))),
            "nightly" => {
                Ok(JobOutcome::ok(format!("nightly run #{count}")).with_details(vec!["orbit.bin: left".into()]))
            }
            "broken" => Ok(JobOutcome::failed("upstream down")),
            _ => Err(PluginError::Unsupported),
        }
    }
}

/// A plugin subscribed to `pattern` that answers its first `refuse`
/// deliveries `503`, then takes them: its URL.
async fn busy_at_first(
    id: &str,
    pattern: &str,
    refuse: usize,
    attempts: Arc<AtomicUsize>,
    received: Arc<Mutex<Vec<PluginEvent>>>,
) -> String {
    use axum::{Json, http::StatusCode, routing::get, routing::post};
    let manifest = Manifest {
        id: id.into(),
        name: id.into(),
        version: "1.0.0".into(),
        subscriptions: vec![pattern.into()],
        ..Default::default()
    };
    let app = axum::Router::new().route("/v1/manifest", get(move || async move { Json(manifest) })).route(
        "/v1/events",
        post(move |Json(event): Json<PluginEvent>| async move {
            if attempts.fetch_add(1, Ordering::SeqCst) < refuse {
                return StatusCode::SERVICE_UNAVAILABLE;
            }
            received.lock().unwrap().push(event);
            StatusCode::ACCEPTED
        }),
    );
    common::spawn(app).await
}

async fn start_bound<P: Plugin>(plugin: P, server_plugins: &str) -> runtime::Served {
    let bound = runtime::bind().await.unwrap();
    let served = bound.serve(plugin, server_plugins, None);
    served.host.register().await.unwrap();
    served
}

// ── Capability broker & inter-plugin grants ─────────────────

/// Three `indexer.search` providers: one failing (priority 1), a movie
/// torrent one (5), and an nzb one for any media type (10).
async fn start_indexers(server_plugins: &str) -> Vec<runtime::Served> {
    // Priority 1 (failing) -> tests fallback in `one` mode and failure reporting in `merge`/`all`.
    let failing = start_bound(
        ProviderPlugin {
            id: "idx-failing".into(),
            offers: vec![OfferedCapability::new("indexer.search").media_type("movie").tag("torrent").priority(1)],
            fail: true,
            answer: json!(null),
            seen_users: Default::default(),
        },
        server_plugins,
    )
    .await;

    // Priority 5 (torrent, movie)
    let torrent = start_bound(
        ProviderPlugin {
            id: "idx-torrent".into(),
            offers: vec![OfferedCapability::new("indexer.search").media_type("movie").tag("torrent").priority(5)],
            fail: false,
            answer: json!("torrent-hit"),
            seen_users: Default::default(),
        },
        server_plugins,
    )
    .await;

    // Priority 10 (nzb, global media_type)
    let nzb = start_bound(
        ProviderPlugin {
            id: "idx-nzb".into(),
            offers: vec![OfferedCapability::new("indexer.search").tag("nzb").priority(10)],
            fail: false,
            answer: json!("nzb-hit"),
            seen_users: Default::default(),
        },
        server_plugins,
    )
    .await;
    vec![failing, torrent, nzb]
}

#[tokio::test]
async fn broker_dispatches_merge_one_all_with_priority_tags_fallback_and_self_exclusion() {
    let server = common::Server::start(None, false).await;

    // Consumer both offers and needs `indexer.search` (must NEVER call itself).
    let consumer = start_bound(
        ConsumerPlugin {
            id: "consumer".into(),
            // For books: the picker's movie call doesn't reach it.
            offers: vec![OfferedCapability::new("indexer.search").media_type("book").priority(-100)],
            needs: vec![
                NeededCapability::new("indexer.search").reason("Query indexers"),
                NeededCapability::new("download.submit").media_type("movie").reason("Submit movie downloads"),
            ],
        },
        &server.plugins,
    )
    .await;
    // An admin approves what it asks for.
    server.approve("consumer", "indexer.search").await;
    server.approve("consumer", "download.submit").await;
    // Another wants one answer.
    let picker = start_bound(
        ConsumerPlugin {
            id: "picker".into(),
            offers: vec![],
            needs: vec![NeededCapability::new("indexer.search").mode(DispatchMode::One).reason("Pick a release")],
        },
        &server.plugins,
    )
    .await;
    server.approve("picker", "indexer.search").await;

    let _indexers = start_indexers(&server.plugins).await;

    // 1. `merge` mode, any media type: both healthy providers in priority order + 1 failure; consumer excluded.
    let merged: BrokerResponse = consumer
        .host
        .call_capability(&BrokerRequest::new("indexer.search").payload(json!({ "q": "driftmoor" })))
        .await
        .unwrap();
    let ok_ids: Vec<&str> = merged.answers.iter().map(|a| a.plugin.as_str()).collect();
    assert_eq!(ok_ids, vec!["idx-torrent", "idx-nzb"]);
    assert_eq!(merged.answers[0].payload["echo"], json!({ "q": "driftmoor" }));
    assert_eq!(merged.failures.len(), 1);
    assert_eq!(merged.failures[0].plugin, "idx-failing");

    // 2. `one` mode: tries idx-failing (prio 1), records failure, falls back to idx-torrent (prio 5) and stops before idx-nzb.
    let one = picker
        .host
        .call_capability(&BrokerRequest::new("indexer.search").media_type("movie").payload(json!({ "q": "orbit" })))
        .await
        .unwrap();
    assert_eq!(one.answers.len(), 1);
    assert_eq!(one.answers[0].plugin, "idx-torrent");
    assert_eq!(one.failures.len(), 1);
    assert_eq!(one.failures[0].plugin, "idx-failing");

    // 3. Tag filtering (`nzb`): skips torrent providers cleanly.
    let nzb = consumer
        .host
        .call_capability(
            &BrokerRequest::new("indexer.search").media_type("movie").tag("nzb").payload(json!({ "q": "arrival" })),
        )
        .await
        .unwrap();
    assert_eq!(nzb.answers.len(), 1);
    assert_eq!(nzb.answers[0].plugin, "idx-nzb");
    assert!(nzb.failures.is_empty());

    // 4. Undeclared capability is refused with 403.
    let err = consumer.host.call_capability(&BrokerRequest::new("secret.admin")).await.unwrap_err();
    assert!(err.to_string().contains("403"), "expected 403 for undeclared need, got: {err}");

    // 5. Media type outside declared scope is refused with 403.
    let err =
        consumer.host.call_capability(&BrokerRequest::new("download.submit").media_type("book")).await.unwrap_err();
    assert!(err.to_string().contains("403"), "expected 403 for out-of-scope media_type, got: {err}");

    consumer.stop();
    picker.stop();
}

/// A merged call's answers together are held to what one answer may be:
/// providers can't make the server hold their limit each.
#[tokio::test]
async fn a_merged_calls_answers_share_one_limit() {
    let server = common::Server::start(None, false).await;
    let consumer = start_bound(
        ConsumerPlugin {
            id: "consumer".into(),
            offers: vec![],
            needs: vec![NeededCapability::new("bulk.answer").reason("Merge big answers")],
        },
        &server.plugins,
    )
    .await;
    server.approve("consumer", "bulk.answer").await;
    // Each under the limit of one answer, together over it.
    let big = json!("x".repeat(40 << 20));
    let mut providers = vec![];
    for id in ["bulk-a", "bulk-b"] {
        let provider = ProviderPlugin {
            id: id.into(),
            offers: vec![OfferedCapability::new("bulk.answer")],
            fail: false,
            answer: big.clone(),
            seen_users: Default::default(),
        };
        providers.push(start_bound(provider, &server.plugins).await);
    }

    let merged: BrokerResponse =
        consumer.host.call_capability(&BrokerRequest::new("bulk.answer").payload(json!({}))).await.unwrap();
    // Read at once, either or both may pass it first: whichever does fails.
    assert!(merged.answers.len() < 2, "not both");
    assert_eq!(merged.answers.len() + merged.failures.len(), 2);
    assert!(merged.failures.iter().all(|f| f.error.contains("together over 64 MiB")), "{:?}", merged.failures);
    consumer.stop();
}

/// A library of one book, through the SDK's own `library`.
struct Shelf;

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "0".into(),
            media_types: vec![palantarr_sdk::MediaType::new("book", "Books")],
            offers: vec![OfferedCapability::new(palantarr_sdk::service::LIBRARY)],
            ..Default::default()
        }
    }
    async fn library(&self, _: palantarr_sdk::LibraryQuery) -> Result<Vec<palantarr_sdk::Item>, PluginError> {
        Ok(vec![palantarr_sdk::Item {
            id: "1".into(),
            media_type: "book".into(),
            title: "Driftmoor".into(),
            ..Default::default()
        }])
    }
}

#[tokio::test]
async fn a_plugin_needs_a_library_the_way_it_needs_any_service() {
    let server = common::Server::start(None, false).await;
    let reader = start_bound(
        ConsumerPlugin { id: "reader".into(), offers: vec![], needs: vec![NeededCapability::new("library")] },
        &server.plugins,
    )
    .await;
    server.approve("reader", "library").await;
    let _shelf = start_bound(Shelf, &server.plugins).await;
    let got = reader
        .host
        .call_capability(&BrokerRequest::new("library").media_type("book").payload(json!({})))
        .await
        .unwrap();
    assert!(got.failures.is_empty(), "{:?}", got.failures);
    assert_eq!(got.answers[0].payload[0]["title"], "Driftmoor");
    reader.stop();
}

#[tokio::test]
async fn a_call_can_name_the_plugin_it_wants() {
    let server = common::Server::start(None, false).await;
    let consumer = start_bound(
        ConsumerPlugin {
            id: "importer".into(),
            offers: vec![],
            needs: vec![NeededCapability::new("catalogue.export").reason("Import a library")],
        },
        &server.plugins,
    )
    .await;
    server.approve("importer", "catalogue.export").await;
    let mut providers = vec![];
    for id in ["films-a", "films-b"] {
        providers.push(
            start_bound(
                ProviderPlugin {
                    id: id.into(),
                    offers: vec![OfferedCapability::new("catalogue.export")],
                    fail: false,
                    answer: json!(id),
                    seen_users: Default::default(),
                },
                &server.plugins,
            )
            .await,
        );
    }
    let ask = |plugin: Option<&str>| BrokerRequest::new("catalogue.export").plugin(plugin).payload(json!({}));
    let named = consumer.host.call_capability(&ask(Some("films-b"))).await.unwrap();
    assert_eq!(named.answers.iter().map(|a| a.plugin.as_str()).collect::<Vec<_>>(), ["films-b"]);
    let all = consumer.host.call_capability(&ask(None)).await.unwrap();
    assert_eq!(all.answers.len(), 2);
    // A plugin that doesn't offer it answers nothing.
    let none = consumer.host.call_capability(&ask(Some("importer"))).await.unwrap();
    assert!(none.answers.is_empty() && none.failures.is_empty(), "{none:?}");
}

#[tokio::test]
async fn a_plugin_learns_who_would_answer_its_need_without_calling_them() {
    let server = common::Server::start(None, false).await;
    let consumer = start_bound(
        ConsumerPlugin {
            id: "fetcher".into(),
            // It offers the same: it's never among those it would ask.
            offers: vec![OfferedCapability::new("download.import").media_type("film")],
            needs: vec![
                NeededCapability::new("download.import")
                    .media_type("film")
                    .media_type("file")
                    .reason("Hand over what it fetched"),
            ],
        },
        &server.plugins,
    )
    .await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _importer = start_bound(
        ProviderPlugin {
            id: "importer".into(),
            offers: vec![OfferedCapability::new("download.import").media_type("film")],
            fail: false,
            answer: json!(null),
            seen_users: seen.clone(),
        },
        &server.plugins,
    )
    .await;
    let who = |media_type: &'static str| consumer.host.providers("download.import", Some(media_type));

    // Like a call: refused until an admin approves the need.
    assert!(who("film").await.is_err());
    server.approve("fetcher", "download.import").await;
    assert_eq!(who("film").await.unwrap(), ["importer"]);
    assert!(who("file").await.unwrap().is_empty());
    // A media type it didn't declare the need for is refused.
    assert!(who("book").await.is_err());
    assert!(seen.lock().unwrap().is_empty(), "asking who would answer calls nobody");
}

#[tokio::test]
async fn inter_plugin_grant_policy_and_admin_approvals_are_enforced() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(["admin@example.com".into()]);
    let server = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state.clone())).await,
    };

    let consumer = start_bound(
        ConsumerPlugin {
            id: "mgr".into(),
            offers: vec![],
            needs: vec![NeededCapability::new("indexer.search").reason("Search releases")],
        },
        &server.plugins,
    )
    .await;
    let _provider = start_bound(
        ProviderPlugin {
            id: "indexer-hub".into(),
            offers: vec![OfferedCapability::new("indexer.search")],
            fail: false,
            answer: json!("ok"),
            seen_users: Default::default(),
        },
        &server.plugins,
    )
    .await;

    let http = reqwest::Client::new();

    // Non-admin user cannot inspect or change broker policy/grants.
    let resp = http
        .get(format!("{}/api/v1/broker/grants", server.ui))
        .header("x-auth-request-email", "user@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);

    // Admin lists grants: a declared need isn't allowed until approved.
    let view: BrokerGrantsView = http
        .get(format!("{}/api/v1/broker/grants", server.ui))
        .header("x-auth-request-email", "admin@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(view.grants.len(), 1);
    assert!(!view.grants[0].effective_allowed);
    assert_eq!(view.grants[0].providers, vec!["indexer-hub"]);

    // There's no policy to choose: approval is the only one.
    let resp = http
        .put(format!("{}/api/v1/broker/policy", server.ui))
        .header("x-auth-request-email", "admin@example.com")
        .json(&json!({ "policy": "auto" }))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_client_error(), "{}", resp.status());

    // The consumer's call is refused until approved, naming the capability.
    let req = BrokerRequest::new("indexer.search").payload(json!({}));
    match consumer.host.call_capability(&req).await {
        Err(palantarr_sdk::runtime::HostError::PermissionDenied { permission, .. }) => {
            assert_eq!(permission, "indexer.search")
        }
        other => panic!("expected the capability refused until approved, got: {:?}", other.err()),
    }

    // Admin approves the grant.
    let resp = http
        .put(format!("{}/api/v1/broker/grants/mgr/indexer.search", server.ui))
        .header("x-auth-request-email", "admin@example.com")
        .json(&json!({ "approved": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Consumer call now succeeds!
    let ok = consumer.host.call_capability(&req).await.unwrap();
    assert_eq!(ok.answers.len(), 1);
    assert_eq!(ok.answers[0].plugin, "indexer-hub");

    // Admin revokes the grant -> blocked again.
    let resp = http
        .put(format!("{}/api/v1/broker/grants/mgr/indexer.search", server.ui))
        .header("x-auth-request-email", "admin@example.com")
        .json(&json!({ "approved": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let refused = consumer.host.call_capability(&req).await.unwrap_err();
    assert!(matches!(refused, palantarr_sdk::runtime::HostError::PermissionDenied { .. }), "{refused}");

    consumer.stop();
}

// ── Plugin event stream, subscriptions with retries & SSE ───

#[tokio::test]
async fn events_deliver_to_subscribers_with_retries_exclude_emitter_and_stream_over_sse() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false)
        .with_event_bus(EventBus::new(vec![Duration::from_millis(25), Duration::from_millis(50)]));
    let server = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state.clone())).await,
    };

    // Emitter also subscribes to `*` to verify it never loops back to itself.
    let emitter_received = Arc::new(Mutex::new(Vec::new()));
    let emitter = start_bound(
        EventSubscriberPlugin {
            id: "emitter".into(),
            subscriptions: vec!["*".into()],
            received: emitter_received.clone(),
            ..Default::default()
        },
        &server.plugins,
    )
    .await;

    // A wildcard subscriber that can't take the first two deliveries (as a
    // plugin handling all it can answers), and takes the third.
    let sub_received = Arc::new(Mutex::new(Vec::new()));
    let sub_attempts = Arc::new(AtomicUsize::new(0));
    let busy_at_first = busy_at_first("notifier", "media.*", 2, sub_attempts.clone(), sub_received.clone()).await;
    assert_eq!(server.register_url(&busy_at_first, None).await.status(), 200);
    server.approve("notifier", "hears.media.*").await;
    server.approve("emitter", "hears.*").await;

    // Unrelated subscriber that shouldn't receive `media.available`.
    let other_received = Arc::new(Mutex::new(Vec::new()));
    let _other = start_bound(
        EventSubscriberPlugin {
            id: "other-sub".into(),
            subscriptions: vec!["download.failed".into()],
            received: other_received.clone(),
            ..Default::default()
        },
        &server.plugins,
    )
    .await;
    server.approve("other-sub", "hears.download.failed").await;

    // Connect a live SSE browser client BEFORE emitting.
    let http = reqwest::Client::new();
    let mut sse_resp = http.get(format!("{}/api/v1/events", server.ui)).send().await.unwrap();
    assert_eq!(sse_resp.status(), 200);
    assert_eq!(sse_resp.headers().get("x-accel-buffering").and_then(|v| v.to_str().ok()), Some("no"));
    assert_eq!(sse_resp.headers().get("cache-control").and_then(|v| v.to_str().ok()), Some("no-cache"));

    // Emit event 1.
    let ev1 = emitter
        .host
        .emit_event(&EmitEvent {
            kind: "media.available".into(),
            media_type: Some("movie".into()),
            item_id: Some("orbit-line".into()),
            payload: json!({ "title": "Orbit Line" }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(ev1.plugin, "emitter");
    assert_eq!(ev1.kind, "media.available");

    // SSE client receives the event frame promptly.
    let chunk = palantarr_sdk::testing::comes("the event's frame", sse_resp.chunk()).await.unwrap().unwrap();
    let text = String::from_utf8_lossy(&chunk);
    assert!(text.contains(&ev1.id), "SSE frame missing event id: {text}");
    assert!(text.contains("media.available"), "SSE frame missing kind: {text}");
    // A browser is told what changed, not the data: refreshing, it fetches
    // what the user's permissions and policies let them see.
    assert!(text.contains("movie"), "SSE frame missing media type: {text}");
    // (An item id the event id, a timestamp, can't contain by chance.)
    assert!(!text.contains("Orbit Line") && !text.contains("orbit-line"), "SSE frame carries the event's data: {text}");

    // The bounded retries (25ms + 50ms) complete.
    eventually(|| async { sub_received.lock().unwrap().len() }, |n| *n > 0).await;
    assert_eq!(sub_attempts.load(Ordering::SeqCst), 3, "expected 2 refused deliveries + 1 taken");
    assert_eq!(sub_received.lock().unwrap().len(), 1);
    assert_eq!(sub_received.lock().unwrap()[0].id, ev1.id);
    assert!(emitter_received.lock().unwrap().is_empty(), "emitter must never receive its own event");
    assert!(other_received.lock().unwrap().is_empty(), "non-matching subscriber must not receive event");

    // Emit event 2 and verify `Last-Event-ID` replays missed events on reconnect.
    let ev2 = emitter
        .host
        .emit_event(&EmitEvent {
            kind: "media.added".into(),
            media_type: Some("movie".into()),
            item_id: Some("4032".into()),
            payload: json!({ "title": "Tidewater" }),
            ..Default::default()
        })
        .await
        .unwrap();

    let mut replay_resp =
        http.get(format!("{}/api/v1/events", server.ui)).header("last-event-id", &ev1.id).send().await.unwrap();
    assert_eq!(replay_resp.status(), 200);
    let replay_chunk = palantarr_sdk::testing::comes("the event replayed", replay_resp.chunk()).await.unwrap().unwrap();
    let replay_text = String::from_utf8_lossy(&replay_chunk);
    assert!(replay_text.contains(&ev2.id), "expected replayed ev2 after ev1, got: {replay_text}");
    assert!(!replay_text.contains(&ev1.id), "should not replay ev1 itself: {replay_text}");

    emitter.stop();
}

/// Handles each event slower than the server waits on a delivery.
struct SlowSubscriber {
    takes: Duration,
    /// Each delivery, as it starts.
    delivered: Arc<AtomicUsize>,
    handled: Arc<AtomicUsize>,
}

#[async_trait]
impl Plugin for SlowSubscriber {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "slow-sub".into(),
            name: "Slow".into(),
            version: "1.0.0".into(),
            subscriptions: vec!["note.failed".into()],
            ..Default::default()
        }
    }

    async fn on_event(&self, _event: PluginEvent) -> Result<(), PluginError> {
        self.delivered.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.takes).await;
        self.handled.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn a_slow_handler_is_not_sent_the_event_twice() {
    let bus = EventBus::new(vec![Duration::from_millis(25), Duration::from_millis(50)])
        .with_delivery_timeout(Duration::from_secs(3));
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false)
        .with_event_bus(bus);
    let plugins = common::spawn(api::plugin_router(state.clone())).await;
    state.store.set_capability_grant("slow-sub", "hears.note.failed", Some(true)).await.unwrap();
    let (delivered, handled) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let slow =
        SlowSubscriber { takes: Duration::from_millis(3500), delivered: delivered.clone(), handled: handled.clone() };
    let _sub = start_bound(slow, &plugins).await;
    let emitter = start_bound(EventSubscriberPlugin { id: "a-client".into(), ..Default::default() }, &plugins).await;

    emitter.host.emit_event(&EmitEvent { kind: "note.failed".into(), ..Default::default() }).await.unwrap();

    // Handled once, after every retry a delivery cut off would have had
    // (the first timing out at 3 s) had started.
    eventually(|| async { handled.load(Ordering::SeqCst) }, |n| *n > 0).await;
    assert_eq!(delivered.load(Ordering::SeqCst), 1, "delivered once");
    emitter.stop();
}

#[tokio::test]
async fn a_subscription_hears_only_once_approved_and_users_only_with_manage_users() {
    let server = common::Server::start(None, false).await;
    let (listener, listened) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
    let _listener = start_bound(
        EventSubscriberPlugin {
            id: "listener".into(),
            subscriptions: vec!["*".into()],
            received: listener.clone(),
            ..Default::default()
        },
        &server.plugins,
    )
    .await;
    let _admin_listener = start_bound(
        EventSubscriberPlugin {
            id: "user-lister".into(),
            subscriptions: vec!["note.*".into()],
            acts_with: vec!["manage_users".into()],
            received: listened.clone(),
        },
        &server.plugins,
    )
    .await;
    let emitter =
        start_bound(EventSubscriberPlugin { id: "noter".into(), ..Default::default() }, &server.plugins).await;
    let note = |n: &str| EmitEvent {
        kind: format!("note.{n}"),
        users: vec!["ada@example.com".into()],
        payload: json!({ "secret": n }),
        ..Default::default()
    };
    let heard = |r: &Arc<Mutex<Vec<PluginEvent>>>| r.lock().unwrap().iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    let both_heard =
        |n: usize| eventually(|| async { (heard(&listener).len(), heard(&listened).len()) }, move |h| *h == (n, n));

    // Not approved: nothing heard (asserted once the next is).
    emitter.host.emit_event(&note("one")).await.unwrap();

    // The grants list asks for each subscription.
    let grants: Value =
        reqwest::get(format!("{}/api/v1/broker/grants", server.ui)).await.unwrap().json().await.unwrap();
    let asked: Vec<(&str, &str)> = grants["grants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["consumer"].as_str().unwrap(), g["capability"].as_str().unwrap()))
        .collect();
    assert!(asked.contains(&("listener", "hears.*")) && asked.contains(&("user-lister", "hears.note.*")), "{asked:?}");

    // Approved: heard, its users only by one approved to manage them.
    server.approve("listener", "hears.*").await;
    server.approve("user-lister", "hears.note.*").await;
    emitter.host.emit_event(&note("two")).await.unwrap();
    both_heard(1).await;
    assert_eq!(heard(&listened), ["note.two"]);
    let (to_listener, to_lister) = (listener.lock().unwrap().clone(), listened.lock().unwrap().clone());
    assert_eq!(to_listener.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["note.two"]);
    assert!(to_listener[0].users.is_empty(), "{:?}", to_listener[0].users);
    assert!(to_lister[0].users.is_empty(), "acts_with declared but not approved");

    server.approve("user-lister", "acts-with.manage_users").await;
    emitter.host.emit_event(&note("three")).await.unwrap();
    both_heard(2).await;
    assert_eq!(listened.lock().unwrap()[1].users, ["ada@example.com"]);
    assert!(listener.lock().unwrap()[1].users.is_empty());
}

#[tokio::test]
async fn a_downloads_end_is_taken_only_from_a_plugin_taking_downloads() {
    let server = common::Server::start(None, false).await;
    let fixed = |id: &str, offers: Vec<OfferedCapability>| {
        common::Fixed(Manifest { id: id.into(), name: id.into(), version: "1".into(), offers, ..Default::default() })
    };
    let client = start_bound(fixed("a-client", vec![OfferedCapability::new("download.submit")]), &server.plugins).await;
    let other = start_bound(fixed("not-a-client", vec![]), &server.plugins).await;
    for kind in ["download.completed", "download.failed", "download.stalled"] {
        let ended = EmitEvent { kind: kind.into(), ..Default::default() };
        client.host.emit_event(&ended).await.unwrap();
        let refused = other.host.emit_event(&ended).await.unwrap_err();
        assert!(refused.to_string().contains("download.submit"), "{kind}: {refused}");
    }
    other.host.emit_event(&EmitEvent { kind: "note.added".into(), ..Default::default() }).await.unwrap();
}

// ── Scheduled jobs ───────────────────────────────────────────────────

/// A plugin an admin has switched off isn't asked for its jobs either, and
/// is again once it's back on.
#[tokio::test]
async fn a_switched_off_plugins_jobs_dont_run_until_its_back_on() {
    struct Sweeper(Arc<AtomicUsize>);

    #[async_trait]
    impl Plugin for Sweeper {
        fn manifest(&self) -> Manifest {
            Manifest {
                offers: vec![OfferedCapability::new("thing.sweep")],
                jobs: vec![ScheduledJob::every("sweep", "Sweep", 60)],
                ..Manifest::new("sweeper", "Sweeper", "0")
            }
        }

        async fn run_job(&self, _: &str) -> Result<JobOutcome, PluginError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(JobOutcome::ok("swept"))
        }
    }

    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state = api::AppState::new(Registry::new(), store, None, false);
    let server = common::Server::serve(state.clone()).await;
    let runs = Arc::new(AtomicUsize::new(0));
    let _sweeper = start_bound(Sweeper(runs.clone()), &server.plugins).await;
    let switch = |on: bool| {
        let order = json!([{ "plugin": "sweeper", "enabled": on }]);
        reqwest::Client::new().put(format!("{}/api/v1/providers/thing.sweep", server.ui)).json(&order).send()
    };
    let now = Utc::now();

    assert!(switch(false).await.unwrap().status().is_success());
    assert_eq!(state.scheduler.tick(&state, now).await, 0, "it's off");
    assert!(switch(true).await.unwrap().status().is_success());
    assert_eq!(state.scheduler.tick(&state, now).await, 1, "it's on");
    state.scheduler.stop().await;
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_scheduled_slot_runs_once_however_many_runners_tick_and_can_be_triggered() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let registry = Registry::new();

    // Two runners sharing the same database & registry.
    let state_a = api::AppState::new(registry.clone(), store.clone(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(["admin@example.com".into()])
        .with_scheduler(JobScheduler::with_owner("replica-a"));
    let state_b = api::AppState::new(registry.clone(), store.clone(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(["admin@example.com".into()])
        .with_scheduler(JobScheduler::with_owner("replica-b"));

    let ui_url = common::spawn(api::router(state_a.clone())).await;
    let plugins_url = common::spawn(api::plugin_router(state_a.clone())).await;

    let run_counter = Arc::new(AtomicUsize::new(0));
    let _job_plugin = start_bound(
        JobPlugin {
            id: "sync-mgr".into(),
            jobs: vec![
                ScheduledJob::every("rss-sync", "RSS Sync", 60),
                ScheduledJob::cron("nightly", "Nightly Refresh", "30 2 * * *"),
                ScheduledJob::every("broken", "Broken Task", 3600),
            ],
            runs: run_counter.clone(),
        },
        &plugins_url,
    )
    .await;

    // GET /api/v1/jobs surfaces declared jobs and recorded history.
    let http = reqwest::Client::new();
    let overview = || async {
        let o: JobsOverview = http
            .get(format!("{ui_url}/api/v1/jobs"))
            .header("x-auth-request-email", "viewer@example.com")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        o
    };
    let recorded = |n: usize| eventually(overview, move |o: &JobsOverview| o.runs.len() == n);

    // T0: 02:30 UTC matches `nightly` cron AND `rss-sync` + `broken` have never run yet.
    // Both tick concurrently at T0 -> each job must execute EXACTLY ONCE.
    let t0 = Utc.with_ymd_and_hms(2026, 11, 26, 2, 30, 15).unwrap();
    let (ran_a, ran_b) = tokio::join!(state_a.scheduler.tick(&state_a, t0), state_b.scheduler.tick(&state_b, t0));
    assert_eq!(ran_a + ran_b, 3, "each of the 3 jobs must run exactly once across both runners");
    assert_eq!(recorded(3).await.runs.len(), 3);
    assert_eq!(run_counter.load(Ordering::SeqCst), 3);

    // T1: 20 seconds later (still minute 02:30, < 60s interval) -> 0 jobs run on either replica.
    let t1 = Utc.with_ymd_and_hms(2026, 11, 26, 2, 30, 35).unwrap();
    assert_eq!(state_a.scheduler.tick(&state_a, t1).await, 0);
    assert_eq!(state_b.scheduler.tick(&state_b, t1).await, 0);

    // T2: 65 seconds after T0 (02:31:20) -> only `rss-sync` (interval 60s) is due.
    let t2 = Utc.with_ymd_and_hms(2026, 11, 26, 2, 31, 20).unwrap();
    assert_eq!(state_b.scheduler.tick(&state_b, t2).await, 1);
    let overview = recorded(4).await;
    let synced: Vec<bool> = overview.runs.iter().filter(|r| r.job_id == "rss-sync").map(|r| r.ok).collect();
    assert_eq!(synced, [true, true], "{:?}", overview.runs);

    assert_eq!(overview.jobs.len(), 3);
    assert_eq!(overview.runs.len(), 4);
    let broken = overview.jobs.iter().find(|j| j.id == "broken").unwrap();
    assert_eq!(broken.last_run.as_ref().map(|r| r.ok), Some(false));

    // Regular user cannot manually trigger a job (403).
    let resp = http
        .post(format!("{ui_url}/api/v1/jobs/sync-mgr/nightly/run"))
        .header("x-auth-request-email", "viewer@example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);

    // Admin manually triggers `nightly` -> runs immediately and records run #5.
    let manual: JobRunView = http
        .post(format!("{ui_url}/api/v1/jobs/sync-mgr/nightly/run"))
        .header("x-auth-request-email", "admin@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(manual.ok);
    assert_eq!(manual.job_id, "nightly");
    assert_eq!(manual.details, 1);
    // What it counts names files: only those who may run it see it.
    let details = |who: &str| {
        http.get(format!("{ui_url}/api/v1/jobs/runs/{}", manual.id)).header("x-auth-request-email", who).send()
    };
    assert_eq!(details("viewer@example.com").await.unwrap().status(), 403);
    let kept: JobRunDetails = details("admin@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(kept.details, ["orbit.bin: left"]);
    assert_eq!(run_counter.load(Ordering::SeqCst), 5);
}

// Verify Host::new compiles cleanly and handles autonomous broker calls without a user caller.
#[tokio::test]
async fn standalone_host_can_register_and_emit_without_caller() {
    let server = common::Server::start(None, false).await;
    let url =
        common::spawn(runtime::router(Arc::new(ConsumerPlugin { id: "solo".into(), offers: vec![], needs: vec![] })))
            .await;
    let host = Host::new(&server.plugins, &url, None);
    host.register().await.unwrap();
    let ev = host
        .emit_event(&EmitEvent {
            kind: "library.synced".into(),
            media_type: None,
            item_id: None,
            payload: json!({ "count": 42 }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(ev.plugin, "solo");
    assert_eq!(ev.payload["count"], 42);
}

/// Answers by asking every other offer of the same capability: what a
/// manager's queue does with the download clients'.
struct RelayPlugin {
    id: String,
}

#[async_trait]
impl Plugin for RelayPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.clone(),
            name: self.id.clone(),
            version: "1.0.0".into(),
            offers: vec![OfferedCapability::new("queue")],
            needs: vec![NeededCapability::new("queue").reason("Its downloads")],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, _payload: Value) -> Result<Value, PluginError> {
        let asked = BrokerRequest::new(capability);
        let heard =
            runtime::host().unwrap().call_capability(&asked).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
        let heard: serde_json::Map<String, Value> = heard
            .answers
            .into_iter()
            .map(|a| (a.plugin, a.payload.get("heard").cloned().unwrap_or(json!("answered"))))
            .collect();
        Ok(json!({ "heard": heard }))
    }
}

#[tokio::test]
async fn a_call_never_comes_back_to_a_plugin_already_answering() {
    let server = common::Server::start(None, false).await;
    let consumer = start_bound(
        ConsumerPlugin {
            id: "activity".into(),
            offers: vec![],
            needs: vec![NeededCapability::new("queue").reason("The queue")],
        },
        &server.plugins,
    )
    .await;
    server.approve("activity", "queue").await;
    let mut running = vec![];
    for id in ["films-a", "films-b"] {
        running.push(start_bound(RelayPlugin { id: id.into() }, &server.plugins).await);
        server.approve(id, "queue").await;
    }
    let client = start_bound(
        ProviderPlugin {
            id: "client".into(),
            offers: vec![OfferedCapability::new("queue")],
            fail: false,
            answer: json!(null),
            seen_users: Default::default(),
        },
        &server.plugins,
    )
    .await;
    let asked = BrokerRequest::new("queue");
    let got = palantarr_sdk::testing::comes(
        "an answer: no call goes round in a circle",
        consumer.host.call_capability(&asked),
    )
    .await
    .unwrap();
    assert!(got.failures.is_empty(), "{got:?}");
    let heard = |id: &str| got.answers.iter().find(|a| a.plugin == id).map(|a| a.payload["heard"].clone());
    // films-a asks the others, and films-b, asked by it, only the client.
    assert_eq!(heard("films-a"), Some(json!({ "client": "answered", "films-b": { "client": "answered" } })));
    assert_eq!(heard("films-b"), Some(json!({ "client": "answered", "films-a": { "client": "answered" } })));
    drop((running, client));
}

/// Fails `capability`, after `delay`.
struct SlowFailing {
    id: String,
    delay: Duration,
}

#[async_trait]
impl Plugin for SlowFailing {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.clone(),
            name: self.id.clone(),
            version: "1.0.0".into(),
            offers: vec![OfferedCapability::new("release.pick")],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, _payload: Value) -> Result<Value, PluginError> {
        tokio::time::sleep(self.delay).await;
        Err(PluginError::Upstream(format!("{} gave up on {capability}", self.id)))
    }
}

/// A `one` call falls back provider by provider, all within one deadline:
/// each slow provider alone within it, together past it.
#[tokio::test]
async fn a_brokered_call_has_one_deadline() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false)
        .with_view_deadline(Duration::from_secs(5));
    let server = common::Server::serve(state).await;
    let picker = start_bound(
        ConsumerPlugin {
            id: "picker".into(),
            offers: vec![],
            needs: vec![NeededCapability::new("release.pick").mode(DispatchMode::One)],
        },
        &server.plugins,
    )
    .await;
    server.approve("picker", "release.pick").await;
    let mut slow = vec![];
    for id in ["slow-a", "slow-b"] {
        slow.push(start_bound(SlowFailing { id: id.into(), delay: Duration::from_secs(3) }, &server.plugins).await);
    }
    let got = picker.host.call_capability(&BrokerRequest::new("release.pick").payload(json!({}))).await.unwrap();
    assert!(got.answers.is_empty(), "{got:?}");
    let failed: Vec<&str> = got.failures.iter().map(|f| f.plugin.as_str()).collect();
    assert_eq!(failed, ["slow-a", "slow-b"], "{got:?}");
    assert!(got.failures[1].error.contains("deadline"), "{got:?}");
    drop(slow);
}
