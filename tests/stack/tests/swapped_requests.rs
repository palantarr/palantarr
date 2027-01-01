//! The requests plugin swapped for another of another id: a user's request
//! still reaches the item's plugin, what they asked for is still listed as
//! theirs, the channels still hear of it, and nothing names the one that's
//! gone. A real server and real plugins, `palantarr-requests` not among them.
//! (A test file of its own: the channels come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::{Json, Router, routing::post};
use palantarr_sdk::{
    ANY_MEDIA_TYPE, AppRequest, Fill, FillContent, FromPlugin, ItemRef, Manifest, NeededCapability, OfferedCapability,
    Ui as Screen, announce,
    events::{REQUEST_UPDATED, RequestUpdated},
    runtime::{Plugin, PluginError, UiFile, caller, host},
    service,
    testing::eventually,
    uses::Use,
};
use palantarr_stack_tests::{
    Server,
    requests::{Shop, Ui},
};
use serde_json::{Value, json};

/// The one that's gone.
const GONE: &str = "palantarr-requests";
const ID: &str = "other-requests";

/// Another requests plugin: what's asked for goes straight to the item's
/// plugin. It has none of the usual one's code, names or routes.
#[derive(Default)]
struct OtherRequests {
    /// Whose each is, and what they asked for.
    asked: Mutex<Vec<(String, FromPlugin<ItemRef>)>>,
}

#[async_trait]
impl Plugin for OtherRequests {
    fn manifest(&self) -> Manifest {
        let button = Screen { module: "asks.js".into(), element: "x-other-ask".into() };
        Manifest {
            uses: vec![Use::Requests],
            fills: vec![
                Fill {
                    id: "ask".into(),
                    slot: "item.action".into(),
                    label: "Ask".into(),
                    content: FillContent::Component { ui: button },
                    needs: Some("request".into()),
                    ..Default::default()
                }
                .for_media_types(&[ANY_MEDIA_TYPE]),
            ],
            needs: vec![NeededCapability::new(service::REQUEST).reason("Ask the item's plugin for it.")],
            offers: vec![OfferedCapability::new(service::REQUESTED)],
            ..Manifest::new(ID, "Other requests", "0")
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "asks.js").then(|| UiFile::module(include_str!("../ui/asks.js")))
    }

    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        let body = r.body.filter(|_| r.method == "POST" && r.path == "asks").ok_or(PluginError::Unsupported)?;
        let title = body["title"].as_str().unwrap_or_default().to_owned();
        let of: FromPlugin<ItemRef> =
            serde_json::from_value(body).map_err(|e| PluginError::BadRequest(e.to_string()))?;
        let owner = caller().unwrap().user;
        let outcome =
            host().unwrap().request(&of.plugin, &of.item).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
        let update = RequestUpdated {
            key: format!("{owner}/{}", of.item.item_id),
            owner: owner.clone(),
            plugin: of.plugin.clone(),
            title,
            status: "requested".into(),
            ..Default::default()
        };
        announce::emit(REQUEST_UPDATED, &of.item.media_type, &of.item.item_id, &update).await;
        self.asked.lock().unwrap().push((owner, of));
        Ok(json!({ "status": outcome.status }))
    }

    async fn handle_capability(&self, capability: &str, _: Value) -> Result<Value, PluginError> {
        if capability != service::REQUESTED {
            return Err(PluginError::Unsupported);
        }
        let user = caller().unwrap().user;
        let asked = self.asked.lock().unwrap();
        Ok(json!(asked.iter().filter(|(owner, _)| *owner == user).map(|(_, of)| of).collect::<Vec<_>>()))
    }
}

/// A server with every kind of thing that hears of requests, the usual
/// requests plugin swapped for the other, and what its channel is sent.
async fn swapped() -> (Ui, Arc<Mutex<Vec<Value>>>) {
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let kept = heard.clone();
    let taken = post(move |Json(body): Json<Value>| async move { kept.lock().unwrap().push(body) });
    let hook = palantarr_stack_tests::spawn(Router::new().route("/hook", taken)).await;
    let channel = json!([{ "name": "all", "kind": "webhook", "url": format!("{hook}/hook"), "events": "request.*" }]);
    // SAFETY: set before the plugin (its only reader) starts; this test
    // file is its own process, and has one test.
    unsafe { std::env::set_var(palantarr_sdk::env_name("notifications", "channels"), channel.to_string()) };
    let s = Server::start(None, true).await;
    s.run(palantarr_plugin_notifications::Notifications::default()).await;
    s.run(palantarr_plugin_calendar::Calendar).await;
    s.run(palantarr_plugin_search::Search).await;
    s.run(OtherRequests::default()).await;
    assert!(s.register(Shop::default(), None).await.status().is_success());
    let ui = Ui(s.ui.clone());
    for who in ["ada@example.com", "bo@example.com"] {
        assert_eq!(ui.get("me", who).await.0, 200);
    }
    (ui, heard)
}

#[tokio::test]
async fn what_a_user_asks_for_goes_through_the_replacement_and_nothing_names_the_one_gone() {
    let (ui, heard) = swapped().await;
    let bo = "bo@example.com";
    let contributions = eventually(
        || async { ui.get("contributions", bo).await.1 },
        |c| c["fills"].as_array().is_some_and(|l| l.iter().any(|f| f["plugin"] == ID)),
    )
    .await;
    let asking: Vec<&Value> =
        contributions["fills"].as_array().unwrap().iter().filter(|f| f["slot"] == "item.action").collect();
    assert_eq!(asking.len(), 1, "{asking:?}");
    assert_eq!((&asking[0]["plugin"], &asking[0]["id"]), (&json!(ID), &json!("ask")));
    assert!(!contributions.to_string().contains(GONE), "{contributions}");

    let thing = json!({ "plugin": "shop", "media_type": "thing", "item_id": "3", "title": "Thing 3" });
    let (status, made) = ui.post(&format!("plugins/{ID}/app/asks"), bo, thing).await;
    assert_eq!((status, &made["status"]), (200, &json!("approved")), "{made}");

    // It's the item's own plugin that answers: one it hasn't is refused.
    let none = json!({ "plugin": "shop", "media_type": "thing", "item_id": "bad", "title": "Thing 0" });
    let (status, refused) = ui.post(&format!("plugins/{ID}/app/asks"), bo, none).await;
    assert!(status == 502 && refused.to_string().contains("no such thing"), "{status} {refused}");

    // Merged for whoever asked, and no one else.
    let (_, listed) = ui.get("requested", bo).await;
    assert_eq!(listed["failures"], json!([]));
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!((&listed["items"][0]["plugin"], &listed["items"][0]["item_id"]), (&json!("shop"), &json!("3")));
    assert_eq!(ui.get("requested", "ada@example.com").await.1["items"], json!([]));

    eventually(|| async { heard.lock().unwrap().len() }, |n| *n > 0).await;
    let heard = heard.lock().unwrap();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0]["title"], "Requested: Thing 3");
}
