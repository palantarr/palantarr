//! The admin's screen's routes, called as the server calls them, against a
//! server that keeps the plugin's store and answers its users and media
//! types.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_plugin_age_restriction::AgeRestriction;
use palantarr_sdk::{
    GRANT_HEADER, KEY_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER,
    http::{self, Method},
    runtime::Served,
    testing::{Answer, FakeServer, Upstream},
};
use serde_json::{Value, json};

/// The plugin, served and registered with a server: a store of its own,
/// with the users and media types answered in front of it.
struct Stack {
    store: FakeServer,
    plugin: String,
    _front: Upstream,
    _served: Served,
}

async fn stack() -> Stack {
    let store = FakeServer::start().await;
    let behind = store.url().to_owned();
    let front = Upstream::serving(move |asked| {
        let behind = behind.clone();
        async move {
            match asked.path.as_str() {
                "/api/v1/users" => Answer::json(json!({
                    "users": [{ "id": "kid@x", "name": "Kid", "group": "family" }],
                    "groups": [{ "id": "family", "label": "Family" }],
                })),
                "/api/v1/media-types" => Answer::json(json!([
                    { "id": "movie", "name": "Movies", "plugins": ["films"], "services": ["library"] },
                ])),
                _ => {
                    let method = if asked.method == "GET" {
                        Method::Get
                    } else if asked.method == "PUT" {
                        Method::Put
                    } else {
                        Method::Post
                    };
                    let url = format!("{behind}{}?{}", asked.path, asked.query);
                    let mut req = http::Client::new().request(method, url);
                    for (k, v) in &asked.headers {
                        req = req.header(k.clone(), v.clone());
                    }
                    let r = req.body(asked.body.clone()).send().await.unwrap();
                    Answer::text("application/json", r.bytes().to_vec()).with_status(r.status())
                }
            }
        }
    })
    .await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let plugin = bound.url.clone();
    let served = bound.serve(AgeRestriction, front.url(), None);
    served.host.register().await.unwrap();
    Stack { store, plugin, _front: front, _served: served }
}

impl Stack {
    async fn call(&self, method: &str, permissions: Option<&str>, body: Option<Value>) -> (u16, Value) {
        let url = format!("{}/v1/app/limits", self.plugin);
        let client = http::Client::new();
        let mut req = if method == "POST" { client.post(url) } else { client.get(url) };
        req = req.header(KEY_HEADER, "fake-key");
        if let Some(p) = permissions {
            req = req.header(USER_HEADER, "ada").header(USER_PERMISSIONS_HEADER, p).header(GRANT_HEADER, "g");
        }
        if let Some(b) = body {
            req = req.json(&b).unwrap();
        }
        let r = req.send().await.unwrap();
        (r.status(), r.json().unwrap_or(Value::Null))
    }
}

const ADMIN: Option<&str> = Some("manage_users");

#[tokio::test]
async fn only_who_manages_users_sees_or_sets_limits() {
    let s = stack().await;
    for method in ["GET", "POST"] {
        assert_eq!(s.call(method, None, None).await.0, 403);
        assert_eq!(s.call(method, Some("browse,manage_plugins"), None).await.0, 403);
    }
}

#[tokio::test]
async fn the_screen_shows_the_limits_and_who_and_what_to_set_them_for() {
    let s = stack().await;
    let (status, got) = s.call("GET", ADMIN, None).await;
    assert_eq!(status, 200, "{got}");
    assert_eq!(got["limits"], json!({ "groups": {}, "users": {} }));
    assert_eq!(got["version"], 0);
    assert_eq!(got["users"][0]["id"], "kid@x");
    assert_eq!(got["groups"][0]["label"], "Family");
    assert_eq!(got["media_types"], json!([{ "id": "movie", "name": "Movies" }]));

    s.store.fail_store(Some("down"));
    assert_eq!(s.call("GET", ADMIN, None).await.0, 502);
}

#[tokio::test]
async fn a_limit_is_set_and_cleared_over_the_version_it_was_made_against() {
    let s = stack().await;
    let set = json!({ "scope": "group", "id": "family", "limit": { "max_age": 12 }, "version": 0 });
    let (status, got) = s.call("POST", ADMIN, Some(set.clone())).await;
    assert_eq!(status, 200, "{got}");
    assert_eq!(got["limits"]["groups"]["family"]["max_age"], 12);
    assert_eq!(got["version"], 1);

    // Made against what's no longer there: refused, nothing changed.
    let (status, why) = s.call("POST", ADMIN, Some(set)).await;
    assert_eq!(status, 422);
    assert!(why.to_string().contains("changed since you opened it"), "{why}");

    let user = json!({ "scope": "user", "id": "kid@x", "limit": { "max_age": 7, "hide_unrated": true }, "version": 1 });
    let (_, got) = s.call("POST", ADMIN, Some(user)).await;
    assert_eq!(got["limits"]["users"]["kid@x"]["hide_unrated"], true);
    assert_eq!(got["version"], 2);

    let clear = json!({ "scope": "group", "id": "family", "limit": null, "version": 2 });
    let (_, got) = s.call("POST", ADMIN, Some(clear)).await;
    assert_eq!(got["limits"]["groups"], json!({}));
    let (_, shown) = s.call("GET", ADMIN, None).await;
    assert_eq!((shown["version"].clone(), shown["limits"]["users"]["kid@x"]["max_age"].clone()), (json!(3), json!(7)));
}

#[tokio::test]
async fn a_change_that_isnt_one_is_refused() {
    let s = stack().await;
    for bad in [
        None,
        Some(json!({ "scope": "group", "id": "family" })),
        Some(json!({ "scope": "everyone", "id": "x", "limit": null, "version": 0 })),
    ] {
        assert_eq!(s.call("POST", ADMIN, bad.clone()).await.0, 422, "{bad:?}");
    }
    // A store that can't keep it says so.
    s.store.fail_store_writes(Some("full"));
    let set = json!({ "scope": "group", "id": "family", "limit": { "max_age": 12 }, "version": 0 });
    assert_eq!(s.call("POST", ADMIN, Some(set)).await.0, 502);
    s.store.fail_store_writes(None);
    assert_eq!(s.call("GET", ADMIN, None).await.1["version"], 0);
}
