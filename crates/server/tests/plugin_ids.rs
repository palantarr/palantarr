//! A plugin's id stays bound to the URL it registered from: once it has
//! stopped, anyone holding the plugin token could otherwise register the id
//! from elsewhere and be handed what's kept for it (its secrets, its
//! storage). It registers again from the same URL (a restarted plugin
//! does); from another, only once an admin forgets it (the Doctor's fix).

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use palantarr_sdk::EXPIRE_AFTER_SECS;
use palantarr_server::{
    api::{AppState, plugin_router, router},
    clock::Clock,
    registry::Registry,
};
use serde_json::json;

async fn server_on(store: palantarr_store::Store) -> (common::Server, Clock) {
    let state = AppState::new(Registry::new(), store, None, false);
    state.recall_plugins().await.unwrap();
    let clock = state.clock();
    let s = common::Server {
        ui: common::spawn(router(state.clone())).await,
        plugins: common::spawn(plugin_router(state)).await,
    };
    (s, clock)
}

/// Long enough for a plugin to have stopped.
const QUIET: Duration = Duration::from_secs(EXPIRE_AFTER_SECS + 1);

/// Somewhere answering as the plugin `notes`.
async fn notes() -> String {
    let manifest = json!({"id": "notes", "name": "Notes", "version": "0", "api_version": "v1",
                          "media_types": []});
    common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(move || {
            let m = manifest.clone();
            async move { axum::Json(m) }
        }),
    ))
    .await
}

#[tokio::test]
async fn a_stopped_plugins_id_registers_again_only_from_its_url_until_forgotten() {
    let (s, clock) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    let (home, elsewhere) = (notes().await, notes().await);
    assert_eq!(s.register_url(&home, None).await.status(), 200);
    clock.advance(QUIET);

    let taken = s.register_url(&elsewhere, None).await;
    assert_eq!(taken.status(), 409);
    let said = taken.text().await.unwrap();
    assert!(said.contains("forget"), "says how to move it: {said}");
    assert!(!said.contains(home.trim_start_matches("http://")), "not where the plugin lives: {said}");
    assert_eq!(s.register_url(&home, None).await.status(), 200, "back where it was");

    clock.advance(QUIET);
    // The Doctor's fix for a plugin that stopped.
    let forgot = reqwest::Client::new().post(format!("{}/api/v1/doctor/fix/plugin:notes", s.ui)).send().await.unwrap();
    assert_eq!(forgot.status(), 200, "{}", forgot.text().await.unwrap());
    assert_eq!(s.register_url(&elsewhere, None).await.status(), 200, "forgotten: free to move");
}

/// What a registration learns of a URL is whether a plugin answers there:
/// a name that doesn't resolve, or resolves somewhere refused, is told as
/// one that answers nothing, so registering maps no names.
#[tokio::test]
async fn a_registration_doesnt_say_what_a_name_resolves_to() {
    let (s, _clock) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    // A port held and never listened on: freed, another test's server took it.
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let silent = format!("http://{}", held.local_addr().unwrap());
    let told = |url: String| {
        let s = &s;
        async move {
            let r = s.register_url(&url, None).await;
            (r.status().as_u16(), r.text().await.unwrap())
        }
    };
    let nothing = told(silent).await;
    assert_eq!(nothing.0, 502, "{}", nothing.1);
    assert_eq!(told("http://no-such-plugin.invalid:8080".into()).await, nothing, "unresolved");
}

/// A plugin's next instance (a rollout's new pod) has no key: once the
/// one before says, with its key, that it stopped, it registers at once
/// rather than waiting for the old one to go quiet.
#[tokio::test]
async fn a_plugin_that_says_it_stopped_lets_its_next_instance_register_at_once() {
    let (s, _clock) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    let home = notes().await;
    let first = s.register_url(&home, None).await;
    assert_eq!(first.status(), 200);
    let key = first.json::<palantarr_sdk::Registered>().await.unwrap().key;
    // An unregistered request, which the stub's register_url makes keyless.
    let next = || reqwest::Client::new().post(format!("{}/api/v1/plugins", s.plugins)).json(&json!({ "url": home }));
    assert_eq!(next().send().await.unwrap().status(), 403, "live: only its key registers it again");

    let stopped = |key: Option<&str>| {
        let r = reqwest::Client::new().post(format!("{}/api/v1/plugins/stopped", s.plugins));
        match key {
            Some(k) => r.bearer_auth(k),
            None => r,
        }
    };
    assert_eq!(stopped(None).send().await.unwrap().status(), 401, "only the plugin says it stopped");
    assert_eq!(stopped(Some("not-its-key")).send().await.unwrap().status(), 401);
    assert_eq!(stopped(Some(&key)).send().await.unwrap().status(), 204);

    let again = next().send().await.unwrap();
    assert_eq!(again.status(), 200, "{}", again.text().await.unwrap());
    let new_key = again.json::<palantarr_sdk::Registered>().await.unwrap().key;
    assert_ne!(new_key, key, "the old key goes with the instance");
    assert_eq!(stopped(Some(&key)).send().await.unwrap().status(), 401, "and opens nothing");
}

#[tokio::test]
async fn the_binding_outlives_the_server() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let (home, elsewhere) = (notes().await, notes().await);
    let (before, _) = server_on(store.clone()).await;
    assert_eq!(before.register_url(&home, None).await.status(), 200);

    // Restarted: it knows no live plugins, and still where `notes` lives.
    let (after, _) = server_on(store).await;
    assert_eq!(after.register_url(&elsewhere, None).await.status(), 409);
    assert_eq!(after.register_url(&home, None).await.status(), 200);
}

/// The installer binds an id to its pod before the pod first registers,
/// then records the trust and approvals the install earned: a holder of
/// the id's token live elsewhere loses it there and then, and can't take it
/// back, so they reach only the pod.
#[tokio::test]
async fn an_installers_binding_beats_a_live_holder() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state = AppState::new(Registry::new(), store.clone(), None, false);
    let s = common::Server::serve(state.clone()).await;
    let (pod, elsewhere) = (notes().await, notes().await);
    let held = s.register_url(&elsewhere, None).await;
    assert_eq!(held.status(), 200);
    let key = held.json::<palantarr_sdk::Registered>().await.unwrap().key;

    state.registry.bind(&store, "notes", &pod).await.unwrap();
    assert!(state.registry.find("notes").is_none(), "the holder elsewhere loses it at once");
    let stopped = reqwest::Client::new().post(format!("{}/api/v1/plugins/stopped", s.plugins)).bearer_auth(&key);
    assert_eq!(stopped.send().await.unwrap().status(), 401, "its key opens nothing");
    let heartbeat = reqwest::Client::new()
        .post(format!("{}/api/v1/plugins", s.plugins))
        .json(&json!({ "url": elsewhere, "key": key }))
        .send()
        .await
        .unwrap();
    assert_eq!(heartbeat.status(), 409, "nor takes it back: {}", heartbeat.text().await.unwrap());

    assert_eq!(s.register_url(&pod, None).await.status(), 200, "the pod takes it");
    assert_eq!(state.registry.find("notes").unwrap().url, pod);
    // Live at the pod, the binding still holds.
    assert_eq!(s.register_url(&elsewhere, None).await.status(), 409);
    let known = store.known_plugins().await.unwrap();
    assert_eq!(known.iter().find(|p| p.id == "notes").unwrap().url, pod, "and outlives the server");
}

/// Somewhere answering as `diary`, whose calendar has nothing in it, and
/// how often it was asked to register.
async fn diary() -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let manifest = json!({"id": "diary", "name": "Diary", "version": "0", "api_version": "v1",
                          "media_types": [], "offers": [{"capability": "calendar"}]});
    let url = common::spawn(
        axum::Router::new()
            .route(
                "/v1/manifest",
                axum::routing::get(move || {
                    let m = manifest.clone();
                    async move { axum::Json(m) }
                }),
            )
            .route("/v1/capabilities/calendar", axum::routing::post(|| async { axum::Json(json!([])) }))
            .route(
                "/v1/registration",
                axum::routing::post(move || {
                    counted.fetch_add(1, Ordering::SeqCst);
                    async { axum::http::StatusCode::ACCEPTED }
                }),
            ),
    );
    (url.await, asked)
}

async fn calendar_failures(s: &common::Server) -> Vec<serde_json::Value> {
    let r: serde_json::Value = reqwest::get(format!("{}/api/v1/calendar", s.ui)).await.unwrap().json().await.unwrap();
    r["failures"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_merged_view_says_which_known_plugin_has_not_registered() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let (home, _) = diary().await;
    let (before, _) = server_on(store.clone()).await;
    assert_eq!(before.register_url(&home, None).await.status(), 200);
    assert_eq!(calendar_failures(&before).await, Vec::<serde_json::Value>::new());

    // Restarted, before it registers again: missing, and said so.
    let (after, clock) = server_on(store).await;
    let failures = calendar_failures(&after).await;
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0]["plugin"], "diary");
    assert!(failures[0]["error"].as_str().unwrap().contains("not registered"), "{failures:?}");

    assert_eq!(after.register_url(&home, None).await.status(), 200);
    assert_eq!(calendar_failures(&after).await, Vec::<serde_json::Value>::new(), "back");

    // Stopped: said so until an admin forgets it.
    clock.advance(QUIET);
    assert_eq!(calendar_failures(&after).await.len(), 1);
    let forgot =
        reqwest::Client::new().post(format!("{}/api/v1/doctor/fix/plugin:diary", after.ui)).send().await.unwrap();
    assert_eq!(forgot.status(), 200);
    assert_eq!(calendar_failures(&after).await, Vec::<serde_json::Value>::new(), "forgotten");
}

#[tokio::test]
async fn a_restarted_server_asks_the_plugins_it_knows_to_register() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let (home, asked) = diary().await;
    let (before, _) = server_on(store.clone()).await;
    assert_eq!(before.register_url(&home, None).await.status(), 200);
    assert_eq!(asked.load(Ordering::SeqCst), 0);

    let _after = server_on(store).await;
    assert!(
        palantarr_sdk::testing::eventually(|| async { asked.load(Ordering::SeqCst) }, |n| *n > 0).await > 0,
        "never asked"
    );
}

/// `diary` as the SDK serves it: its calendar has nothing in it.
struct Diary;

#[async_trait::async_trait]
impl palantarr_sdk::runtime::Plugin for Diary {
    fn manifest(&self) -> palantarr_sdk::Manifest {
        serde_json::from_value(json!({"id": "diary", "name": "Diary", "version": "0", "api_version": "v1",
                                      "media_types": [], "offers": [{"capability": "calendar"}]}))
        .unwrap()
    }
    async fn calendar(
        &self,
        _: palantarr_sdk::CalendarQuery,
    ) -> Result<Vec<palantarr_sdk::CalendarEntry>, palantarr_sdk::runtime::PluginError> {
        Ok(vec![])
    }
}

/// In front of the plugin port `to`: passes every request on, but loses
/// the answer to the first registration (the plugin's timeout, a dropped
/// connection), after the server has issued its key. How many registrations
/// passed.
async fn losing_the_first_registration(to: &str) -> (String, Arc<AtomicUsize>) {
    use axum::response::IntoResponse;
    let seen = Arc::new(AtomicUsize::new(0));
    let (to, counted) = (to.to_owned(), seen.clone());
    let url = common::spawn(axum::Router::new().fallback(move |req: axum::extract::Request| {
        let (to, seen) = (to.clone(), counted.clone());
        async move {
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let mut on = reqwest::Client::new().request(parts.method.clone(), format!("{to}{}", parts.uri));
            for name in [axum::http::header::AUTHORIZATION, axum::http::header::CONTENT_TYPE] {
                if let Some(v) = parts.headers.get(&name) {
                    on = on.header(name, v);
                }
            }
            let answer = on.body(body).send().await.unwrap();
            let registration = parts.method == axum::http::Method::POST && parts.uri.path() == "/api/v1/plugins";
            if registration && seen.fetch_add(1, Ordering::SeqCst) == 0 {
                return axum::http::StatusCode::BAD_GATEWAY.into_response();
            }
            let status = answer.status();
            let kind = answer.headers().get(reqwest::header::CONTENT_TYPE).cloned();
            let bytes = answer.bytes().await.unwrap();
            let mut out = (status, bytes).into_response();
            if let Some(k) = kind {
                out.headers_mut().insert(axum::http::header::CONTENT_TYPE, k);
            }
            out
        }
    }))
    .await;
    (url, seen)
}

/// The server issued a key the plugin never got (the answer was lost): it
/// called the plugin with it, refused, and refused the plugin's next
/// registrations for want of it, until it expired. Asked whether it holds
/// the key, the plugin says no, and is issued another.
#[tokio::test]
async fn a_key_the_plugin_never_got_is_replaced_within_seconds() {
    let (s, _) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    let (proxy, registrations) = losing_the_first_registration(&s.plugins).await;
    let plugin = palantarr_sdk::runtime::bind().await.unwrap().serve(Diary, &proxy, None);
    palantarr_sdk::testing::eventually(|| async { registrations.load(Ordering::SeqCst) }, |n| *n > 0).await;

    let failures = palantarr_sdk::testing::eventually(|| calendar_failures(&s), Vec::is_empty).await;
    assert_eq!(failures, Vec::<serde_json::Value>::new(), "still refused after seconds");
    plugin.stop();
}

/// A plugin that holds its key keeps it: anyone else with the plugin token
/// registering its URL is still refused.
#[tokio::test]
async fn a_plugin_holding_its_key_keeps_it() {
    let (s, _) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let url = bound.url.clone();
    let plugin = bound.serve(Diary, &s.plugins, None);
    plugin.host.register().await.unwrap();

    let taking = reqwest::Client::new().post(format!("{}/api/v1/plugins", s.plugins)).json(&json!({ "url": url }));
    assert_eq!(taking.send().await.unwrap().status(), 403);
    assert_eq!(calendar_failures(&s).await, Vec::<serde_json::Value>::new(), "and is still called with it");
    plugin.stop();
}

#[tokio::test]
async fn a_registration_that_reaches_nothing_says_nothing_of_why() {
    let (s, _) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    // A port nothing listens on: refused, where another would time out.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let r = s.register_url(&format!("http://{closed}"), None).await;
    assert_eq!(r.status(), 502);
    let body = r.text().await.unwrap();
    assert!(!body.contains("127.0.0.1") && !body.to_lowercase().contains("refused"), "{body}");
}

/// Answers its manifest once, as `gone` (a books plugin with a calendar),
/// then drops every connection.
async fn gone() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let manifest =
            json!({"id": "gone", "name": "Gone", "version": "0", "api_version": "v1", "media_types": [{"id": "book", "name": "Books"}],
                   "offers": [{"capability": "calendar"}, {"capability": "library"}]})
            .to_string();
        let mut first = true;
        while let Ok((mut conn, _)) = listener.accept().await {
            if std::mem::take(&mut first) {
                let mut buf = [0u8; 4096];
                let _ = conn.read(&mut buf).await;
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{manifest}",
                    manifest.len()
                );
                let _ = conn.write_all(answer.as_bytes()).await;
            }
        }
    });
    url
}

#[tokio::test]
async fn a_plugin_that_stops_answering_isnt_named_by_its_address() {
    let (s, _) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    let at = gone().await;
    assert_eq!(s.register_url(&at, None).await.status(), 200);
    let r = reqwest::get(format!("{}/api/v1/plugins/gone/ui/app.js", s.ui)).await.unwrap();
    assert_eq!(r.status(), 502);
    let body = r.text().await.unwrap();
    assert!(body.contains("gone") && !body.contains("127.0.0.1"), "{body}");
}

#[tokio::test]
async fn a_merged_view_names_a_plugin_that_stops_answering_not_its_address() {
    let (s, _) = server_on(palantarr_store::Store::in_memory().await.unwrap()).await;
    let at = gone().await;
    assert_eq!(s.register_url(&at, None).await.status(), 200);
    let addr = at.trim_start_matches("http://");
    for view in ["calendar", "library/page"] {
        let r: serde_json::Value = reqwest::get(format!("{}/api/v1/{view}", s.ui)).await.unwrap().json().await.unwrap();
        let failures = r["failures"].to_string();
        assert!(failures.contains("gone") && !failures.contains(addr), "{view}: {failures}");
    }
}
