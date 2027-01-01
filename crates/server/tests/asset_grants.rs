//! Tests for short-lived single-asset viewer grant URLs:
//! - Minting enforces auth, `download_media`, and fail-closed `policy`
//! - Streaming via `/api/v1/asset-grants/{token}` works without cookies/auth headers,
//!   supports HTTP Range (206), and sets CORS + no-store headers for sandboxed frames.

#![allow(clippy::unwrap_used)]

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Manifest, MediaAsset, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery,
    plugin::AssetBytes,
    runtime::{Plugin, PluginError},
    service,
};
use palantarr_server::{api, auth, registry::Registry};
use serde_json::Value;

struct VideoAssets;

#[async_trait]
impl Plugin for VideoAssets {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "media".into(),
            name: "Media".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::ASSETS)],
            ..Default::default()
        }
    }

    async fn assets(&self, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        if media_type == "movie" && item_id == "m1" {
            Ok(AssetsResponse {
                assets: vec![
                    MediaAsset {
                        size_bytes: Some(10),
                        ..MediaAsset::new("v1", AssetRole::Primary, "clip.mp4", "video/mp4")
                    },
                    MediaAsset {
                        converts: Some("v1".into()),
                        ..MediaAsset::new("live:v1", AssetRole::Primary, "clip", "application/x-list")
                    },
                ],
            })
        } else if item_id == "m2" {
            // Its file's host is failing.
            Ok(AssetsResponse { assets: vec![MediaAsset::new("down", AssetRole::Primary, "extra.mp4", "video/mp4")] })
        } else if item_id == "unlisted" {
            Err(PluginError::Upstream("files.example returned HTTP 503".into()))
        } else {
            Err(PluginError::BadRequest("not found".into()))
        }
    }

    async fn asset(&self, asset_id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        if let Some(part) = asset_id.strip_prefix("live:v1/") {
            return Ok(AssetBytes::new("application/x-list", part.as_bytes().to_vec()));
        }
        if asset_id == "down" {
            return Err(PluginError::Upstream("files.example returned HTTP 503".into()));
        }
        if asset_id != "v1" {
            return Err(PluginError::BadRequest("not found".into()));
        }
        let data = b"0123456789";
        if range == Some("bytes=0-3") {
            Ok(AssetBytes {
                bytes: data[0..4].to_vec(),
                content_type: "video/mp4".into(),
                filename: Some("clip.mp4".into()),
                etag: None,
                total_size: Some(data.len() as u64),
                content_range: Some("bytes 0-3/10".into()),
            })
        } else {
            Ok(AssetBytes {
                bytes: data.to_vec(),
                content_type: "video/mp4".into(),
                filename: Some("clip.mp4".into()),
                etag: None,
                total_size: Some(data.len() as u64),
                content_range: None,
            })
        }
    }
}

struct DenyMoviePolicy;

#[async_trait]
impl Plugin for DenyMoviePolicy {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "deny-movie".into(),
            name: "Deny Movie".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        Ok(PolicyAnswer { allowed: vec![false; q.items.len()] })
    }
}

#[tokio::test]
async fn asset_grant_streams_with_range_without_auth_headers_and_enforces_mint_auth() {
    let secret = "grant-secret";
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(secret)
        .with_admins(["admin@example.com".into()]);
    let srv = common::Server::serve(state).await;
    srv.register(VideoAssets, None).await;
    let client = reqwest::Client::new();

    // Unauthenticated mint is rejected.
    let unauth = client.post(format!("{}/api/v1/downloads/media/movie/m1/grant/v1", srv.ui)).send().await.unwrap();
    assert_eq!(unauth.status(), 401);

    // Authenticated mint returns a short-lived grant URL.
    let minted = client
        .post(format!("{}/api/v1/downloads/media/movie/m1/grant/v1", srv.ui))
        .header(auth::EMAIL_HEADER, "admin@example.com")
        .header(auth::LOGIN_HEADER, secret)
        .send()
        .await
        .unwrap();
    assert_eq!(minted.status(), 200);
    let body: Value = minted.json().await.unwrap();
    let grant_url = body["url"].as_str().unwrap();
    assert!(grant_url.starts_with("/api/v1/asset-grants/"));
    assert!(body["expires_in"].as_u64().unwrap() >= 60);

    // CORS preflight for Range requests from sandboxed viewer frames succeeds.
    let preflight = client
        .request(reqwest::Method::OPTIONS, format!("{}{grant_url}", srv.ui))
        .header("origin", "null")
        .header("access-control-request-method", "GET")
        .header("access-control-request-headers", "range")
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), 204);
    assert_eq!(preflight.headers().get("access-control-allow-origin").unwrap(), "*");
    assert_eq!(preflight.headers().get("access-control-allow-headers").unwrap(), "Range");

    // Streaming via grant URL succeeds WITHOUT any auth headers and honors Range.
    let range_resp = client.get(format!("{}{grant_url}", srv.ui)).header("range", "bytes=0-3").send().await.unwrap();
    assert_eq!(range_resp.status(), 206);
    assert_eq!(range_resp.headers().get("access-control-allow-origin").unwrap(), "*");
    assert_eq!(range_resp.headers().get("cache-control").unwrap(), "private, no-store");
    assert_eq!(range_resp.headers().get("content-range").unwrap(), "bytes 0-3/10");
    // Opened at its grant URL, a file (an HTML page, an SVG) can't script the
    // app's origin: it's sandboxed, whatever its type.
    assert_eq!(range_resp.headers().get("content-security-policy").unwrap(), "sandbox; default-src 'none'");
    assert_eq!(range_resp.bytes().await.unwrap().as_ref(), b"0123");

    // Unknown token returns 404.
    let missing = client.get(format!("{}/api/v1/asset-grants/not-a-real-token", srv.ui)).send().await.unwrap();
    assert_eq!(missing.status(), 404);
}

#[tokio::test]
async fn a_file_its_plugin_couldnt_fetch_says_why_to_whoever_asked_and_in_the_log() {
    let logged = common::Logged::here();
    let srv = common::Server::start(None, false).await;
    srv.register(VideoAssets, None).await;
    let why = "media: HTTP 502 Bad Gateway: upstream: files.example returned HTTP 503";
    let grant = granted(&srv, "m2", "down").await;
    let files = format!("{}/api/v1/downloads/media/movie", srv.ui);
    let asked = [(grant, "asset-grants"), (format!("{files}/unlisted/assets"), "/assets")];
    for (url, route) in asked {
        let answer = reqwest::get(&url).await.unwrap();
        assert_eq!(answer.status(), 502, "{url}");
        assert_eq!(answer.json::<Value>().await.unwrap()["error"], why, "{url}");
        let logs = logged.text();
        assert!(logs.lines().any(|l| l.contains(route) && l.contains(why)), "{url}: {logs}");
    }
}

/// The grant's URL for the film `item`'s `asset`.
async fn granted(srv: &common::Server, item: &str, asset: &str) -> String {
    let url = format!("{}/api/v1/downloads/media/movie/{item}/grant/{asset}", srv.ui);
    let minted: Value = reqwest::Client::new().post(url).send().await.unwrap().json().await.unwrap();
    format!("{}{}", srv.ui, minted["url"].as_str().unwrap())
}

#[tokio::test]
async fn a_converted_file_is_played_by_its_parts_and_a_file_has_none() {
    let srv = common::Server::start(None, false).await;
    srv.register(VideoAssets, None).await;

    let live = granted(&srv, "m1", "live:v1").await;
    let part = reqwest::get(format!("{live}/s1/0.ts")).await.unwrap();
    assert_eq!(part.status(), 200);
    assert_eq!(part.headers().get("access-control-allow-origin").unwrap(), "*");
    assert_eq!(part.text().await.unwrap(), "s1/0.ts", "the plugin is asked for that part of it");

    // What's under a file's id may be another file's id: not granted.
    let file = granted(&srv, "m1", "v1").await;
    assert_eq!(reqwest::get(&file).await.unwrap().status(), 200);
    assert_eq!(reqwest::get(format!("{file}/s1/0.ts")).await.unwrap().status(), 404);
}

#[tokio::test]
async fn a_converted_file_is_only_to_play() {
    let srv = common::Server::start(None, false).await;
    srv.register(VideoAssets, None).await;
    let item = format!("{}/api/v1/downloads/media/movie/m1", srv.ui);
    let ids = |v: Value| -> Vec<String> {
        v["assets"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap().to_owned()).collect()
    };
    let listed = async |what: &str| ids(reqwest::get(format!("{item}/{what}")).await.unwrap().json().await.unwrap());
    assert_eq!(listed("assets").await, ["v1", "live:v1"]);
    assert_eq!(listed("keep").await, ["v1"]);
    for way in ["file", "keep"] {
        assert_eq!(reqwest::get(format!("{item}/{way}/live:v1")).await.unwrap().status(), 409, "{way}");
    }
    let zip = reqwest::get(format!("{item}/bundle")).await.unwrap().bytes().await.unwrap();
    let names = |what: &[u8]| zip.windows(what.len()).any(|w| w == what);
    assert!(names(b"clip.mp4") && !names(b"application/x-list"), "the file alone is in the zip");
    assert_eq!(zip.windows(4).filter(|w| *w == [0x50, 0x4b, 1, 2]).count(), 1);
}

#[tokio::test]
async fn asset_grant_mint_refuses_policy_denied_item() {
    let srv = common::Server::start(None, false).await;
    srv.register(VideoAssets, None).await;
    srv.register(DenyMoviePolicy, None).await;
    let client = reqwest::Client::new();

    let resp = client.post(format!("{}/api/v1/downloads/media/movie/m1/grant/v1", srv.ui)).send().await.unwrap();
    assert_eq!(resp.status(), 403);
}
