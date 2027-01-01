//! The CLI's own login: the device flow against a fake identity provider,
//! the ID token sent as a bearer, refreshed when it lapses, and forgotten.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::get,
};
use base64::Engine as _;
use clap::Parser;
use palantarr_cli::{Cli, login, run};
use palantarr_device_login::{
    Login, fresh,
    testing::{Provider, jwt},
};
use serde_json::{Value, json};

async fn spawn(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// A server behind a login proxy that takes bearer tokens.
async fn server() -> String {
    spawn(Router::new().route(
        "/api/v1/me",
        get(|h: HeaderMap| async move {
            let Some(token) =
                h.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "))
            else {
                return (StatusCode::FOUND, [("location", "/oauth2/start")]).into_response();
            };
            let claims = token.split('.').nth(1).unwrap();
            let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(claims).unwrap();
            let email = serde_json::from_slice::<Value>(&raw).unwrap()["email"].as_str().unwrap().to_owned();
            Json(json!({ "id": email, "name": "Ada", "signed_in": true })).into_response()
        }),
    ))
    .await
}

#[tokio::test]
async fn sign_in_by_the_device_flow_then_use_refresh_and_forget_it() {
    let tmp = palantarr_sdk::testing::TempDir::new("cli-login");
    let dir = tmp.path();
    let logins = dir.join("cli-logins.json");
    let idp = Provider::start("palantarr-cli").await;
    let srv = server().await;
    let cli = |args: &[&str]| {
        let mut argv = vec!["palantarr", "--server", srv.as_str(), "--logins", logins.to_str().unwrap()];
        argv.extend_from_slice(args);
        Cli::try_parse_from(argv).unwrap()
    };

    // Not signed in: the proxy wants a login.
    let err = run(&cli(&["me"])).await.unwrap_err();
    assert!(err.contains("palantarr login"), "{err}");

    // The device flow: pending once, then signed in.
    let out = run(&cli(&["login", "--issuer", &idp.issuer])).await.unwrap();
    assert!(out.starts_with("Signed in to"), "{out}");
    assert_eq!(idp.polls(), 2);
    assert!(run(&cli(&["me"])).await.unwrap().contains("ada@example.com"));

    // A lapsed token is refreshed, and the new one kept.
    let mut kept = login::kept(&logins, &srv).unwrap().unwrap();
    kept.id_token = jwt("ada@example.com", now() - 10);
    login::keep(&logins, &srv, kept).unwrap();
    assert!(run(&cli(&["me"])).await.unwrap().contains("ada@example.com"));
    let refreshed = login::kept(&logins, &srv).unwrap().unwrap();
    assert!(fresh(&refreshed.id_token));
    assert_eq!(refreshed.refresh_token.as_deref(), Some("r2"));

    // Lapsed with nothing to refresh it: sign in again.
    login::keep(&logins, &srv, Login { id_token: jwt("a", now() - 10), refresh_token: None, ..refreshed }).unwrap();
    assert!(run(&cli(&["me"])).await.unwrap_err().contains("lapsed"));

    // Forgotten.
    assert!(run(&cli(&["logout"])).await.unwrap().starts_with("Signed out"));
    assert!(run(&cli(&["logout"])).await.unwrap().starts_with("No login kept"));
    assert!(run(&cli(&["me"])).await.is_err());

    let _ = std::fs::remove_dir_all(dir);
}
