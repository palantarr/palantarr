use std::{collections::BTreeMap, sync::Arc};

use palantarr_plugin_custom_css::{CssConfig, CustomCss};
use palantarr_sdk::{AppRequest, GRANT_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER, http};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[tokio::test]
async fn config_route_and_allow_user_css_gating() {
    let plugin = CustomCss;
    let cfg =
        CssConfig { admin_css: ":root { --accent-primary: #38bdf8; }".into(), allow_user_css: true, max_bytes: 4096 };
    let res = plugin
        .app_with(&cfg, AppRequest { method: "GET".into(), path: "config".into(), query: BTreeMap::new(), body: None })
        .await
        .unwrap();
    assert_eq!(res["admin_css"], ":root { --accent-primary: #38bdf8; }");
    assert_eq!(res["allow_user_css"], true);
    assert_eq!(res["max_bytes"], 4096);
}

#[tokio::test]
async fn a_users_css_is_kept_read_back_and_reset() {
    let server = palantarr_sdk::testing::FakeServer::start().await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let base = format!("{}/v1/app", bound.url);
    let served = bound.serve(CustomCss, server.url(), None);
    served.host.register().await.unwrap();
    let client = http::Client::new();
    let as_alice = |r: http::RequestBuilder| {
        r.header(palantarr_sdk::KEY_HEADER, "fake-key")
            .header(USER_HEADER, "alice")
            .header(USER_PERMISSIONS_HEADER, "own_settings")
            .header(GRANT_HEADER, "g")
    };
    let mine = || async {
        let r = as_alice(client.get(format!("{base}/mine"))).send().await.unwrap();
        assert_eq!(r.status(), 200);
        r.json::<Value>().unwrap()["css"].clone()
    };
    let save = |body: Option<Value>| {
        let mut r = as_alice(client.post(format!("{base}/mine")));
        if let Some(b) = body {
            r = r.json(&b).unwrap();
        }
        async move { r.send().await.unwrap() }
    };

    assert_eq!(mine().await, "");
    let saved = save(Some(json!({ "css": "a { color: red; }" }))).await;
    assert_eq!(saved.status(), 200);
    assert_eq!(saved.json::<Value>().unwrap(), json!({ "ok": true, "css": "a { color: red; }", "bytes": 17 }));
    assert_eq!(mine().await, "a { color: red; }");

    // Nothing to keep, or not CSS: refused, and what was kept stays.
    assert_eq!(save(None).await.status(), 422);
    assert_eq!(save(Some(json!({ "style": "a {}" }))).await.status(), 422);
    assert_eq!(mine().await, "a { color: red; }");

    // A store that can't keep it, or be read, says so: shown as none, the
    // next save would lose what's kept. Pages go on without it.
    server.fail_store(Some("down"));
    assert_eq!(save(Some(json!({ "css": "b {}" }))).await.status(), 502);
    assert_eq!(as_alice(client.get(format!("{base}/mine"))).send().await.unwrap().status(), 502);
    assert_eq!(as_alice(client.get(format!("{base}/effective.css"))).send().await.unwrap().status(), 200);
    server.fail_store(None);

    // A reset the store can't make says so, and what was kept stays.
    assert_eq!(save(Some(json!({ "css": "a { color: red; }" }))).await.status(), 200);
    let reset = || as_alice(client.post(format!("{base}/mine/reset"))).send();
    server.fail_store(Some("down"));
    assert_eq!(reset().await.unwrap().status(), 502);
    server.fail_store(None);
    assert_eq!(mine().await, "a { color: red; }");

    assert_eq!(reset().await.unwrap().status(), 200);
    assert_eq!(mine().await, "");

    let nowhere = as_alice(client.get(format!("{base}/theirs"))).send().await.unwrap();
    assert_eq!(nowhere.status(), 422);
}

#[tokio::test]
async fn one_users_css_is_in_no_answer_of_anothers() {
    let server = palantarr_sdk::testing::FakeServer::start().await;
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let base = format!("{}/v1/app", bound.url);
    let served = bound.serve(CustomCss, server.url(), None);
    served.host.register().await.unwrap();
    let client = http::Client::new();
    // The fake server takes a grant to be its user's id.
    let as_user = |user: &str, r: http::RequestBuilder| {
        r.header(palantarr_sdk::KEY_HEADER, "fake-key")
            .header(USER_HEADER, user)
            .header(USER_PERMISSIONS_HEADER, "own_settings")
            .header(GRANT_HEADER, user)
            .send()
    };
    let save = |css: &str| client.post(format!("{base}/mine")).json(&json!({ "css": css })).unwrap();
    assert_eq!(as_user("alice", save("a { color: red; }")).await.unwrap().status(), 200);
    assert_eq!(as_user("bo", save("b { color: blue; }")).await.unwrap().status(), 200);
    assert_eq!(as_user("bo", client.post(format!("{base}/mine/reset"))).await.unwrap().status(), 200);
    for (user, css) in [("alice", "a { color: red; }"), ("bo", "")] {
        for path in ["mine", "effective.css"] {
            let got = as_user(user, client.get(format!("{base}/{path}"))).await.unwrap();
            assert_eq!(got.json::<Value>().unwrap()["css"], css, "{user}'s {path}");
        }
    }
}

#[tokio::test]
async fn router_serves_stylesheet_and_enforces_rbac_and_validation() {
    let router = palantarr_sdk::runtime::router(Arc::new(CustomCss));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = http::Client::new();
    let base = format!("http://{addr}");

    // 1. Serves theme.css with text/css content type.
    let css_resp = client.get(format!("{base}/v1/ui/theme.css")).send().await.unwrap();
    assert_eq!(css_resp.status(), 200);
    assert!(css_resp.header("content-type").unwrap_or("").starts_with("text/css"));
    assert!(css_resp.text().contains("--custom-css-active"));

    // 2. Serves custom-css.js module and README.md docs.
    let js_resp = client.get(format!("{base}/v1/ui/custom-css.js")).send().await.unwrap();
    assert_eq!(js_resp.status(), 200);
    let doc_resp = client.get(format!("{base}/v1/docs/README.md")).send().await.unwrap();
    assert_eq!(doc_resp.status(), 200);

    // 3. GET /v1/app/config works without authentication.
    let cfg_resp = client.get(format!("{base}/v1/app/config")).send().await.unwrap();
    assert_eq!(cfg_resp.status(), 200);
    let cfg_json: Value = cfg_resp.json().unwrap();
    assert_eq!(cfg_json["allow_user_css"], true);
    assert_eq!(cfg_json["max_bytes"], 32768);

    // 4. Unauthenticated GET /v1/app/mine is forbidden.
    let unauth = client.get(format!("{base}/v1/app/mine")).send().await.unwrap();
    assert_eq!(unauth.status(), 403);

    // 5. Caller without own_settings is forbidden.
    let no_perm = client
        .get(format!("{base}/v1/app/mine"))
        .header(USER_HEADER, "bob")
        .header(USER_PERMISSIONS_HEADER, "browse")
        .header(GRANT_HEADER, "test-grant")
        .send()
        .await
        .unwrap();
    assert_eq!(no_perm.status(), 403);

    // 6. Caller with own_settings can read mine and reset, and unsafe/oversized CSS is rejected (400).
    let mine = client
        .get(format!("{base}/v1/app/mine"))
        .header(USER_HEADER, "alice")
        .header(USER_PERMISSIONS_HEADER, "own_settings")
        .header(GRANT_HEADER, "test-grant")
        .send()
        .await
        .unwrap();
    assert_eq!(mine.status(), 200);

    let bad_css = client
        .post(format!("{base}/v1/app/mine"))
        .header(USER_HEADER, "alice")
        .header(USER_PERMISSIONS_HEADER, "own_settings")
        .header(GRANT_HEADER, "test-grant")
        .json(&json!({ "css": "body {} </style><script>alert(1)</script>" }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(bad_css.status(), 422);

    let too_big = client
        .post(format!("{base}/v1/app/mine"))
        .header(USER_HEADER, "alice")
        .header(USER_PERMISSIONS_HEADER, "own_settings")
        .header(GRANT_HEADER, "test-grant")
        .json(&json!({ "css": "a".repeat(40_000) }))
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(too_big.status(), 422);

    let reset = client
        .post(format!("{base}/v1/app/mine/reset"))
        .header(USER_HEADER, "alice")
        .header(USER_PERMISSIONS_HEADER, "own_settings")
        .header(GRANT_HEADER, "test-grant")
        .send()
        .await
        .unwrap();
    // No server's store behind it here: nothing reset, and it says so.
    assert_eq!(reset.status(), 502);
}
