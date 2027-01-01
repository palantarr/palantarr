//! Requests, the built-in plugin, through a real server: a user's request
//! waits for an approver, goes to the item's plugin once approved, and is
//! brought up to date by it; an approver's own goes straight through; what
//! a user may not see, they don't.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use async_trait::async_trait;
use palantarr_sdk::{
    ItemRef, ItemStatus, Manifest, MediaType, OfferedCapability, PluginEvent, RequestOutcome, RequestStatus, Variant,
    runtime::{Plugin, PluginError},
    service,
    testing::eventually,
};
use palantarr_stack_tests::{
    Server,
    requests::{Ui, server, stack},
};
use serde_json::{Value, json};

#[tokio::test]
async fn a_users_request_waits_for_an_approver_then_goes_to_its_plugin() {
    let ui = stack().await;
    let (status, made) = ui.ask("bo@example.com", "3").await;
    assert_eq!(status, 200, "{made}");
    assert_eq!(made["status"], "waiting");
    let key = made["key"].as_str().unwrap().to_owned();
    // Asking again is the same request.
    assert_eq!(ui.ask("bo@example.com", "3").await.1["key"], key);

    // Only an approver sees everyone's, and decides.
    assert_eq!(ui.get("plugins/palantarr-requests/app/all", "bo@example.com").await.0, 403);
    assert_eq!(ui.post("plugins/palantarr-requests/app/approve", "bo@example.com", json!({"key": key})).await.0, 403);
    let (_, all) = ui.get("plugins/palantarr-requests/app/all", "ada@example.com").await;
    assert_eq!(all["requests"][0]["owner"], "bo@example.com");
    let (status, approved) =
        ui.post("plugins/palantarr-requests/app/approve", "ada@example.com", json!({"key": key})).await;
    assert_eq!(status, 200, "{approved}");
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["decided_by"], "ada@example.com");
    assert_eq!(ui.post("plugins/palantarr-requests/app/approve", "ada@example.com", json!({"key": key})).await.0, 422);

    // Looking asks the shop: it has arrived; `can_approve` reflects permissions
    // so non-approvers don't need to probe `GET all` and trigger 403s.
    let (_, mine) = ui.get("plugins/palantarr-requests/app/mine", "bo@example.com").await;
    assert_eq!(mine["can_approve"], false);
    assert_eq!(mine["requests"].as_array().unwrap().len(), 1);
    assert_eq!(mine["requests"][0]["status"], "available");
    assert_eq!(mine["failures"], json!([]));
    let (_, ada_mine) = ui.get("plugins/palantarr-requests/app/mine", "ada@example.com").await;
    assert_eq!(ada_mine["can_approve"], true);
    assert_eq!(ada_mine["requests"], json!([]));

    // Only its owner withdraws it.
    assert_eq!(ui.post("plugins/palantarr-requests/app/withdraw", "ada@example.com", json!({"key": key})).await.0, 422);
    assert_eq!(ui.post("plugins/palantarr-requests/app/withdraw", "bo@example.com", json!({"key": key})).await.0, 200);
    assert_eq!(ui.get("plugins/palantarr-requests/app/mine", "bo@example.com").await.1["requests"], json!([]));
}

#[tokio::test]
async fn an_approvers_request_goes_straight_through_and_a_refusal_keeps_nothing() {
    let ui = stack().await;
    let (_, made) = ui.ask("ada@example.com", "4").await;
    assert_eq!(made["status"], "approved");
    assert_eq!(made["decided_by"], "ada@example.com");

    let (status, bad) = ui.ask("ada@example.com", "bad").await;
    assert_eq!(status, 502);
    assert!(bad["error"].as_str().unwrap().contains("no such thing"), "{bad}");
    assert_eq!(
        ui.get("plugins/palantarr-requests/app/mine", "ada@example.com").await.1["requests"].as_array().unwrap().len(),
        1
    );

    // A plugin that doesn't take requests for it.
    let elsewhere = json!({"plugin": "nobody", "media_type": "thing", "item_id": "1", "title": "?"});
    assert_eq!(ui.post("plugins/palantarr-requests/app/requests", "ada@example.com", elsewhere).await.0, 502);
}

/// The shop offers no `artwork`: its covers are shown as it takes requests.
#[tokio::test]
async fn a_requests_cover_shows_from_a_plugin_that_offers_no_artwork() {
    let ui = stack().await;
    let thing = json!({
        "plugin": "shop", "media_type": "thing", "item_id": "7", "title": "Thing 7",
        "image": "/api/v1/plugins/shop/images/cover/7.jpg",
    });
    let (status, made) = ui.post("plugins/palantarr-requests/app/requests", "bo@example.com", thing).await;
    assert_eq!(status, 200, "{made}");
    let cover = made["image"].as_str().unwrap();
    assert!(cover.starts_with("/api/v1/plugins/palantarr-requests/images/"), "{cover}");
    let read = async |path: &str| {
        let path = path.trim_start_matches("/api/v1/");
        let r = ui.call(reqwest::Method::GET, path, "bo@example.com").send().await.unwrap();
        (r.status().as_u16(), r.bytes().await.unwrap())
    };
    let (status, bytes) = read(cover).await;
    assert_eq!((status, &bytes[..]), (200, &b"cover/7.jpg"[..]));
    assert_eq!(read(&cover.replace("cover/7.jpg", "gone.jpg")).await.0, 404);
    assert_ne!(read(&cover.replace("/shop/", "/nobody/")).await.0, 200);
}

#[tokio::test]
async fn a_declined_request_says_why_and_can_be_asked_again() {
    let ui = stack().await;
    let key = ui.ask("bo@example.com", "5").await.1["key"].as_str().unwrap().to_owned();
    let (_, declined) = ui
        .post("plugins/palantarr-requests/app/decline", "ada@example.com", json!({"key": key, "reason": "not now"}))
        .await;
    assert_eq!((declined["status"].as_str(), declined["message"].as_str()), (Some("declined"), Some("not now")));
    assert_eq!(ui.ask("bo@example.com", "5").await.1["status"], "waiting");
}

#[tokio::test]
async fn the_app_shows_requests_to_those_who_may_make_them() {
    let ui = stack().await;
    let ids = |c: &Value, what: &str| -> Vec<String> {
        c[what]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["plugin"] == "palantarr-requests")
            .map(|x| x["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, admin) = ui.get("contributions", "ada@example.com").await;
    assert_eq!(ids(&admin, "views"), ["request", "requests", "mine"]);
    assert_eq!(ids(&admin, "fills"), ["open", "waiting", "latest", "request", "request-row", "follow-tag"]);
    // Unsigned, as any plugin served from a checkout: framed.
    assert_eq!(admin["in_app"], json!([]));
    let (_, user) = ui.get("contributions", "bo@example.com").await;
    assert_eq!(ids(&user, "fills"), ["open", "latest", "request", "request-row", "follow-tag"]);
    let (_, guest) = ui.get("contributions", "cy@example.com").await;
    assert!(ids(&guest, "views").is_empty() && ids(&guest, "fills").is_empty());

    // Nor do they get its data.
    assert_eq!(ui.get("fills/palantarr-requests/waiting", "bo@example.com").await.0, 404);
    ui.ask("bo@example.com", "6").await;
    let (_, waiting) = ui.get("fills/palantarr-requests/waiting", "ada@example.com").await;
    assert_eq!((waiting["value"].as_str(), waiting["tone"].as_str()), (Some("1"), Some("warn")));
    let (_, open) = ui.get("fills/palantarr-requests/open", "bo@example.com").await;
    assert_eq!(open["value"], "1");
    let (_, latest) = ui.get("fills/palantarr-requests/latest", "bo@example.com").await;
    assert_eq!(latest["items"][0]["subtitle"], "Waiting for approval");
}

/// Takes requests slowly, counting them.
struct SlowShop {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl Plugin for SlowShop {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "slow".into(),
            name: "Slow".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::REQUEST)],
            ..Default::default()
        }
    }
    async fn request(&self, _: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        Ok(RequestOutcome { status: RequestStatus::Approved, message: None })
    }
}

/// A series' parts: two seasons, the first of two episodes.
fn seasons() -> Value {
    let part = |id: &str, kind: &str, number: u32, parts: Value| json!({ "id": id, "label": id, "kind": kind, "number": number, "parts": parts });
    let episodes = json!([part("s1e1", "episode", 1, json!([])), part("s1e2", "episode", 2, json!([]))]);
    json!({ "parts": [part("s1", "season", 1, episodes), part("s2", "season", 2, json!([]))] })
}

/// Takes requests for a series' variants and parts, and says how each is
/// coming along.
#[derive(Default)]
struct RichShop {
    seen: Arc<Mutex<Vec<ItemRef>>>,
}

#[async_trait]
impl Plugin for RichShop {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "rich".into(),
            name: "Rich".into(),
            version: "1".into(),
            media_types: vec![
                MediaType::new("series", "Series")
                    .variant(Variant::new("hd", "1080p"))
                    .variant(Variant::new("4k", "4K UHD")),
            ],
            offers: OfferedCapability::each(&[service::REQUEST, service::REQUEST_PARTS]),
            ..Default::default()
        }
    }
    async fn handle_capability(&self, _: &str, _: Value) -> Result<Value, PluginError> {
        Ok(seasons())
    }
    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.seen.lock().unwrap().push(item);
        Ok(RequestOutcome { status: RequestStatus::Approved, message: None })
    }
    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        Ok(items
            .into_iter()
            .map(|item| match item.variant.as_deref() {
                Some("4k") => ItemStatus {
                    item,
                    status: RequestStatus::Downloading,
                    progress: Some(62.5),
                    message: Some("1.4 GB left".into()),
                    ..Default::default()
                },
                Some("hd") => ItemStatus {
                    item,
                    status: RequestStatus::PartiallyAvailable,
                    message: Some("Season 1 ready".into()),
                    ..Default::default()
                },
                _ => ItemStatus {
                    item,
                    status: RequestStatus::Failed,
                    message: Some("No matching release".into()),
                    ..Default::default()
                },
            })
            .collect())
    }
}

#[tokio::test]
async fn concurrent_approvals_never_submit_upstream_twice() {
    let calls = Arc::new(AtomicUsize::new(0));
    let server = server().await;
    assert!(server.register(SlowShop { calls: calls.clone() }, None).await.status().is_success());
    let ui = Ui(server.ui.clone());

    // ada is first (admin), bo is user.
    ui.get("me", "ada@example.com").await;
    ui.get("me", "bo@example.com").await;
    // Wait for built-in requests plugin to register.
    eventually(|| ui.get("plugins/palantarr-requests/app/takers", "bo@example.com"), |r| r.0 == 200).await;

    let (st, made) = ui
        .post(
            "plugins/palantarr-requests/app/requests",
            "bo@example.com",
            json!({"plugin": "slow", "media_type": "thing", "item_id": "42", "title": "Thing 42"}),
        )
        .await;
    assert_eq!(st, 200, "{made}");
    let key = made["key"].as_str().unwrap().to_owned();

    // Two concurrent approvals for the same request: exactly one wins and
    // upstream is only called once.
    let (a, b) = tokio::join!(
        ui.post("plugins/palantarr-requests/app/approve", "ada@example.com", json!({"key": key})),
        ui.post("plugins/palantarr-requests/app/approve", "ada@example.com", json!({"key": key})),
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [200, 422], "a={a:?} b={b:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn variants_parts_and_richer_request_statuses_flow_end_to_end() {
    let seen = Arc::new(Mutex::new(vec![]));
    let server = server().await;
    assert!(server.register(RichShop { seen: seen.clone() }, None).await.status().is_success());
    let ui = Ui(server.ui.clone());
    let ask = |body: Value| ui.post("plugins/palantarr-requests/app/requests", "ada@example.com", body);

    // ada is admin (auto-approved).
    ui.get("me", "ada@example.com").await;
    eventually(|| ui.get("plugins/palantarr-requests/app/takers", "ada@example.com"), |r| r.0 == 200).await;

    // Request two distinct variants of the same series, plus specific parts.
    let (s1, r_hd) = ask(json!({"plugin": "rich", "media_type": "series", "item_id": "81189", "variant": "hd", "parts": ["s1", "s2"], "title": "Breaking Bad"})).await;
    let (s2, r_4k) = ask(
        json!({"plugin": "rich", "media_type": "series", "item_id": "81189", "variant": "4k", "title": "Breaking Bad"}),
    )
    .await;
    let missing = json!({"plugin": "rich", "media_type": "series", "item_id": "99999", "title": "Missing Show"});
    let (s3, _) = ask(missing.clone()).await;
    assert_eq!((s1, s2, s3), (200, 200, 200));
    assert_ne!(r_hd["key"], r_4k["key"], "distinct variants must have distinct request keys");

    // Upstream received the exact variant and parts selections.
    {
        let got = seen.lock().unwrap();
        let hd = got.iter().find(|r| r.variant.as_deref() == Some("hd")).unwrap();
        assert_eq!(hd.parts, vec!["s1", "s2"]);
    }
    assert_eq!(r_hd["part_names"], json!(["Season 1", "Season 2"]), "named for whoever decides");

    // Refresh via `GET mine` surfaces `downloading` (+ progress), `partially_available`, and `failed`.
    let (st, mine) = ui.get("plugins/palantarr-requests/app/mine", "ada@example.com").await;
    assert_eq!(st, 200);
    let reqs = mine["requests"].as_array().unwrap();
    assert_eq!(reqs.len(), 3);
    let d4k = reqs.iter().find(|r| r["variant"] == "4k").unwrap();
    assert_eq!(d4k["status"], "downloading");
    assert_eq!(d4k["progress"], 62.5);
    assert_eq!(d4k["message"], "1.4 GB left");

    let dhd = reqs.iter().find(|r| r["variant"] == "hd").unwrap();
    assert_eq!(dhd["status"], "partially_available");
    assert_eq!(dhd["parts"], json!(["s1", "s2"]));

    let dfail = reqs.iter().find(|r| r["item_id"] == "99999").unwrap();
    assert_eq!(dfail["status"], "failed");
    assert_eq!(dfail["message"], "No matching release");

    // A failed request can be re-requested cleanly.
    let (s4, retry) = ask(missing).await;
    assert_eq!(s4, 200);
    assert_eq!(retry["status"], "approved");
}

#[tokio::test]
async fn each_part_asked_for_is_a_request_of_its_own_unless_one_covers_it() {
    let seen = Arc::new(Mutex::new(vec![]));
    let server = server().await;
    assert!(server.register(RichShop { seen: seen.clone() }, None).await.status().is_success());
    assert!(server.register(SlowShop { calls: Arc::default() }, None).await.status().is_success());
    let ui = Ui(server.ui.clone());
    ui.get("me", "ada@example.com").await;
    let takers = eventually(
        || ui.get("plugins/palantarr-requests/app/takers", "ada@example.com"),
        |r| r.0 == 200 && r.1["rich"]["parts"] == json!(["series"]),
    )
    .await
    .1;
    assert_eq!(takers["slow"]["parts"], json!([]), "whole titles only: {takers}");
    let ask = |plugin: &str, media_type: &str, parts: &[&str]| {
        let body = json!({ "plugin": plugin, "media_type": media_type, "item_id": "7", "parts": parts, "title": "Lantern Hours" });
        ui.post(REQUESTS, "ada@example.com", body)
    };

    let there = "plugins/palantarr-requests/app/parts?plugin=rich&media_type=series&item_id=7";
    let (st, parts) = ui.get(there, "ada@example.com").await;
    assert_eq!((st, &parts["parts"][0]["parts"][1]["id"]), (200, &json!("s1e2")), "{parts}");

    let (_, first) = ask("rich", "series", &["s1"]).await;
    let (_, within) = ask("rich", "series", &["s1e2"]).await;
    assert_eq!(first["key"], within["key"], "season 1 is asked for: its episode is too");
    let (_, other) = ask("rich", "series", &["s2"]).await;
    assert_ne!(first["key"], other["key"]);
    let (_, whole) = ask("rich", "series", &[]).await;
    assert!(whole["key"] != first["key"] && whole["parts"].is_null(), "{whole}");
    let (_, after) = ask("rich", "series", &["s2", "s1e1"]).await;
    assert_eq!(after["key"], whole["key"], "all of it is asked for");
    let sent: Vec<_> = seen.lock().unwrap().iter().map(|r| r.parts.clone()).collect();
    assert_eq!(sent, [vec!["s1".to_owned()], vec!["s2".to_owned()], vec![]], "each sent once");

    let (st, said) = ask("rich", "series", &["s9"]).await;
    assert_eq!((st, said["error"].as_str().unwrap().contains("s9")), (422, true), "{said}");
    let (st, said) = ask("slow", "thing", &["s1"]).await;
    assert!(st == 422 && said["error"].as_str().unwrap().contains("whole titles only"), "{said}");
}

#[tokio::test]
async fn admins_see_all_users_requests_in_all_and_latest_widget_while_users_see_only_theirs() {
    let ui = stack().await;

    // Regular user (bo) requests two items; one stays waiting, one is approved, one is declined.
    let (st1, r_wait) = ui.ask("bo@example.com", "3").await;
    let (st2, r_appr) = ui.ask("bo@example.com", "4").await;
    let (st3, r_decl) = ui.ask("bo@example.com", "5").await;
    assert_eq!((st1, st2, st3), (200, 200, 200));

    let k_appr = r_appr["key"].as_str().unwrap().to_owned();
    let k_decl = r_decl["key"].as_str().unwrap().to_owned();
    assert_eq!(
        ui.post("plugins/palantarr-requests/app/approve", "ada@example.com", json!({"key": k_appr})).await.0,
        200
    );
    assert_eq!(
        ui.post("plugins/palantarr-requests/app/decline", "ada@example.com", json!({"key": k_decl, "reason": "dup"}))
            .await
            .0,
        200
    );

    // Admin (ada) makes a request of her own (auto-approved).
    let (st4, _) = ui.ask("ada@example.com", "6").await;
    assert_eq!(st4, 200);

    // `GET all`: approver sees every user's requests across all statuses; regular user gets 403.
    assert_eq!(ui.get("plugins/palantarr-requests/app/all", "bo@example.com").await.0, 403);
    let (st_all, all) = ui.get("plugins/palantarr-requests/app/all", "ada@example.com").await;
    assert_eq!(st_all, 200);
    let all_reqs = all["requests"].as_array().unwrap();
    assert_eq!(all_reqs.len(), 4);
    assert!(
        all_reqs
            .iter()
            .any(|r| r["owner"] == "bo@example.com" && r["key"] == r_wait["key"] && r["status"] == "waiting")
    );
    assert!(
        all_reqs.iter().any(|r| r["owner"] == "bo@example.com" && r["item_id"] == "4" && r["status"] == "available")
    );
    assert!(
        all_reqs.iter().any(|r| r["owner"] == "bo@example.com" && r["item_id"] == "5" && r["status"] == "declined")
    );
    assert!(
        all_reqs.iter().any(|r| r["owner"] == "ada@example.com" && r["item_id"] == "6" && r["status"] == "available")
    );

    // Home `latest` widget: regular user sees only their own requests without requester suffix.
    let (_, bo_latest) = ui.get("fills/palantarr-requests/latest", "bo@example.com").await;
    let bo_items = bo_latest["items"].as_array().unwrap();
    assert_eq!(bo_items.len(), 3);
    assert!(bo_items.iter().all(|i| i["title"] != "Thing 6"));
    assert!(bo_items.iter().all(|i| !i["subtitle"].as_str().unwrap().contains("·")));

    // Home `latest` widget: admin/approver sees all users' requests with requester name beside status.
    let (_, ada_latest) = ui.get("fills/palantarr-requests/latest", "ada@example.com").await;
    let ada_items = ada_latest["items"].as_array().unwrap();
    assert_eq!(ada_items.len(), 4);
    assert!(
        ada_items.iter().any(|i| i["title"] == "Thing 3" && i["subtitle"] == "Waiting for approval · bo"),
        "expected bo's waiting request with requester label, got {ada_items:?}"
    );
    assert!(
        ada_items.iter().any(|i| i["title"] == "Thing 4" && i["subtitle"] == "Available · bo"),
        "expected bo's available request with requester label, got {ada_items:?}"
    );
    assert!(
        ada_items.iter().any(|i| i["title"] == "Thing 5" && i["subtitle"] == "Declined · bo"),
        "expected bo's declined request with requester label, got {ada_items:?}"
    );
    assert!(
        ada_items.iter().any(|i| i["title"] == "Thing 6" && i["subtitle"] == "Available · ada"),
        "expected ada's request with requester label, got {ada_items:?}"
    );
}

/// Takes requests for series, books and restricted things; with
/// `offer_caps`, takes problem reports and removals too.
struct PortalShop {
    id: &'static str,
    ready: Arc<AtomicBool>,
    problems: Arc<Mutex<Vec<Value>>>,
    removals: Arc<Mutex<Vec<Value>>>,
    offer_caps: bool,
}

#[async_trait]
impl Plugin for PortalShop {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "1".into(),
            media_types: vec![
                MediaType::new("series", "Series")
                    .variant(Variant::new("hd", "1080p"))
                    .variant(Variant::new("4k", "4K")),
                MediaType::new("book", "Books"),
                MediaType::new("restricted", "Restricted"),
            ],
            offers: OfferedCapability::each(&[service::REQUEST, service::REQUEST_PARTS])
                .into_iter()
                .chain(
                    self.offer_caps
                        .then(|| [OfferedCapability::new("problem.report"), OfferedCapability::new("media.remove")])
                        .into_iter()
                        .flatten(),
                )
                .collect(),
            ..Default::default()
        }
    }

    async fn request(&self, _: ItemRef) -> Result<RequestOutcome, PluginError> {
        Ok(RequestOutcome { status: RequestStatus::Approved, message: None })
    }

    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let status =
            if self.ready.load(Ordering::SeqCst) { RequestStatus::Available } else { RequestStatus::Downloading };
        Ok(items.into_iter().map(|item| ItemStatus { item, status, ..Default::default() }).collect())
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::REQUEST_PARTS => Ok(seasons()),
            "problem.report" => {
                self.problems.lock().unwrap().push(payload);
                Ok(json!({ "accepted": true }))
            }
            "media.remove" => {
                self.removals.lock().unwrap().push(payload);
                Ok(json!({ "removed": true, "message": "Removed upstream" }))
            }
            _ => Err(PluginError::Unsupported),
        }
    }
}

/// Keeps the requests plugin's events.
struct EventWatcher {
    events: Arc<Mutex<Vec<PluginEvent>>>,
}

#[async_trait]
impl Plugin for EventWatcher {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "watcher".into(),
            name: "Watcher".into(),
            version: "1".into(),
            subscriptions: vec!["request.*".into(), "follow.*".into(), "problem.*".into(), "removal.*".into()],
            ..Default::default()
        }
    }
    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.events.lock().unwrap().push(event);
        Ok(())
    }
}

/// Requests with portal rules: an HD shop and a 4K one (which takes problem
/// reports and removals), the events watched; ada an admin, bo and cy users.
struct Portal {
    server: Server,
    ui: Ui,
    ready: Arc<AtomicBool>,
    problems: Arc<Mutex<Vec<Value>>>,
    removals: Arc<Mutex<Vec<Value>>>,
    events: Arc<Mutex<Vec<PluginEvent>>>,
}

const REQUESTS: &str = "plugins/palantarr-requests/app/requests";
const REMOVALS: &str = "plugins/palantarr-requests/app/removals";

impl Portal {
    /// The stack, its auto-approve rules, group gating, quotas and routing
    /// rules configured.
    async fn start() -> Portal {
        let server = server().await;
        let ui = Ui(server.ui.clone());
        let portal = Portal {
            server,
            ui,
            ready: Arc::default(),
            problems: Arc::default(),
            removals: Arc::default(),
            events: Arc::default(),
        };
        for (id, offer_caps) in [("shop-hd", false), ("shop-4k", true)] {
            let shop = PortalShop {
                id,
                ready: portal.ready.clone(),
                problems: portal.problems.clone(),
                removals: portal.removals.clone(),
                offer_caps,
            };
            assert!(portal.server.register(shop, None).await.status().is_success());
        }
        let watcher = EventWatcher { events: portal.events.clone() };
        portal.server.approve(&watcher.manifest()).await;
        assert!(portal.server.register(watcher, None).await.status().is_success());

        // ada = admin, bo = user, cy = user.
        for who in ["ada@example.com", "bo@example.com", "cy@example.com"] {
            portal.ui.get("me", who).await;
        }
        eventually(|| portal.ui.get("plugins/palantarr-requests/app/takers", "bo@example.com"), |r| r.0 == 200).await;
        let (st_cfg, _) = portal.ui.post("plugins/palantarr-requests/app/config", "ada@example.com", rules()).await;
        assert_eq!(st_cfg, 200);
        portal
    }

    /// ada's request of a series in 4K for cy.
    async fn delegated(&self) -> (u16, Value) {
        let body = json!({
            "plugin": "shop-hd",
            "media_type": "series",
            "item_id": "s2",
            "variant": "4k",
            "title": "4K Show",
            "on_behalf_of": "cy@example.com"
        });
        self.ui.post(REQUESTS, "ada@example.com", body).await
    }

    /// bo's request of a whole series, within the quota.
    async fn whole_series(&self) -> u16 {
        let body = json!({ "plugin": "shop-hd", "media_type": "series", "item_id": "s1", "title": "Big Series" });
        self.ui.post(REQUESTS, "bo@example.com", body).await.0
    }
}

/// Auto-approve rules, group gating, quotas, and routing rules.
fn rules() -> Value {
    json!({
        "version": 0,
        "config": {
            "auto_approve_rules": [
                { "media_type": "restricted", "group": "user", "allow": false, "auto_approve": false },
                { "media_type": "book", "group": "user", "allow": true, "auto_approve": true }
            ],
            "quotas": [
                { "media_type": "series", "group": "user", "limit": 2, "period_days": 7, "part_weight": 2 }
            ],
            "routing_rules": [
                { "media_type": "series", "variant": "4k", "target_plugin": "shop-4k" },
                { "media_type": "book", "field": "genre", "value": "Anime", "target_plugin": "shop-4k" }
            ]
        }
    })
}

#[tokio::test]
async fn portal_rules_gate_auto_approve_route_and_weigh_parts_against_quotas() {
    let portal = Portal::start().await;
    let ui = &portal.ui;

    // Group gating denies restricted media for regular user; auto-approve rule approves book.
    let restricted = json!({ "plugin": "shop-hd", "media_type": "restricted", "item_id": "r1", "title": "Restricted" });
    assert_eq!(ui.post(REQUESTS, "bo@example.com", restricted).await.0, 403);

    let book = json!({
        "plugin": "auto",
        "media_type": "book",
        "item_id": "b1",
        "title": "Manga Vol 1",
        "fields": { "genre": ["Anime", "Action"] }
    });
    let (st_book, book_req) = ui.post(REQUESTS, "bo@example.com", book).await;
    assert_eq!(st_book, 200, "{book_req}");
    assert_eq!(book_req["status"], "approved");
    assert_eq!(book_req["decided_by"], "auto");
    assert_eq!(book_req["plugin"], "shop-4k", "field routing rule should pick shop-4k");

    // Quota with part weighting: 2 parts * weight 2 = 4 > limit 2 -> rejected; whole item = 1 <= 2 -> ok.
    let parts = json!({
        "plugin": "shop-hd",
        "media_type": "series",
        "item_id": "s1",
        "parts": ["s1", "s2"],
        "title": "Big Series"
    });
    let (st, said) = ui.post(REQUESTS, "bo@example.com", parts).await;
    assert!(st == 422 && said["error"].as_str().unwrap().contains("quota"), "{said}");
    assert_eq!(portal.whole_series().await, 200);
}

#[tokio::test]
async fn an_approver_requests_for_a_user_and_a_variant_routes_it() {
    let portal = Portal::start().await;
    let for_cy = json!({
        "plugin": "shop-hd",
        "media_type": "series",
        "item_id": "s2",
        "title": "For Cy",
        "on_behalf_of": "cy@example.com"
    });
    assert_eq!(portal.ui.post(REQUESTS, "bo@example.com", for_cy).await.0, 403);

    let (st_del, del_req) = portal.delegated().await;
    assert_eq!(st_del, 200, "{del_req}");
    assert_eq!(del_req["owner"], "cy@example.com");
    assert_eq!(del_req["requested_by"], "ada@example.com");
    assert_eq!(del_req["plugin"], "shop-4k", "variant routing rule should pick shop-4k");
}

#[tokio::test]
async fn a_follow_is_announced_when_the_background_refresh_finds_it_and_can_be_dropped() {
    let portal = Portal::start().await;
    let ui = &portal.ui;
    assert_eq!(portal.delegated().await.0, 200);
    let show = json!({ "plugin": "shop-4k", "media_type": "series", "item_id": "s2", "title": "4K Show" });
    assert_eq!(ui.post("plugins/palantarr-requests/app/follow", "bo@example.com", show).await.0, 200);

    // The background scheduled job (`POST /api/v1/jobs/palantarr-requests/refresh/run`).
    portal.ready.store(true, Ordering::SeqCst);
    let (st_job, job_run) = ui.post("jobs/palantarr-requests/refresh/run", "ada@example.com", json!({})).await;
    assert_eq!(st_job, 200, "{job_run}");
    assert_eq!(job_run["ok"], true, "{job_run}");

    // Wait briefly for async event delivery to watcher.
    let events = &portal.events;
    eventually(|| async { events.lock().unwrap().iter().any(|e| e.kind == "follow.available") }, |seen| *seen).await;
    {
        let got = events.lock().unwrap();
        assert!(
            got.iter().any(|e| e.kind == "request.updated"
                && e.payload["status"] == "available"
                && e.item_id.as_deref() == Some("s2")),
            "{got:?}"
        );
        let follow_ev = got.iter().find(|e| e.kind == "follow.available").expect("follow.available event");
        assert_eq!(follow_ev.payload["followers"], json!(["bo@example.com"]));
    }

    // Unfollow removes the item from the user's follows list.
    let unfollow = json!({ "plugin": "shop-4k", "item_id": "s2" });
    assert_eq!(ui.post("plugins/palantarr-requests/app/unfollow", "bo@example.com", unfollow).await.0, 200);
    assert_eq!(ui.get("plugins/palantarr-requests/app/follows", "bo@example.com").await.1["follows"], json!([]));
}

#[tokio::test]
async fn a_problem_is_forwarded_to_its_plugin_and_resolved_by_an_admin() {
    let portal = Portal::start().await;
    let ui = &portal.ui;
    let report = json!({
        "plugin": "shop-4k",
        "media_type": "series",
        "item_id": "s2",
        "part": "s1e2",
        "title": "4K Show",
        "kind": "wrong_audio",
        "message": "French audio track missing"
    });
    let (st_prob, prob) = ui.post("plugins/palantarr-requests/app/problems", "bo@example.com", report).await;
    assert_eq!(st_prob, 200, "{prob}");
    assert_eq!(prob["forwarded_to"], json!(["shop-4k"]));
    assert_eq!(portal.problems.lock().unwrap().len(), 1);

    let resolution = json!({ "key": prob["key"], "status": "resolved", "resolution": "Replaced release" });
    let (st_res, resolved) =
        ui.post("plugins/palantarr-requests/app/problems/resolve", "ada@example.com", resolution).await;
    assert_eq!(st_res, 200, "{resolved}");
    assert_eq!(resolved["status"], "resolved");
}

#[tokio::test]
async fn a_removal_is_its_owners_to_ask_and_forwarded_once_approved() {
    let portal = Portal::start().await;
    let ui = &portal.ui;
    assert_eq!(portal.delegated().await.0, 200);
    assert_eq!(portal.whole_series().await, 200);

    // Not bo's: forbidden.
    let show = json!({ "plugin": "shop-4k", "media_type": "series", "item_id": "s2", "title": "4K Show" });
    assert_eq!(ui.post(REMOVALS, "bo@example.com", show).await.0, 403);

    let cys = json!({
        "plugin": "shop-4k",
        "media_type": "series",
        "item_id": "s2",
        "title": "4K Show",
        "reason": "Finished watching"
    });
    let (st_rem, rem) = ui.post(REMOVALS, "cy@example.com", cys).await;
    assert_eq!(st_rem, 200, "{rem}");
    assert_eq!(rem["status"], "waiting");

    let (st_rem_ok, rem_ok) = ui
        .post("plugins/palantarr-requests/app/removals/approve", "ada@example.com", json!({ "key": rem["key"] }))
        .await;
    assert_eq!(st_rem_ok, 200, "{rem_ok}");
    assert_eq!(rem_ok["status"], "approved");
    assert_eq!(rem_ok["forwarded_to"], "shop-4k");
    assert_eq!(portal.removals.lock().unwrap().len(), 1);

    // Regression: prefix-collision check on removal ownership (bo requested `s1`, NOT `s`).
    let prefix = json!({ "plugin": "shop-hd", "media_type": "series", "item_id": "s", "title": "Prefix" });
    assert_eq!(
        ui.post(REMOVALS, "bo@example.com", prefix).await.0,
        403,
        "item_id prefix must not grant removal permission for another item"
    );
}

#[tokio::test]
async fn the_plugin_ports_request_status_needs_the_plugins_key() {
    let portal = Portal::start().await;
    let unauth = reqwest::Client::new()
        .post(format!("{}/api/v1/plugins/shop-4k/requests/status", portal.server.plugins))
        .json(&json!([]))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status().as_u16(), 401);
}
