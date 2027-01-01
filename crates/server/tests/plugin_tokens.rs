//! Each plugin registers with a token derived for its own id from the
//! deployment's key, and a plugin newly seen starts off unless the
//! deployment runs it, palantarr installed it, or an admin switches it on.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use palantarr_sdk::{
    Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    runtime::{self, Plugin, PluginError},
    service,
    testing::env,
};
use palantarr_server::{api::AppState, plugin_tokens, registry::Registry};
use serde_json::{Value, json};

/// A library of one book, titled by its id.
struct Shelf(&'static str);

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.0.into(),
            name: self.0.into(),
            version: "0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item { id: "1".into(), media_type: "book".into(), title: self.0.into(), ..Default::default() }])
    }
}

const KEY: &str = "0123456789abcdef0123456789abcdef";

fn token(id: &str) -> String {
    plugin_tokens::PluginTokens::new(KEY).token(id)
}

#[tokio::test]
async fn a_token_registers_the_id_it_was_derived_for_alone() {
    let s = common::Server::start(Some(KEY), false).await;
    let acme = common::spawn(runtime::router(Arc::new(Shelf("acme")))).await;

    assert_eq!(s.register_url(&acme, None).await.status(), 401);
    assert_eq!(s.register_url(&acme, Some(KEY)).await.status(), 401, "the key itself is no token");
    let elsewhere = plugin_tokens::PluginTokens::new("another key").token("acme");
    assert_eq!(s.register_url(&acme, Some(&elsewhere)).await.status(), 401, "another deployment's");
    let taken = s.register_url(&acme, Some(&token("other"))).await;
    assert_eq!(taken.status(), 403, "another id's token");
    assert!(taken.text().await.unwrap().contains("other"));

    // The command an admin runs derives the token the server checks.
    let key = env(&[("PALANTARR_PLUGIN_TOKEN_KEY", KEY.into())]);
    let derived = plugin_tokens::command(&["plugin-token".into(), "acme".into()], key).unwrap().unwrap();
    assert_eq!(s.register_url(&acme, Some(derived.trim())).await.status(), 200);
}

/// A plugin's address as a cluster's Service is: each connection made to it
/// is routed once, when it's made, and holds that route while it lives.
/// While the count it's handed is above nought, each new connection goes to
/// `stale` (an endpoint not yet updated, its address already another
/// plugin's pod) and takes one off; every other to `current`. Its base URL.
async fn routed_once_per_connection(stale: String, current: String, stale_next: Arc<AtomicUsize>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let backend = |url: &str| url.trim_start_matches("http://").to_owned();
    let (stale, current) = (backend(&stale), backend(&current));
    tokio::spawn(async move {
        loop {
            let (mut inbound, _) = listener.accept().await.unwrap();
            let was_stale = stale_next.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok();
            let to = if was_stale { stale.clone() } else { current.clone() };
            tokio::spawn(async move {
                let mut outbound = tokio::net::TcpStream::connect(to).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            });
        }
    });
    at
}

#[tokio::test]
async fn a_manifest_read_from_another_plugin_is_not_read_over_that_connection_again() {
    // After every pod rolled at once: a plugin's address first reached
    // another plugin's new pod. Refused, as another id's; but the server kept
    // that connection and read another plugin's manifest over it at every
    // registration after, refusing it until it restarted.
    let s = common::Server::start(Some(KEY), false).await;
    let other = common::spawn(runtime::router(Arc::new(Shelf("other")))).await;
    let acme = common::spawn(runtime::router(Arc::new(Shelf("acme")))).await;
    let at = routed_once_per_connection(other, acme, Arc::new(AtomicUsize::new(1))).await;

    let confused = s.register_url(&at, Some(&token("acme"))).await;
    assert_eq!(confused.status(), 403, "another plugin answered: refused, never held to");
    assert!(confused.text().await.unwrap().contains("other"));
    assert_eq!(s.register_url(&at, Some(&token("acme"))).await.status(), 200, "its next registration reaches it");
}

#[tokio::test]
async fn a_call_refused_by_another_plugin_is_not_sent_over_that_connection_again() {
    // During a full roll: acme's address first reached another plugin's new pod,
    // which refused acme's key at every call made over that connection while
    // the server kept it, and acme looked down.
    let state = AppState::new(
        Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        Some(plugin_tokens::PluginTokens::new(KEY)),
        false,
    );
    state.registry.deployed(["acme".to_owned()]);
    let s = common::Server::serve(state).await;
    let other = runtime::bind().await.unwrap();
    let other_at = other.url.clone();
    let other = other.serve(Shelf("other"), &s.plugins, Some(token("other")));
    let acme = common::spawn(runtime::router(Arc::new(Shelf("acme")))).await;
    let stale_next = Arc::new(AtomicUsize::new(0));
    let at = routed_once_per_connection(other_at, acme, stale_next.clone()).await;
    assert_eq!(s.register_url(&at, Some(&token("acme"))).await.status(), 200);

    stale_next.store(1, Ordering::SeqCst);
    let http = reqwest::Client::new();
    let library = || async {
        let v: Value = http.get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
        v["rows"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert!(library().await.is_empty(), "refused by the plugin it reached");
    assert_eq!(library().await, ["acme"], "its next call reaches it");
    other.stop();
}

#[tokio::test]
async fn a_new_plugin_starts_off_unless_the_deployment_runs_it_or_palantarr_installed_it() {
    let state = AppState::new(
        Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        Some(plugin_tokens::PluginTokens::new(KEY)),
        false,
    );
    state.registry.deployed(["deployed".to_owned()]);
    let s = common::Server::serve(state.clone()).await;
    for id in ["deployed", "stranger"] {
        assert_eq!(s.register(Shelf(id), Some(&token(id))).await.status(), 200);
    }
    // A pod palantarr made for it.
    let pod = common::spawn(runtime::router(Arc::new(Shelf("pod")))).await;
    state.registry.bind(&state.store, "pod", &pod).await.unwrap();
    assert_eq!(s.register_url(&pod, Some(&token("pod"))).await.status(), 200);

    let http = reqwest::Client::new();
    let providers = || async {
        let v: Value =
            http.get(format!("{}/api/v1/providers/library", s.ui)).send().await.unwrap().json().await.unwrap();
        let mut on: Vec<(String, bool)> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["plugin"].as_str().unwrap().to_owned(), p["enabled"] == true))
            .collect();
        on.sort();
        on
    };
    let library = || async {
        let v: Value = http.get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
        let mut titles: Vec<String> =
            v["rows"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_owned()).collect();
        titles.sort();
        titles
    };

    assert_eq!(
        providers().await,
        [("deployed".into(), true), ("pod".into(), true), ("stranger".into(), false)],
        "holding a token for its id is not an admin's say"
    );
    assert_eq!(library().await, ["deployed", "pod"]);

    // An admin switches it on.
    let on = http
        .put(format!("{}/api/v1/providers/library", s.ui))
        .json(&json!([{ "plugin": "stranger", "enabled": true }]))
        .send()
        .await
        .unwrap();
    assert!(on.status().is_success());
    assert_eq!(library().await, ["deployed", "pod", "stranger"]);
}
