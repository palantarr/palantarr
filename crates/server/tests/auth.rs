//! Who the server thinks is asking, from the login proxy's headers.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use serde_json::Value;

async fn server(require_auth: bool) -> String {
    common::Server::start(None, require_auth).await.ui
}

async fn me(base: &str, headers: &[(&str, &str)]) -> (u16, Option<Value>) {
    let mut req = reqwest::Client::new().get(format!("{base}/api/v1/me"));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let r = req.send().await.unwrap();
    let status = r.status().as_u16();
    (status, r.json().await.ok())
}

#[tokio::test]
async fn without_auth_everyone_is_default() {
    let base = server(false).await;
    let (status, body) = me(&base, &[]).await;
    assert_eq!(status, 200);
    let body = body.unwrap();
    assert_eq!(body["id"], "default");
    assert_eq!(body["signed_in"], false);
}

#[tokio::test]
async fn proxy_headers_name_the_user() {
    let base = server(true).await;
    let (_, body) =
        me(&base, &[("X-Auth-Request-Email", "ada@example.com"), ("X-Auth-Request-Preferred-Username", "ada")]).await;
    let body = body.unwrap();
    assert_eq!(body["id"], "ada@example.com");
    assert_eq!(body["name"], "ada");
    assert_eq!(body["signed_in"], true);

    // No username (the user header is the provider's subject id, not a name):
    // the email's local part.
    let (_, body) = me(&base, &[("X-Auth-Request-Email", "bo@example.com"), ("X-Auth-Request-User", "CiQ3ZjE0")]).await;
    assert_eq!(body.unwrap()["name"], "bo");
}

/// The login's picture of them (the provider's `picture` claim), an https
/// URL only: anything else (plain http, a script, a data URL) is dropped.
#[tokio::test]
async fn the_logins_picture_reaches_me_when_it_is_https() {
    let base = server(true).await;
    let ada = ("X-Auth-Request-Email", "ada@example.com");
    let url = "https://pictures.example/ada.jpg?sz=96";
    let (_, body) = me(&base, &[ada, ("X-Auth-Request-Picture", url)]).await;
    assert_eq!(body.unwrap()["picture"], url);

    for dropped in
        ["http://pictures.example/ada.jpg", "javascript:alert(1)", "data:image/png;base64,AAAA", "https://", ""]
    {
        let (status, body) = me(&base, &[ada, ("X-Auth-Request-Picture", dropped)]).await;
        assert_eq!(status, 200, "{dropped:?}");
        assert!(body.unwrap().get("picture").is_none(), "{dropped:?} passed");
    }
    let (_, body) = me(&base, &[ada]).await;
    assert!(body.unwrap().get("picture").is_none(), "none sent");
}

/// Without a login nothing vouches for the header: no picture either.
#[tokio::test]
async fn without_auth_a_claimed_picture_is_ignored() {
    let base = server(false).await;
    let (_, body) = me(&base, &[("X-Auth-Request-Picture", "https://pictures.example/ada.jpg")]).await;
    assert!(body.unwrap().get("picture").is_none());
}

#[tokio::test]
async fn with_auth_required_anonymous_is_refused() {
    let base = server(true).await;
    assert_eq!(me(&base, &[]).await.0, 401);
    let calendar = reqwest::get(format!("{base}/api/v1/calendar")).await.unwrap();
    assert_eq!(calendar.status(), 401);
}

/// Behind a login, the proxy shows its secret with every user it passes
/// on: anything else reaching the port can't claim to be anyone.
#[tokio::test]
async fn login_headers_count_only_with_the_login_proxys_secret() {
    use palantarr_server::{api::AppState, registry::Registry};
    let secret = "the-login-proxys-own-secret";
    let state = AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(secret);
    let base = common::Server::serve(state).await.ui;
    let ada = ("X-Auth-Request-Email", "ada@example.com");

    assert_eq!(me(&base, &[ada]).await.0, 401, "without it");
    assert_eq!(me(&base, &[ada, ("X-Palantarr-Login", "a-guess")]).await.0, 401, "with another");
    assert_eq!(me(&base, &[ada, ("X-Palantarr-Login", &secret[..10])]).await.0, 401, "with part of it");
    let (status, body) = me(&base, &[ada, ("X-Palantarr-Login", secret)]).await;
    assert_eq!(status, 200);
    assert_eq!(body.unwrap()["id"], "ada@example.com");
    assert_eq!(me(&base, &[("X-Palantarr-Login", secret)]).await.0, 401, "and it names no one itself");
}

/// Behind a login with no secret set (startup refuses one), nothing
/// vouches for the headers: they name no one.
#[tokio::test]
async fn behind_a_login_without_a_secret_no_one_is_named() {
    use palantarr_server::{api::AppState, registry::Registry};
    let state = AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true);
    let base = common::Server::serve(state).await.ui;
    let ada = ("X-Auth-Request-Email", "ada@example.com");
    assert_eq!(me(&base, &[ada]).await.0, 401);
    assert_eq!(me(&base, &[ada, ("X-Palantarr-Login", common::LOGIN_SECRET)]).await.0, 401);
}

#[tokio::test]
async fn without_auth_a_claimed_user_is_still_default() {
    // Nothing checked who sent these headers: any page the browser opens
    // could send them, and act as anyone, an admin included.
    let base = server(false).await;
    let (status, body) = me(&base, &[("X-Auth-Request-Email", "admin@example.com")]).await;
    assert_eq!(status, 200);
    let body = body.unwrap();
    assert_eq!(body["id"], "default");
    assert_eq!(body["signed_in"], false);
}

#[tokio::test]
async fn only_the_desktop_apps_origins_may_call_across_origins() {
    let base = common::spawn(
        palantarr_server::api::router(palantarr_server::api::AppState::new(
            palantarr_server::registry::Registry::new(),
            palantarr_store::Store::in_memory().await.unwrap(),
            None,
            false,
        ))
        .layer(palantarr_server::api::cors()),
    )
    .await;
    let allowed = |origin: &'static str| {
        let base = base.clone();
        async move {
            let r = reqwest::Client::new()
                .request(reqwest::Method::OPTIONS, format!("{base}/api/v1/me"))
                .header("Origin", origin)
                .header("Access-Control-Request-Method", "GET")
                .send()
                .await
                .unwrap();
            r.headers().get("access-control-allow-origin").map(|v| v.to_str().unwrap().to_owned())
        }
    };
    assert_eq!(allowed("tauri://localhost").await.as_deref(), Some("tauri://localhost"));
    assert_eq!(allowed("https://tauri.localhost").await.as_deref(), Some("https://tauri.localhost"));
    // Any page on loopback port 80 can be at `http://tauri.localhost`.
    assert_eq!(allowed("http://tauri.localhost").await, None);
    assert_eq!(allowed("https://evil.example").await, None);
    assert_eq!(allowed("http://localhost:3000").await, None);
}

/// A framed viewer's origin is `null`, and a file grant is its own
/// permission: the one path any origin may ask, part by part.
#[tokio::test]
async fn a_framed_viewer_may_ask_for_part_of_a_granted_file() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        false,
    );
    let app = palantarr_server::api::router(state).layer(palantarr_server::api::cors());
    let base = common::spawn(app).await;
    let asked = |path: &'static str| {
        let ask = reqwest::Client::new()
            .request(reqwest::Method::OPTIONS, format!("{base}{path}"))
            .header("Origin", "null")
            .header("Access-Control-Request-Method", "GET")
            .header("Access-Control-Request-Headers", "range");
        async move { ask.send().await.unwrap().headers().get("access-control-allow-origin").cloned() }
    };
    assert_eq!(asked("/api/v1/asset-grants/a-token").await.unwrap(), "null");
    assert_eq!(asked("/api/v1/me").await, None);
    assert_eq!(asked("/api/v1/asset-grants-of-mine").await, None);
}
