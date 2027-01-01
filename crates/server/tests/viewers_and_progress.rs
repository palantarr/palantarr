//! Integration tests for viewer contributions, link-viewer launch resolution,
//! and merged `progress` / `progress.write` across `/api/v1` and `/api/media/v1`.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    CheckOutcome, Manifest, MediaType, OfferedCapability, PluginCheck, PolicyAnswer, PolicyQuery, Progress,
    ProgressItem, ProgressQuery, ProgressUpdate, Viewer, ViewerOpen, ViewerOpenResponse, ViewerVerb,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

struct ReaderPlugin {
    id: &'static str,
    url_prefix: &'static str,
    written: Arc<Mutex<Vec<ProgressUpdate>>>,
    asked: Arc<Mutex<Vec<Value>>>,
    position: f64,
    last_hour: u32,
}

#[async_trait]
impl Plugin for ReaderPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            viewers: vec![
                Viewer::new(
                    "web-read",
                    format!("Read in {}", self.id),
                    ViewerVerb::Read,
                    ["application/epub+zip"],
                    ViewerOpen::Link,
                ),
                Viewer::new(
                    "inline-read",
                    "Inline reader",
                    ViewerVerb::Read,
                    ["application/pdf"],
                    ViewerOpen::Component { module: "reader.js".into(), element: "x-reader".into() },
                ),
            ],
            offers: vec![OfferedCapability::new(service::PROGRESS), OfferedCapability::new(service::PROGRESS_WRITE)],
            ..Default::default()
        }
    }

    async fn open_viewer(&self, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        if viewer == "web-read" {
            Ok(ViewerOpenResponse { url: format!("{}{item}", self.url_prefix) })
        } else {
            Err(PluginError::BadRequest("unknown viewer".into()))
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::PROGRESS => {
                self.asked.lock().unwrap().push(payload);
                // More than asked for: the server keeps what was.
                let read = |item_id: &str| ProgressItem {
                    item_id: item_id.into(),
                    media_type: "book".into(),
                    title: "Dune".into(),
                    finished: false,
                    position: Some(self.position),
                    cursor: Some(format!("p-{}", (self.position * 100.0) as u32)),
                    count: 1,
                    last_at: Some(Utc.with_ymd_and_hms(2026, 12, 9, self.last_hour, 0, 0).unwrap()),
                    size_bytes: None,
                    external_ids: Default::default(),
                };
                Ok(serde_json::to_value(Progress { items: vec![read("b1"), read("b2")] }).unwrap())
            }
            service::PROGRESS_WRITE => {
                let update: ProgressUpdate = serde_json::from_value(payload).unwrap();
                self.written.lock().unwrap().push(update);
                Ok(json!({ "ok": true }))
            }
            _ => Err(PluginError::Unsupported),
        }
    }
}

#[tokio::test]
async fn viewers_merge_into_contributions_and_open_link_validates_url() {
    let srv = common::Server::start(None, false).await;
    srv.register(
        ReaderPlugin {
            id: "good-reader",
            url_prefix: "https://reader.example.com/item/",
            written: Default::default(),
            asked: Default::default(),
            position: 0.4,
            last_hour: 10,
        },
        None,
    )
    .await;
    srv.register(
        ReaderPlugin {
            id: "evil-reader",
            url_prefix: "javascript:alert(",
            written: Default::default(),
            asked: Default::default(),
            position: 0.2,
            last_hour: 9,
        },
        None,
    )
    .await;
    let client = reqwest::Client::new();

    // 1. Contributions include viewers from live plugins.
    let contrib: Value =
        client.get(format!("{}/api/v1/contributions", srv.ui)).send().await.unwrap().json().await.unwrap();
    let viewers = contrib["viewers"].as_array().unwrap();
    assert_eq!(viewers.len(), 4);
    assert!(viewers.iter().any(|v| v["plugin"] == "good-reader" && v["id"] == "web-read" && v["verb"] == "read"));

    // 2. Link viewer resolves a valid https URL.
    let ok = client.get(format!("{}/api/v1/viewers/good-reader/web-read/open?item=b1", srv.ui)).send().await.unwrap();
    assert_eq!(ok.status(), 200);
    let body: Value = ok.json().await.unwrap();
    assert_eq!(body["url"], "https://reader.example.com/item/b1");

    // 3. Unsafe javascript: URL from a plugin is rejected with 502.
    let bad = client.get(format!("{}/api/v1/viewers/evil-reader/web-read/open?item=b1", srv.ui)).send().await.unwrap();
    assert_eq!(bad.status(), 502);

    // 4. Calling /open on a Component viewer is rejected with 400.
    let comp =
        client.get(format!("{}/api/v1/viewers/good-reader/inline-read/open?item=b1", srv.ui)).send().await.unwrap();
    assert_eq!(comp.status(), 400);
}

#[tokio::test]
async fn progress_merges_on_read_and_broadcasts_to_all_on_write() {
    let srv = common::Server::start(None, false).await;
    let w1 = Arc::new(Mutex::new(vec![]));
    let w2 = Arc::new(Mutex::new(vec![]));
    srv.register(
        ReaderPlugin {
            id: "reader-a",
            url_prefix: "https://a.example.com/",
            written: w1.clone(),
            asked: Default::default(),
            position: 0.35,
            last_hour: 10,
        },
        None,
    )
    .await;
    srv.register(
        ReaderPlugin {
            id: "reader-b",
            url_prefix: "https://b.example.com/",
            written: w2.clone(),
            asked: Default::default(),
            position: 0.80,
            last_hour: 12,
        },
        None,
    )
    .await;
    let client = reqwest::Client::new();

    // Read merged progress via public media API: most recent first.
    let read: Value = client
        .get(format!("{}/api/media/v1/progress/reader-a/book/b1", srv.ui))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = read["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["plugin"], "reader-b");
    assert_eq!(items[0]["cursor"], "p-80");
    assert_eq!(items[1]["plugin"], "reader-a");

    // Write progress via public media API: broadcast to BOTH providers.
    let put = client
        .put(format!("{}/api/media/v1/progress/reader-a/book/b1", srv.ui))
        .json(&json!({
            "item_id": "b1",
            "media_type": "book",
            "finished": false,
            "position": 0.92,
            "cursor": "chapter-11"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(put.status(), 200);
    let put_body: Value = put.json().await.unwrap();
    assert_eq!(put_body["updated"], json!(["reader-a", "reader-b"]));
    assert_eq!(w1.lock().unwrap().len(), 1);
    assert_eq!(w2.lock().unwrap().len(), 1);
    assert_eq!(w1.lock().unwrap()[0].cursor.as_deref(), Some("chapter-11"));
    assert_eq!(w2.lock().unwrap()[0].position, Some(0.92));
}

#[tokio::test]
async fn progress_asks_each_plugin_for_the_one_title_and_merges_their_answers() {
    let srv = common::Server::start(None, false).await;
    let asked = Arc::new(Mutex::new(vec![]));
    for (id, hour) in [("reader-a", 10), ("reader-b", 12)] {
        let reader = ReaderPlugin {
            id,
            url_prefix: "https://reader.example.com/",
            written: Default::default(),
            asked: asked.clone(),
            position: 0.5,
            last_hour: hour,
        };
        srv.register(reader, None).await;
    }

    let read: Value =
        reqwest::get(format!("{}/api/media/v1/progress/reader-a/book/b1", srv.ui)).await.unwrap().json().await.unwrap();

    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2, "each progress plugin is asked");
    for q in asked {
        assert_eq!(serde_json::from_value::<ProgressQuery>(q).unwrap(), ProgressQuery::one("book", "b1"));
    }
    let merged: Vec<(&str, &str)> = read["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["plugin"].as_str().unwrap(), i["item_id"].as_str().unwrap()))
        .collect();
    assert_eq!(merged, [("reader-b", "b1"), ("reader-a", "b1")], "the title asked for, latest first");
}

struct DenyBookPolicy;

#[async_trait]
impl Plugin for DenyBookPolicy {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "deny-policy".into(),
            name: "Deny Policy".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        Ok(PolicyAnswer { allowed: vec![false; q.items.len()] })
    }
}

#[tokio::test]
async fn policy_denied_item_is_blocked_from_open_viewer_and_progress() {
    let srv = common::Server::start(None, false).await;
    let written = Arc::new(Mutex::new(vec![]));
    srv.register(
        ReaderPlugin {
            id: "reader",
            url_prefix: "https://reader.example.com/",
            written: written.clone(),
            asked: Default::default(),
            position: 0.5,
            last_hour: 10,
        },
        None,
    )
    .await;
    srv.register(DenyBookPolicy, None).await;
    let client = reqwest::Client::new();

    let open = client
        .get(format!("{}/api/v1/viewers/reader/web-read/open?item=b1&media_type=book", srv.ui))
        .send()
        .await
        .unwrap();
    assert_eq!(open.status(), 403);
    // A link viewer opens its own plugin's item: naming another owner doesn't
    // move the policy check off the item it opens.
    let elsewhere = client
        .get(format!("{}/api/v1/viewers/reader/web-read/open?item=b1&media_type=book&item_plugin=other", srv.ui))
        .send()
        .await
        .unwrap();
    assert_eq!(elsewhere.status(), 403);

    let get_p = client.get(format!("{}/api/media/v1/progress/reader/book/b1", srv.ui)).send().await.unwrap();
    assert_eq!(get_p.status(), 403);

    let put_p = client
        .put(format!("{}/api/media/v1/progress/reader/book/b1", srv.ui))
        .json(&json!({ "item_id": "b1", "media_type": "book", "position": 0.5 }))
        .send()
        .await
        .unwrap();
    assert_eq!(put_p.status(), 403);
    assert!(written.lock().unwrap().is_empty(), "denied progress update must not reach plugins");
}

#[tokio::test]
async fn put_progress_rejects_invalid_position_and_cursor() {
    let srv = common::Server::start(None, false).await;
    let written = Arc::new(Mutex::new(vec![]));
    srv.register(
        ReaderPlugin {
            id: "reader",
            url_prefix: "https://reader.example.com/",
            written: written.clone(),
            asked: Default::default(),
            position: 0.5,
            last_hour: 10,
        },
        None,
    )
    .await;
    let client = reqwest::Client::new();
    let url = format!("{}/api/media/v1/progress/reader/book/b1", srv.ui);

    for bad in [
        json!({ "item_id": "b1", "media_type": "book", "position": 1.5 }),
        json!({ "item_id": "b1", "media_type": "book", "position": -0.1 }),
        json!({ "item_id": "b1", "media_type": "book", "cursor": "x".repeat(2000) }),
        json!({ "item_id": "b1", "media_type": "book", "cursor": "line1\nline2" }),
    ] {
        let resp = client.put(&url).json(&bad).send().await.unwrap();
        assert_eq!(resp.status(), 400, "expected 400 for {bad}");
    }
    assert!(written.lock().unwrap().is_empty());
}

/// A way to open items that's only sometimes there, as its own check says.
struct SometimesThere {
    id: &'static str,
    missing: Option<&'static str>,
}

#[async_trait]
impl Plugin for SometimesThere {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "0.1.0".into(),
            checks: vec![PluginCheck { id: "here".into(), label: "Here".into() }],
            viewers: vec![
                Viewer { check: Some("here".into()), ..Viewer::link("run", "Run", ViewerVerb::Launch, ["*/*"]) },
                Viewer::link("web", "Web", ViewerVerb::Launch, ["*/*"]),
            ],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        assert_eq!(id, "here");
        Ok(match self.missing {
            Some(why) => CheckOutcome::failed(why),
            None => CheckOutcome::ok("ready"),
        })
    }

    async fn check_for(&self, id: &str, types: &[String]) -> Result<CheckOutcome, PluginError> {
        assert_eq!(id, "here");
        Ok(match types.iter().any(|t| t == "kind:b") {
            true => CheckOutcome::failed("kind b needs its part"),
            false => CheckOutcome::ok("ready"),
        })
    }
}

#[tokio::test]
async fn a_viewer_says_whether_it_can_open_by_its_plugins_own_check() {
    let srv = common::Server::start(None, false).await;
    srv.register(SometimesThere { id: "here-now", missing: None }, None).await;
    srv.register(SometimesThere { id: "not-here", missing: Some("no emulator installed on this device") }, None).await;
    let client = reqwest::Client::new();
    let ask = |plugin: &str, viewer: &str| {
        let (viewer, query) = viewer.split_once('?').unwrap_or((viewer, ""));
        let url = format!("{}/api/v1/viewers/{plugin}/{viewer}/available?{query}", srv.ui);
        let client = client.clone();
        async move { client.get(url).send().await.unwrap() }
    };

    let ready: Value = ask("here-now", "run").await.json().await.unwrap();
    assert_eq!(ready, json!({"available": true}));
    let missing: Value = ask("not-here", "run").await.json().await.unwrap();
    assert_eq!(missing, json!({"available": false, "missing": "no emulator installed on this device"}));
    let unchecked: Value = ask("not-here", "web").await.json().await.unwrap();
    assert_eq!(unchecked, json!({"available": true}), "a viewer naming no check is always available");

    // Of one item, by its types.
    let of_a: Value = ask("here-now", "run?types=kind%3Aa").await.json().await.unwrap();
    assert_eq!(of_a, json!({"available": true}));
    let of_b: Value = ask("here-now", "run?types=a%2Fx,kind%3Ab").await.json().await.unwrap();
    assert_eq!(of_b, json!({"available": false, "missing": "kind b needs its part"}));
    let again: Value = ask("here-now", "run").await.json().await.unwrap();
    assert_eq!(again, json!({"available": true}), "one item's answer isn't another's");

    assert_eq!(ask("not-here", "nothing").await.status(), 404);
    assert_eq!(ask("nobody", "run").await.status(), 404);
}

/// A plugin with a viewer that has threads, and one that hasn't.
struct Heavy;

#[async_trait]
impl Plugin for Heavy {
    fn manifest(&self) -> Manifest {
        let open = || ViewerOpen::Component { module: "v.js".into(), element: "x-v".into() };
        let viewer = |id: &str| Viewer::new(id, "Heavy", ViewerVerb::Launch, ["a/b"], open());
        let viewers = vec![viewer("plain"), Viewer { threads: true, ..viewer("fast") }];
        Manifest { viewers, ..Manifest::new("heavy", "Heavy", "1") }
    }
}

#[tokio::test]
async fn a_viewer_has_threads_once_an_admin_approves_them() {
    let srv = common::Server::start(None, false).await;
    srv.register(Heavy, None).await;
    let client = reqwest::Client::new();
    let get = async |path: &str| -> Value {
        client.get(format!("{}/api/v1/{path}", srv.ui)).send().await.unwrap().json().await.unwrap()
    };
    let set = async |approved: bool| {
        let url = format!("{}/api/v1/broker/grants/heavy/threads.fast", srv.ui);
        let r = client.put(url).json(&json!({ "approved": approved })).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    };

    let asked = get("broker/grants").await;
    let asked: Vec<&Value> = asked["grants"].as_array().unwrap().iter().filter(|g| g["consumer"] == "heavy").collect();
    assert_eq!(asked.len(), 1, "only of the one that has them: {asked:?}");
    assert_eq!((&asked[0]["capability"], &asked[0]["approved"]), (&json!("threads.fast"), &Value::Null));
    assert!(asked[0]["reason"].as_str().unwrap().contains("a precise clock"), "{asked:?}");

    assert_eq!(get("contributions").await["threads"], json!([]), "not approved yet");
    set(true).await;
    assert_eq!(get("contributions").await["threads"], json!(["heavy:fast"]));
    set(false).await;
    assert_eq!(get("contributions").await["threads"], json!([]), "revoked");
}
