//! A stored secret is in no answer the UI's port gives: every address the
//! server's source names is asked, and everything that writes a setting,
//! for a made-up value.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{collections::BTreeSet, path::Path, sync::Arc, time::Duration};

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Manifest, Setting, SettingKind,
    runtime::{self, Plugin, PluginError},
    testing::COMES_IN,
};
use palantarr_server::{api, registry::Registry, secrets::Sealer};
use reqwest::{Method as M, StatusCode};
use serde_json::{Value, json};

/// The first to sign in, so the admin; and someone who isn't.
const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";
/// In each secret stored, so one search finds any.
const MADE_UP: &str = "made-up-secret-7f3a";

/// Keeps a key, and servers each with a token.
struct Keyring;

#[async_trait]
impl Plugin for Keyring {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "keyring".into(),
            name: "Keyring".into(),
            version: "0".into(),
            settings: vec![
                Setting::new("key", "Key", SettingKind::Secret),
                Setting::new("limit", "Limit", SettingKind::Number),
                Setting::new("servers", "Servers", SettingKind::List)
                    .fields(vec![
                        Setting::new("name", "Name", SettingKind::Text),
                        Setting::new("token", "Token", SettingKind::Secret),
                    ])
                    .testable(),
            ],
            ..Default::default()
        }
    }

    async fn test_setting(&self, _: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        assert!(entry["token"].as_str().unwrap().contains(MADE_UP), "the test has the secret itself");
        Ok(CheckOutcome::ok("connected"))
    }
}

/// Every `/api/v1/...` address in the server's source, its parameters
/// filled in so those about a plugin are about the keyring.
fn addresses(folder: &Path, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            addresses(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for rest in text.split("\"/api/v1/").skip(1) {
                let address = rest.split('"').next().unwrap();
                let filled = address.split('/').map(|part| match part {
                    "{plugin}" | "{id}" | "{consumer}" => "keyring",
                    p if p.starts_with('{') => "servers",
                    p => p,
                });
                found.insert(filled.collect::<Vec<_>>().join("/"));
            }
        }
    }
}

/// The keyring's page of the server at `ui`, asked by `who`.
struct Asker {
    ui: String,
    http: reqwest::Client,
}

impl Asker {
    async fn ask(&self, who: &str, method: M, path: &str, body: Option<&Value>) -> (StatusCode, String) {
        let mut r = self.http.request(method, format!("{}/api/v1/{path}", self.ui)).header("X-Auth-Request-Email", who);
        if let Some(body) = body {
            r = r.json(body);
        }
        let mut r = r.send().await.unwrap();
        let (status, mut text) = (r.status(), format!("{:?}", r.headers()));
        // A stream of events never ends: what it says in a moment. Any other
        // answer is read whole.
        let kind = r.headers().get("content-type").and_then(|t| t.to_str().ok()).unwrap_or_default();
        let limit = if kind.starts_with("text/event-stream") { Duration::from_millis(300) } else { COMES_IN };
        while let Ok(Ok(Some(part))) = tokio::time::timeout(limit, r.chunk()).await {
            text.push_str(&String::from_utf8_lossy(&part));
        }
        (status, text)
    }

    /// The answer, which has no secret in it.
    async fn clean(&self, who: &str, method: M, path: &str, body: Option<&Value>) -> (StatusCode, String) {
        let (status, text) = self.ask(who, method.clone(), path, body).await;
        assert!(!text.contains(MADE_UP), "{method} {path}, asked by {who}, answers a secret: {text}");
        (status, text)
    }
}

#[tokio::test]
async fn no_answer_has_a_stored_secret_in_it() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET)
        .with_sealer(Sealer::from_key("0123456789abcdefghijklmnopqrstuv").unwrap());
    let s = common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state)).await,
    };
    let asker = Asker { ui: s.ui.clone(), http: reqwest::Client::new() };
    for who in [ADA, BO] {
        asker.ask(who, M::GET, "me", None).await;
    }
    let url = common::spawn(runtime::router(Arc::new(Keyring))).await;
    let registered: Value = s.register_url(&url, None).await.json().await.unwrap();

    // Saved, tested and refused: each answers without them.
    let settings = "plugins/keyring/settings";
    let entry = json!({ "name": "one", "token": format!("{MADE_UP}-token") });
    let values = json!({ "values": { "key": format!("{MADE_UP}-key"), "servers": [entry] } });
    assert_eq!(asker.clean(ADA, M::PUT, settings, Some(&values)).await.0, 200);
    let kept = json!({ "entry": { "name": "one" }, "keep_index": 0 });
    for body in [&json!({ "entry": entry }), &kept] {
        let (status, said) = asker.clean(ADA, M::POST, &format!("{settings}/servers/test"), Some(body)).await;
        assert!(status == 200 && said.contains("connected"), "{status} {said}");
    }
    for refused in [
        json!({ "values": { "key": { "in": MADE_UP } } }),
        json!({ "values": { "key": MADE_UP, "limit": "lots" } }),
        json!({ "values": { "servers": [{ "name": "one", "token": [MADE_UP] }] } }),
        json!({ "values": { "servers": MADE_UP } }),
    ] {
        let (status, _) = asker.clean(ADA, M::PUT, settings, Some(&refused)).await;
        assert!(status.is_client_error(), "{status}: {refused}");
    }
    assert_eq!(asker.clean(BO, M::PUT, settings, Some(&values)).await.0, 403);

    // What an admin sees is that they're set.
    let (_, view) = asker.clean(ADA, M::GET, settings, None).await;
    assert!(view.contains(r#""stored":true"#) && view.contains(r#""__secrets":["token"]"#), "{view}");

    let mut all = BTreeSet::new();
    addresses(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    for known in [settings, "settings", "settings/export", "plugins", "doctor", "contributions", "events"] {
        assert!(all.contains(known), "{known} isn't among {all:?}");
    }
    for who in [ADA, BO] {
        for path in &all {
            asker.clean(who, M::GET, path, None).await;
        }
    }

    // The plugin's own port gives them to the plugin they're for, alone.
    let own = |key: &str| asker.http.get(format!("{}/api/v1/settings/plugin", s.plugins)).bearer_auth(key).send();
    assert!(own(registered["key"].as_str().unwrap()).await.unwrap().text().await.unwrap().contains(MADE_UP));
    let another = common::Fixed(Manifest { id: "another".into(), name: "Another".into(), ..Default::default() });
    let theirs: Value = s.register(another, None).await.json().await.unwrap();
    for key in [theirs["key"].as_str().unwrap(), "no-such-key"] {
        let text = own(key).await.unwrap().text().await.unwrap();
        assert!(!text.contains(MADE_UP), "{text}");
    }
}
