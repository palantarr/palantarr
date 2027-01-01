#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::Utc;
use palantarr_plugin_dashboard::Dashboard;
use palantarr_sdk::{GRANT_HEADER, USER_GROUP_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER, http};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use palantarr_sdk::KEY_HEADER;

/// The key the mock server issued: shown on every call to the plugin, as
/// the server shows it.
fn the_key() -> &'static str {
    "plugin-secret-key"
}

#[derive(Default)]
struct MockServerState {
    docs: HashMap<(String, String, String), Value>,
    broker_calls: Vec<Value>,
}

async fn start_mock_palantarr_server(state: Arc<Mutex<MockServerState>>, broker_response: Value) -> String {
    let broker_resp = Arc::new(broker_response);
    let app = Router::new()
        .route(
            "/api/v1/plugins",
            post(|| async {
                Json(json!({
                    "key": "plugin-secret-key",
                    "settings_version": 1
                }))
            }),
        )
        .route(
            "/api/v1/settings/plugin",
            get(|| async {
                Json(json!({
                    "version": 1,
                    "values": { "title": "Homelab Portal" }
                }))
            }),
        )
        .route(
            "/api/v1/store/{scope}/{collection}/{key}",
            get(
                |State(st): State<Arc<Mutex<MockServerState>>>,
                 Path((scope, collection, key)): Path<(String, String, String)>| async move {
                    let guard = st.lock().unwrap();
                    match guard.docs.get(&(scope, collection, key.clone())) {
                        Some(val) => (
                            StatusCode::OK,
                            Json(json!({
                                "key": key,
                                "value": val,
                                "version": 1,
                                "updated_at": Utc::now(),
                            })),
                        ),
                        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))),
                    }
                },
            )
            .put(
                |State(st): State<Arc<Mutex<MockServerState>>>,
                 Path((scope, collection, key)): Path<(String, String, String)>,
                 Json(body): Json<Value>| async move {
                    let mut guard = st.lock().unwrap();
                    let val = body.get("value").cloned().unwrap_or(body);
                    guard.docs.insert((scope, collection, key.clone()), val.clone());
                    (
                        StatusCode::OK,
                        Json(json!({
                            "key": key,
                            "value": val,
                            "version": 2,
                            "updated_at": Utc::now(),
                        })),
                    )
                },
            ),
        )
        .route(
            "/api/v1/broker/call",
            post({
                let broker_resp = broker_resp.clone();
                move |State(st): State<Arc<Mutex<MockServerState>>>, Json(req): Json<Value>| {
                    let broker_resp = broker_resp.clone();
                    async move {
                        st.lock().unwrap().broker_calls.push(req);
                        Json((*broker_resp).clone())
                    }
                }
            }),
        )
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

async fn start_ping_targets() -> String {
    let app = Router::new()
        .route("/ok", get(|| async { StatusCode::OK }))
        .route("/degraded", get(|| async { StatusCode::SERVICE_UNAVAILABLE }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn dashboard_router_serves_ui_docs_board_and_enforces_admin_rbac() {
    let router = palantarr_sdk::runtime::router(Arc::new(Dashboard::default()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let client = http::Client::new();
    let base = format!("http://{addr}");

    // UI module and docs served cleanly
    let js = client.get(format!("{base}/v1/ui/dashboard.js")).header(KEY_HEADER, the_key()).send().await.unwrap();
    assert_eq!(js.status(), 200);
    assert!(js.text().contains("palantarr-dashboard"));

    let doc = client.get(format!("{base}/v1/docs/README.md")).header(KEY_HEADER, the_key()).send().await.unwrap();
    assert_eq!(doc.status(), 200);

    // Unauthenticated board is forbidden
    let unauth = client.get(format!("{base}/v1/app/board")).header(KEY_HEADER, the_key()).send().await.unwrap();
    assert_eq!(unauth.status(), 403);

    // Signed-in regular user can fetch board (is_admin=false)
    let user_board = client
        .get(format!("{base}/v1/app/board"))
        .header(KEY_HEADER, the_key())
        .header(USER_HEADER, "alice")
        .header(USER_GROUP_HEADER, "family")
        .header(USER_PERMISSIONS_HEADER, "browse")
        .header(GRANT_HEADER, "g1")
        .send()
        .await
        .unwrap();
    assert_eq!(user_board.status(), 200);
    let body: Value = user_board.json().unwrap();
    assert_eq!(body["is_admin"], false);
    assert_eq!(body["caller_groups"], json!(["family"]));

    // Regular user cannot mutate manual tiles (403)
    let forbidden = client
        .post(format!("{base}/v1/app/tiles"))
        .header(KEY_HEADER, the_key())
        .header(USER_HEADER, "alice")
        .header(USER_GROUP_HEADER, "family")
        .header(USER_PERMISSIONS_HEADER, "browse")
        .header(GRANT_HEADER, "g1")
        .json(&json!({ "id": "", "group": "Media", "name": "Test" }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), 403);

    // Home stat fill responds cleanly
    let fill = client
        .get(format!("{base}/v1/fills/services-summary"))
        .header(KEY_HEADER, the_key())
        .header(USER_HEADER, "alice")
        .header(USER_GROUP_HEADER, "family")
        .header(USER_PERMISSIONS_HEADER, "browse")
        .header(GRANT_HEADER, "g1")
        .send()
        .await
        .unwrap();
    assert_eq!(fill.status(), 200);

    // A tile's icon is one of its images, named by its tile: an address
    // named directly is none (`aHR0cDovLzEyNy4wLjAuMTo5L2EucG5n` is
    // http://127.0.0.1:9/a.png).
    let icon =
        client.get(format!("{base}/v1/images/icon/aHR0cDovLzEyNy4wLjAuMTo5L2EucG5n")).header(KEY_HEADER, the_key());
    assert_eq!(icon.send().await.unwrap().status(), 404);
}

/// Who a call to the plugin is from: the headers the server adds.
struct Who {
    user: &'static str,
    group: &'static str,
    permissions: &'static str,
    grant: &'static str,
}

const ADMIN: Who = Who { user: "admin", group: "family", permissions: "admin,browse", grant: "g-admin" };
const ALICE: Who = Who { user: "alice", group: "family", permissions: "browse", grant: "g-alice" };

fn as_who(request: http::RequestBuilder, who: &Who) -> http::RequestBuilder {
    request
        .header(KEY_HEADER, the_key())
        .header(USER_HEADER, who.user)
        .header(USER_GROUP_HEADER, who.group)
        .header(USER_PERMISSIONS_HEADER, who.permissions)
        .header(GRANT_HEADER, who.grant)
}

/// Posts `body` to `url` as `who`: the status it answers.
async fn post_as(client: &http::Client, url: &str, who: &Who, body: &Value) -> u16 {
    as_who(client.post(url), who).json(body).unwrap().send().await.unwrap().status()
}

/// Gets `url` as `who`, which must answer 200: the JSON it answers.
async fn get_as(client: &http::Client, url: &str, who: &Who) -> Value {
    let resp = as_who(client.get(url), who).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    resp.json().unwrap()
}

/// What the broker answers: two tiles from one plugin, a failure from another.
fn broker_tiles() -> Value {
    json!({
        "answers": [{
            "plugin": "links-board",
            "payload": {
                "tiles": [
                    {
                        "id": "hp-player",
                        "group": "Media",
                        "name": "Player",
                        "url": "https://player.example",
                        "status": "up",
                        "allowed_groups": ["family", "admins"],
                        "source": "links",
                        "order": 1
                    },
                    {
                        "id": "hp-proxmox",
                        "group": "Infra",
                        "name": "Proxmox",
                        "url": "https://pve.example",
                        "status": "up",
                        "allowed_groups": ["admins"],
                        "source": "links",
                        "order": 1
                    }
                ]
            }
        }],
        "failures": [{
            "plugin": "docker-integration",
            "error": "socket proxy timeout"
        }]
    })
}

/// The admin's setup: a custom group ("Infra" order 1, before "Media"
/// default 1000) and two manual tiles with live HTTP ping (200 -> up,
/// 503 -> degraded); an unsafe URL is refused.
async fn admin_sets_up(client: &http::Client, plugin_url: &str, ping_base: &str) {
    let groups = format!("{plugin_url}/v1/app/groups");
    let infra = json!({ "id": "", "name": "Infra", "order": 1, "description": "Core cluster" });
    assert_eq!(post_as(client, &groups, &ADMIN, &infra).await, 200);

    let tiles = format!("{plugin_url}/v1/app/tiles");
    let ok = json!({
        "id": "",
        "group": "Media",
        "name": "Local OK",
        "url": format!("{ping_base}/ok"),
        "allowed_groups": [],
        "ping": true
    });
    assert_eq!(post_as(client, &tiles, &ADMIN, &ok).await, 200);
    let degraded = json!({
        "id": "",
        "group": "Infra",
        "name": "Local Degraded",
        "url": format!("{ping_base}/degraded"),
        "allowed_groups": ["admins"],
        "ping": true
    });
    assert_eq!(post_as(client, &tiles, &ADMIN, &degraded).await, 200);

    // Unsafe URL with newline rejected (422)
    let bad = json!({
        "id": "",
        "group": "Media",
        "name": "Bad",
        "url": "https://example.com\nX-Injected: 1",
        "allowed_groups": [],
        "ping": false
    });
    assert_eq!(post_as(client, &tiles, &ADMIN, &bad).await, 422);
}

#[tokio::test]
async fn full_stack_admin_crud_live_ping_broker_merge_and_group_filtering() {
    let ping_base = start_ping_targets().await;
    let server_state = Arc::new(Mutex::new(MockServerState::default()));
    let server_url = start_mock_palantarr_server(server_state.clone(), broker_tiles()).await;

    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let plugin_url = bound.url.clone();
    let served = bound.serve(Dashboard::default(), &server_url, None);
    // Ensure initial registration completes so Host has its plugin key.
    served.host.register().await.unwrap();

    let client = http::Client::new();
    admin_sets_up(&client, &plugin_url, &ping_base).await;

    // A regular user in "family" sees ONLY Media tiles (Player + Local OK) + partial failure banner.
    let fam_board = get_as(&client, &format!("{plugin_url}/v1/app/board"), &ALICE).await;
    assert_eq!(fam_board["failures"][0]["plugin"], "docker-integration");
    // Which plugins add tiles, and why one gave none, is an admin's to act on.
    assert_eq!(fam_board["sources"], json!([]));
    let fam_groups = fam_board["groups"].as_array().unwrap();
    assert_eq!(fam_groups.len(), 1);
    assert_eq!(fam_groups[0]["name"], "Media");
    assert_eq!(fam_groups[0]["tiles"].as_array().unwrap().len(), 2);
    assert_eq!(fam_groups[0]["tiles"][1]["status"], "up");
    assert_eq!(fam_groups[0]["tiles"][1]["status_text"], "HTTP 200");

    // Admin (in group "family") sees BOTH groups (Infra first due to order=1),
    // with admins-only tiles marked admin_preview=true and degraded ping status!
    let adm_board = get_as(&client, &format!("{plugin_url}/v1/app/board"), &ADMIN).await;
    assert_eq!(adm_board["title"], "Homelab Portal");
    assert_eq!(
        adm_board["sources"],
        json!([
            { "plugin": "docker-integration", "tiles": 0, "error": "socket proxy timeout" },
            { "plugin": "links-board", "tiles": 2 },
        ])
    );
    let adm_groups = adm_board["groups"].as_array().unwrap();
    assert_eq!(adm_groups.len(), 2);
    assert_eq!(adm_groups[0]["name"], "Infra");
    assert_eq!(adm_groups[0]["description"], "Core cluster");
    assert_eq!(adm_groups[0]["tiles"][0]["admin_preview"], true);
    assert_eq!(adm_groups[0]["tiles"][1]["status"], "degraded");
    assert_eq!(adm_groups[0]["tiles"][1]["status_text"], "HTTP 503");

    // Home stat widget reports degraded tone for admin (4 total tiles, 1 degraded).
    let fill_json = get_as(&client, &format!("{plugin_url}/v1/fills/services-summary"), &ADMIN).await;
    assert_eq!(fill_json["value"], "4");
    assert_eq!(fill_json["tone"], "warn");

    // Admin deletes a tile and a group cleanly.
    let del_tile = json!({ "id": "manual-infra-local-degraded" });
    assert_eq!(post_as(&client, &format!("{plugin_url}/v1/app/tiles/delete"), &ADMIN, &del_tile).await, 200);
    let del_grp = json!({ "id": "infra" });
    assert_eq!(post_as(&client, &format!("{plugin_url}/v1/app/groups/delete"), &ADMIN, &del_grp).await, 200);

    served.stop();
}

/// Posts `body` (if any) to `url` as `who`: the status and what it says.
async fn post_said(client: &http::Client, url: &str, who: &Who, body: Option<&Value>) -> (u16, String) {
    let req = as_who(client.post(url), who);
    let req = match body {
        Some(b) => req.json(b).unwrap(),
        None => req,
    };
    let r = req.send().await.unwrap();
    (r.status(), r.text())
}

#[tokio::test]
async fn an_admin_edits_tiles_and_groups_in_place_and_is_told_what_was_wrong() {
    let server_url = start_mock_palantarr_server(Arc::default(), json!({ "answers": [], "failures": [] })).await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let plugin_url = bound.url.clone();
    let served = bound.serve(Dashboard::default(), &server_url, None);
    served.host.register().await.unwrap();
    let client = http::Client::new();
    let (tiles, groups) = (format!("{plugin_url}/v1/app/tiles"), format!("{plugin_url}/v1/app/groups"));

    // The same tile and group again, changed: changed, not added.
    for name in ["Player", "Player v2"] {
        let tile = json!({ "id": "player", "group": "Media", "name": name });
        assert_eq!(post_as(&client, &tiles, &ADMIN, &tile).await, 200);
        let group = json!({ "id": "media", "name": "Media", "order": 2, "description": name });
        assert_eq!(post_as(&client, &groups, &ADMIN, &group).await, 200);
    }
    let kept = get_as(&client, &tiles, &ADMIN).await;
    let named = |list: &str, field: &str| -> Vec<Value> {
        kept[list].as_array().unwrap().iter().map(|t| json!([t["id"], t[field]])).collect()
    };
    assert_eq!(named("tiles", "name"), [json!(["player", "Player v2"])]);
    assert_eq!(named("groups", "description"), [json!(["media", "Player v2"])]);
    // Only an admin sees them to edit.
    assert_eq!(as_who(client.get(&tiles), &ALICE).send().await.unwrap().status(), 403);
    for path in ["tiles/delete", "groups", "groups/delete"] {
        let url = format!("{plugin_url}/v1/app/{path}");
        assert_eq!(post_as(&client, &url, &ALICE, &json!({ "id": "media", "name": "x" })).await, 403, "{path}");
    }
    // Deleted by the id the body names (the screen's Delete): gone.
    for (path, id) in [("tiles/delete", "player"), ("groups/delete", "media")] {
        let url = format!("{plugin_url}/v1/app/{path}");
        assert_eq!(post_as(&client, &url, &ADMIN, &json!({ "id": id })).await, 200, "{path}");
    }
    let left = get_as(&client, &tiles, &ADMIN).await;
    assert_eq!((&left["tiles"], &left["groups"]), (&json!([]), &json!([])));

    // What's wrong with what's asked is said.
    for (path, body, says) in [
        ("tiles", None, "JSON body required"),
        ("tiles", Some(json!({ "name": 7 })), "invalid tile"),
        ("tiles", Some(json!({ "id": "", "group": "Media", "name": " " })), "tile name is required"),
        (
            "tiles",
            Some(json!({ "id": "", "group": "Media", "name": "Ftp", "url": "ftp://example.com" })),
            "http:// or https://",
        ),
        (
            "tiles",
            Some(json!({ "id": "", "group": "Media", "name": "Meta", "icon": "http://169.254.169.254/latest" })),
            "tile icon must be a data:image/ or a web address beyond this machine",
        ),
        (
            "tiles",
            Some(json!({ "id": "", "group": "Media", "name": "Script", "icon": "javascript:alert(1)" })),
            "tile icon must be",
        ),
        ("tiles/delete", Some(json!({})), "invalid body"),
        ("groups", Some(json!({ "id": 1 })), "invalid group"),
        ("groups", Some(json!({ "id": "", "name": "" })), "group name is required"),
        ("groups/delete", None, "JSON body required"),
        ("nothing", None, "no route POST nothing"),
    ] {
        let (status, said) = post_said(&client, &format!("{plugin_url}/v1/app/{path}"), &ADMIN, body.as_ref()).await;
        assert_eq!(status, 422, "{path} {body:?}: {said}");
        assert!(said.contains(says), "{path} {body:?}: {said}");
    }
    served.stop();
}
