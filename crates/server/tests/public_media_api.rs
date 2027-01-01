//! Tests for the versioned public media API (`/api/media/v1`):
//! - OpenAPI 3.1.0 specification served at `/api/media/v1/openapi.json`
//! - Read-only merged media views, search, calendar, and asset listings
//! - Admin/operational endpoints strictly absent (404)
//! - Authentication and custom frontend scope locks enforced identically to `/api/v1`

#![allow(clippy::unwrap_used)]

mod common;

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    AssetRole, AssetsResponse, CalendarEntry, CalendarQuery, Item, LibraryQuery, Manifest, MediaAsset, MediaType,
    OfferedCapability, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use palantarr_server::{api, auth, registry::Registry};
use serde_json::{Value, json};

struct SampleMedia;

#[async_trait]
impl Plugin for SampleMedia {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "sample".into(),
            name: "Sample".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::CALENDAR),
                OfferedCapability::new(service::ASSETS),
            ],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item {
            id: "b1".into(),
            media_type: "book".into(),
            title: "Dune".into(),
            available: true,
            ..Default::default()
        }])
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if q.q.eq_ignore_ascii_case("dune") {
            Ok(vec![SearchResult {
                item: Item {
                    id: "b1".into(),
                    media_type: "book".into(),
                    title: "Dune".into(),
                    available: true,
                    ..Default::default()
                },
                in_library: true,
            }])
        } else {
            Ok(vec![])
        }
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![CalendarEntry {
            id: "c1".into(),
            media_type: "book".into(),
            title: "Dune Messiah".into(),
            subtitle: None,
            label: "Release".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap(),
            all_day: true,
            image: None,
            link: None,
            available: false,
            content_rating: None,
            external_ids: Default::default(),
        }])
    }

    async fn assets(&self, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        if media_type == "book" && item_id == "b1" {
            Ok(AssetsResponse {
                assets: vec![MediaAsset {
                    size_bytes: Some(1024),
                    ..MediaAsset::new("epub-1", AssetRole::Primary, "dune.epub", "application/epub+zip")
                }],
            })
        } else {
            Err(PluginError::upstream("no such item"))
        }
    }
}

#[tokio::test]
async fn openapi_spec_is_served_and_excludes_admin_paths() {
    let srv = common::Server::start(None, false).await;
    let client = reqwest::Client::new();

    let resp = client.get(format!("{}/api/media/v1/openapi.json", srv.ui)).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let ct = resp.headers().get("content-type").unwrap().to_str().unwrap().to_owned();
    assert!(ct.starts_with("application/openapi+json"), "unexpected content-type: {ct}");

    let doc: Value = resp.json().await.unwrap();
    assert_eq!(doc["openapi"], "3.1.0");
    let paths = doc["paths"].as_object().unwrap();
    for expected in [
        "/api/media/v1/openapi.json",
        "/api/media/v1/media-types",
        "/api/media/v1/library/summary",
        "/api/media/v1/library/page",
        "/api/media/v1/search",
        "/api/media/v1/calendar",
        "/api/media/v1/events",
    ] {
        assert!(paths.contains_key(expected), "missing path in openapi: {expected}");
    }
    for path in paths.keys() {
        assert!(path.starts_with("/api/media/v1/"), "unexpected non-media path: {path}");
    }
    assert!(!paths.contains_key("/api/media/v1/library"), "the library is paged only");
}

#[tokio::test]
async fn public_media_endpoints_work_and_admin_routes_are_not_mounted() {
    let srv = common::Server::start(None, false).await;
    srv.register(SampleMedia, None).await;
    let client = reqwest::Client::new();

    let types: Value =
        client.get(format!("{}/api/media/v1/media-types", srv.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(types.as_array().unwrap().len(), 1);
    assert_eq!(types[0]["id"], "book");

    // The library is paged only: no unpaged read of it all.
    let whole = client.get(format!("{}/api/media/v1/library", srv.ui)).send().await.unwrap();
    assert_eq!(whole.status(), 404);
    let unpaged = client.get(format!("{}/api/v1/library", srv.ui)).send().await.unwrap();
    assert_eq!(unpaged.status(), 404);

    let summary: Value =
        client.get(format!("{}/api/media/v1/library/summary", srv.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(summary["counts"][0]["media_type"], "book");
    assert_eq!(summary["counts"][0]["total"], 1);

    let page: Value =
        client.get(format!("{}/api/media/v1/library/page?q=dune", srv.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["rows"][0]["title"], "Dune");

    let search: Value =
        client.get(format!("{}/api/media/v1/search?q=dune", srv.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(search["results"].as_array().unwrap().len(), 1);

    let cal: Value = client
        .get(format!("{}/api/media/v1/calendar?from=2026-12-01&to=2026-12-31", srv.ui))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cal["entries"].as_array().unwrap().len(), 1);
    assert_eq!(cal["entries"][0]["title"], "Dune Messiah");

    let assets: Value = client
        .get(format!("{}/api/media/v1/downloads/sample/book/b1/assets", srv.ui))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(assets["assets"][0]["filename"], "dune.epub");

    for admin_path in [
        "/api/media/v1/users",
        "/api/media/v1/plugins",
        "/api/media/v1/host",
        "/api/media/v1/broker/grants",
        "/api/media/v1/settings",
        "/api/media/v1/doctor",
        "/api/media/v1/branding",
        "/api/media/v1/jobs",
    ] {
        let resp = client.get(format!("{}{admin_path}", srv.ui)).send().await.unwrap();
        assert_eq!(resp.status(), 404, "admin route must not exist on public media API: {admin_path}");
    }
}

#[tokio::test]
async fn public_media_api_enforces_auth_and_frontend_lock() {
    let secret = "test-login-secret";
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(secret)
        .with_admins(["admin@example.com".into()]);
    let srv = common::Server::serve(state).await;
    srv.register(SampleMedia, None).await;
    let client = reqwest::Client::new();

    // Unauthenticated call to media endpoint is rejected.
    let unauth = client.get(format!("{}/api/media/v1/library/page", srv.ui)).send().await.unwrap();
    assert_eq!(unauth.status(), 401);

    // Admin creates a custom frontend with no library views and locks `users` into it.
    let create = client
        .post(format!("{}/api/v1/frontends", srv.ui))
        .header(auth::EMAIL_HEADER, "admin@example.com")
        .header(auth::LOGIN_HEADER, secret)
        .json(&json!({
            "slug": "minimal",
            "name": "Minimal",
            "enabled": true,
            "allowed_groups": ["user"],
            "views": [],
            "widgets": [],
            "allow_search": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create.status(), 201);

    let lock = client
        .put(format!("{}/api/v1/frontends/locks", srv.ui))
        .header(auth::EMAIL_HEADER, "admin@example.com")
        .header(auth::LOGIN_HEADER, secret)
        .json(&json!({ "locks": [{ "group": "user", "frontend_slug": "minimal" }] }))
        .send()
        .await
        .unwrap();
    assert_eq!(lock.status(), 200);

    // Locked-in regular user cannot bypass frontend scope via `/api/media/v1/library/page`.
    let blocked = client
        .get(format!("{}/api/media/v1/library/page", srv.ui))
        .header(auth::EMAIL_HEADER, "alice@example.com")
        .header(auth::LOGIN_HEADER, secret)
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 403);

    // Admin can still read `/api/media/v1/library/page`.
    let allowed = client
        .get(format!("{}/api/media/v1/library/page", srv.ui))
        .header(auth::EMAIL_HEADER, "admin@example.com")
        .header(auth::LOGIN_HEADER, secret)
        .send()
        .await
        .unwrap();
    assert_eq!(allowed.status(), 200);
}
