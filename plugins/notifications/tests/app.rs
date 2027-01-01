//! The plugin's own routes, called as the server calls them: over HTTP, for
//! a signed-in user (or none), with what they may do.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use chrono::{TimeZone, Utc};
use palantarr_plugin_notifications::{DeliveryLogEntry, Notifications, prefs::QueuedDigestItem};
use palantarr_sdk::{
    GRANT_HEADER, KEY_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER, http,
    runtime::{Expect, Served},
    testing::FakeServer,
};
use serde_json::{Value, json};

/// The plugin, served and registered with a server of its own.
struct Stack {
    server: FakeServer,
    plugin: String,
    _served: Served,
}

/// Who a call is for: a user and what they may do; `None`, no one.
type Who<'a> = Option<(&'a str, &'a str)>;

const ADMIN: Who = Some(("ada", "manage_plugins"));
const ALICE: Who = Some(("alice", "browse"));

async fn stack() -> Stack {
    let server = FakeServer::start().await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let plugin = bound.url.clone();
    let served = bound.serve(Notifications::default(), server.url(), None);
    served.host.register().await.unwrap();
    Stack { server, plugin, _served: served }
}

impl Stack {
    /// Calls `method path` as `who`: its status and JSON.
    async fn call(&self, method: &str, path: &str, who: Who<'_>, body: Option<Value>) -> (u16, Value) {
        let url = format!("{}/v1/app/{path}", self.plugin);
        let client = http::Client::new();
        let mut req = if method == "POST" { client.post(url) } else { client.get(url) };
        req = req.header(KEY_HEADER, "fake-key");
        if let Some((user, permissions)) = who {
            // The fake server takes a grant to be its user's id.
            req = req.header(USER_HEADER, user).header(USER_PERMISSIONS_HEADER, permissions).header(GRANT_HEADER, user);
        }
        if let Some(b) = body {
            req = req.json(&b).unwrap();
        }
        let r = req.send().await.unwrap();
        (r.status(), r.json().unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn a_user_saves_their_preferences_and_reads_them_back() {
    let s = stack().await;
    // Not called for a user: nobody's preferences to read or keep.
    assert_eq!(s.call("GET", "preferences", None, None).await.0, 422);
    assert_eq!(s.call("POST", "preferences", None, Some(json!({}))).await.0, 422);

    // Nothing kept yet: the defaults.
    let (status, got) = s.call("GET", "preferences", ALICE, None).await;
    assert_eq!(status, 200);
    assert_eq!(got["preferences"]["enabled"], true);
    assert_eq!(got["preferences"]["mode"], "instant");

    let mine = json!({
        "enabled": true,
        "mode": "digest",
        "categories": ["requests"],
        "quiet_start_utc": "22:00",
        "quiet_end_utc": "07:00",
        "personal_webhook_url": "https://hooks.example.com/u/alice",
    });
    // The UI saves with POST, the one write the server passes on.
    let (status, saved) = s.call("POST", "preferences", ALICE, Some(mine.clone())).await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["preferences"]["mode"], "digest");
    let (_, got) = s.call("GET", "preferences", ALICE, None).await;
    assert_eq!(got["preferences"]["personal_webhook_url"], "https://hooks.example.com/u/alice");
    assert_eq!(got["preferences"]["categories"], json!(["requests"]));
    // Another user has their own, the defaults still, and saving them
    // leaves hers.
    let bo: Who = Some(("bo", "browse"));
    let (_, theirs) = s.call("GET", "preferences", bo, None).await;
    assert!(!theirs.to_string().contains("alice"), "{theirs}");
    assert_eq!(theirs["preferences"]["mode"], "instant");
    assert_eq!(s.call("POST", "preferences", bo, Some(json!({ "enabled": false }))).await.0, 200);
    assert_eq!(s.call("GET", "preferences", ALICE, None).await.1, got);
    // Kept once, as hers: where the event handler, with no user to call
    // for, finds them by her id.
    let kept = s.server.host().store_of("alice").get::<Value>("user-prefs", "current").await.unwrap().unwrap();
    assert_eq!(kept.value["mode"], "digest");
    assert!(s.server.host().store().list_all::<Value>("user-prefs", "", None).await.unwrap().is_empty());
}

#[tokio::test]
async fn preferences_that_dont_hold_are_refused_and_not_kept() {
    let s = stack().await;
    for bad in [
        json!({ "mode": "sometimes" }),
        json!({ "quiet_start_utc": "22:00" }),
        json!({ "quiet_start_utc": "22:00", "quiet_end_utc": "25:00" }),
        json!({ "personal_webhook_url": "javascript:alert(1)" }),
    ] {
        let (status, why) = s.call("POST", "preferences", ALICE, Some(bad.clone())).await;
        assert_eq!(status, 422, "{bad}: {why}");
    }
    assert!(s.server.host().store_users("user-prefs").await.unwrap().is_empty());

    // The store failing is said, not taken for saved.
    s.server.fail_store_writes(Some("full"));
    assert_eq!(s.call("POST", "preferences", ALICE, Some(json!({}))).await.0, 502);
    s.server.fail_store(Some("down"));
    assert_eq!(s.call("GET", "preferences", ALICE, None).await.0, 502);
}

#[tokio::test]
async fn a_personal_webhook_on_this_machine_or_a_private_network_is_refused_on_save() {
    let s = stack().await;
    for local in [
        "http://localhost:8080/hook",
        "http://127.0.0.1/hook",
        "http://127.1/hook",
        "http://10.0.0.5/hook",
        "http://172.16.0.1/hook",
        "http://192.168.1.10/hook",
        "http://169.254.169.254/latest/meta-data",
        "http://[::1]/hook",
        "http://[fd00::1]/hook",
        "http://[fe80::1]/hook",
        "http://[::ffff:192.168.1.10]/hook",
    ] {
        let (status, why) = s.call("POST", "preferences", ALICE, Some(json!({ "personal_webhook_url": local }))).await;
        assert_eq!(status, 422, "{local}: {why}");
        assert!(why.to_string().contains("this machine or a private network"), "{local}: {why}");
    }
    assert!(s.server.host().store_users("user-prefs").await.unwrap().is_empty());

    let public = json!({ "personal_webhook_url": "https://hooks.example.com/u/alice" });
    assert_eq!(s.call("POST", "preferences", ALICE, Some(public)).await.0, 200);
}

#[tokio::test]
async fn the_admin_routes_need_someone_who_manages_plugins() {
    let s = stack().await;
    for (method, path) in [("GET", "logs"), ("POST", "test"), ("POST", "digest/flush")] {
        assert_eq!(s.call(method, path, None, Some(json!({}))).await.0, 403, "{path}");
        assert_eq!(s.call(method, path, ALICE, Some(json!({}))).await.0, 403, "{path}");
    }
}

#[tokio::test]
async fn the_log_shows_deliveries_newest_first_and_what_waits_for_a_digest() {
    let s = stack().await;
    let store = s.server.host().store();
    let at = |h| Utc.with_ymd_and_hms(2026, 11, 26, h, 0, 0).unwrap();
    for (key, hour, ok) in [("a", 8, true), ("b", 9, false)] {
        let entry = DeliveryLogEntry {
            id: key.into(),
            at: at(hour),
            channel: "ops".into(),
            kind: "webhook".into(),
            event_kind: "media.available".into(),
            ok,
            error: (!ok).then(|| "HTTP 500".into()),
        };
        store.put("delivery-log", key, &entry, Expect::Any).await.unwrap().unwrap();
    }
    let queued = QueuedDigestItem {
        event_kind: "media.available".into(),
        title: "Now available: Dune".into(),
        body: String::new(),
        at: at(10),
    };
    for user in ["alice", "bo"] {
        s.server.host().store_of(user).put("digest-queue", "1", &queued, Expect::Any).await.unwrap().unwrap();
    }

    let (status, got) = s.call("GET", "logs", ADMIN, None).await;
    assert_eq!(status, 200, "{got}");
    assert_eq!(got["channels"], json!([]));
    let ids: Vec<&str> = got["logs"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["b", "a"]);
    assert_eq!(got["logs"][0]["error"], "HTTP 500");
    assert_eq!(got["pending_digests"], 2);

    s.server.fail_store(Some("down"));
    assert_eq!(s.call("GET", "logs", ADMIN, None).await.0, 502);
}

#[tokio::test]
async fn a_test_with_no_channel_to_send_to_says_so() {
    let s = stack().await;
    for body in [None, Some(json!({})), Some(json!({ "channel": "  " })), Some(json!({ "channel": "nowhere" }))] {
        let (status, why) = s.call("POST", "test", ADMIN, body.clone()).await;
        assert_eq!(status, 422, "{body:?}");
        assert!(why.to_string().contains("no matching enabled notification channels"), "{why}");
    }
}

#[tokio::test]
async fn flushing_digests_by_hand_answers_what_the_job_would() {
    let s = stack().await;
    let (status, got) = s.call("POST", "digest/flush", ADMIN, None).await;
    assert_eq!(status, 200);
    assert_eq!(got["ok"], true);
    assert_eq!(got["message"], "No queued digest notifications");

    s.server.fail_store(Some("down"));
    assert_eq!(s.call("POST", "digest/flush", ADMIN, None).await.0, 502);
}

#[tokio::test]
async fn a_route_it_doesnt_have_is_refused() {
    let s = stack().await;
    let (status, why) = s.call("GET", "nowhere", ADMIN, None).await;
    assert_eq!(status, 422);
    assert!(why.to_string().contains("no GET nowhere"), "{why}");
    // A route answers its own method only.
    assert_eq!(s.call("GET", "digest/flush", ADMIN, None).await.0, 422);
}

/// What waits in a digest may be summarised by an assistant on the plugin's
/// own account: a user can't write it by the sync or an archive.
#[test]
fn what_waits_in_a_digest_is_not_a_users_to_write() {
    let manifest = palantarr_sdk::runtime::Plugin::manifest(&Notifications::default());
    assert!(!manifest.user_collection("digest-queue").follows_user());
    assert!(manifest.user_collection("user-prefs").follows_user());
}
