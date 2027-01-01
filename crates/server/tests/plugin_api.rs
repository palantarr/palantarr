//! The plugin port: a plugin acting for the user it was called for, through
//! the SDK's `Host`, and nothing more. Forged login headers, a key without a
//! grant, or another plugin's grant get nowhere.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use axum::{Json, Router, routing::get};
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, GRANT_HEADER, Manifest, MediaType, OfferedCapability,
    runtime::{self, Host, Plugin, PluginError, caller},
    service,
};
use serde_json::{Value, json};

fn entry(id: &str, title: &str) -> CalendarEntry {
    CalendarEntry {
        content_rating: None,
        id: id.into(),
        media_type: "film".into(),
        title: title.into(),
        subtitle: None,
        label: "Out".into(),
        at: Utc.with_ymd_and_hms(2026, 12, 3, 0, 0, 0).unwrap(),
        all_day: true,
        available: false,
        image: None,
        link: None,
        ..Default::default()
    }
}

/// A provider: two films.
struct Films;

#[async_trait]
impl Plugin for Films {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "films".into(),
            name: "Films".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("film", "Films")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }
    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![entry("1", "A"), entry("2", "B")])
    }
}

/// A feature built on others: it reads the merged calendar for whoever it's
/// called for, and sums it up in one entry of its own.
#[derive(Default)]
struct Summary {
    host: OnceLock<Host>,
}

#[async_trait]
impl Plugin for Summary {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "summary".into(),
            name: "Summary".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("film", "Films")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }
    async fn calendar(&self, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let who = caller().expect("the server says who it's calling for");
        let merged = self.host.get().expect("wired up").calendar(q, &["film"]).await?;
        // It never sees itself: the server leaves the asking plugin out.
        assert!(merged.entries.iter().all(|e| e.plugin != "summary"));
        Ok(vec![entry("s", &format!("{} entries for {}", merged.entries.len(), who.user))])
    }
}

#[tokio::test]
async fn a_feature_plugin_reads_the_merged_calendar_for_its_caller() {
    let s = common::Server::start(None, true).await;
    assert!(s.register(Films, None).await.status().is_success());
    // Registered through the SDK's own Host, as a real plugin is.
    let summary = Arc::new(Summary::default());
    let url = common::spawn(runtime::router(summary.clone())).await;
    let host = Host::new(&s.plugins, &url, None);
    host.register().await.unwrap();
    summary.host.set(host).ok().unwrap();

    let cal: Value = reqwest::Client::new()
        .get(format!("{}/api/v1/calendar?start=2026-12-01&end=2026-12-31", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let titles: Vec<&str> = cal["entries"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect();
    assert!(titles.contains(&"2 entries for ada@example.com"), "{cal}");
    assert_eq!(cal["failures"], json!([]));

    // Outside a call made for a user, there's no one to act for.
    let host = summary.host.get().unwrap();
    let q = CalendarQuery { start: Utc::now().date_naive(), end: Utc::now().date_naive() };
    assert!(matches!(host.calendar(q, &["film"]).await, Err(runtime::HostError::NoCaller)));
}

/// Reads the Doctor for whoever it's called for, through the SDK's `Host`.
#[derive(Default)]
struct Checkup {
    host: OnceLock<Host>,
}

#[async_trait]
impl Plugin for Checkup {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "checkup".into(),
            name: "Checkup".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("film", "Films")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }
    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let report = self.host.get().expect("wired up").doctor().await?;
        let ours = report.checks.iter().any(|c| c.id == "plugin:checkup" && c.ok);
        Ok(vec![entry("d", &format!("{} {} {ours}", report.health, report.checked_at.is_empty()))])
    }
}

#[tokio::test]
async fn a_plugin_reads_the_doctors_lines_as_its_report() {
    let s = common::Server::start(None, true).await;
    let checkup = Arc::new(Checkup::default());
    let url = common::spawn(runtime::router(checkup.clone())).await;
    let host = Host::new(&s.plugins, &url, None);
    host.register().await.unwrap();
    checkup.host.set(host).ok().unwrap();

    let cal: Value = reqwest::Client::new()
        .get(format!("{}/api/v1/calendar?start=2026-12-01&end=2026-12-31", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let title = cal["entries"][0]["title"].as_str().unwrap_or_else(|| panic!("{cal}"));
    let (health, rest) = title.split_once(' ').unwrap();
    assert!(["green", "amber", "red"].contains(&health), "{title}");
    assert_eq!(rest, "false true", "when it ran, and its own check, read: {title}");
}

#[tokio::test]
async fn the_plugin_port_trusts_keys_and_grants_only() {
    let s = common::Server::start(None, true).await;
    let seen = Arc::new(Mutex::new(vec![]));
    let mut keys = vec![];
    for id in ["one", "two"] {
        let url = common::spawn(common::grabber(id, &[], seen.clone())).await;
        let r: Value = s.register_url(&url, None).await.json().await.unwrap();
        keys.push(r["key"].as_str().unwrap().to_owned());
    }
    // Ada's calendar hands each plugin a grant for her.
    reqwest::Client::new()
        .get(format!("{}/api/v1/calendar", s.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap();
    let grants = seen.lock().unwrap().clone();
    assert_eq!(grants.len(), 2);

    let me = |key: Option<&str>, grant: Option<&str>| {
        let mut r = reqwest::Client::new()
            .get(format!("{}/api/v1/me", s.plugins))
            .header("X-Auth-Request-Email", "mallory@example.com");
        if let Some(k) = key {
            r = r.bearer_auth(k);
        }
        if let Some(g) = grant {
            r = r.header(GRANT_HEADER, g);
        }
        r.send()
    };
    // The login proxy's header means nothing here.
    assert_eq!(me(None, None).await.unwrap().status(), 401);
    // A key alone acts for no one.
    assert_eq!(me(Some(&keys[0]), None).await.unwrap().status(), 401);
    // One plugin's grant is no good to another.
    let (first, second) =
        (me(Some(&keys[0]), Some(&grants[0])).await.unwrap(), me(Some(&keys[1]), Some(&grants[0])).await.unwrap());
    // The grants arrive in either order: the key that holds grants[0] is whichever answered.
    let holder = if first.status() == 200 { &keys[0] } else { &keys[1] };
    let (ok, refused) = if first.status() == 200 { (first, second) } else { (second, first) };
    assert_eq!(refused.status(), 401);
    let acting: Value = ok.json().await.unwrap();
    assert_eq!(acting["id"], "ada@example.com");
    assert!(acting["via"] == "one" || acting["via"] == "two");
    // And the plugin port has none of the UI's own API.
    let again = me(Some(holder), Some(&grants[0])).await.unwrap();
    assert!(again.status().is_success());
    let r = reqwest::Client::new().get(format!("{}/api/v1/settings", s.plugins)).send().await.unwrap();
    assert_eq!(r.status(), 404);
}

#[tokio::test]
async fn a_plugin_reads_its_token_from_a_file_when_it_registers() {
    let s = common::Server::start(Some("k3y"), false).await;
    let token = palantarr_server::plugin_tokens::PluginTokens::new("k3y").token("summary");
    let url = common::spawn(runtime::router(Arc::new(Summary::default()))).await;
    let tmp = palantarr_sdk::testing::TempDir::new("plugin-token");
    let file = tmp.path().join("token");
    let host = Host::new(&s.plugins, &url, None).with_token_file(file.clone());

    // The server hasn't written it yet: refused, as without a token.
    assert!(host.register().await.is_err());
    std::fs::write(&file, format!("{token}\n")).unwrap();
    host.register().await.unwrap();
    let _ = std::fs::remove_file(&file);
}

#[tokio::test]
async fn a_plugin_acting_for_an_admin_reads_only_what_it_was_approved_for() {
    let s = common::Server::start(None, true).await;
    // A plugin whose dataset only an admin may read.
    let gated = Router::new()
        .route(
            "/v1/manifest",
            get(|| async {
                Json(json!({"id": "telemetry", "name": "telemetry", "version": "0", "api_version": "v1",
                            "media_types": [], "datasets": [{"id": "admin-metrics", "label": "Admin",
                            "fields": [], "needs": "manage_plugins"}]}))
            }),
        )
        .route("/v1/datasets/admin-metrics", get(|| async { Json(json!({"rows": [{"secret": 1}]})) }));
    s.register_url(&common::spawn(gated).await, None).await;
    let seen = Arc::new(Mutex::new(vec![]));
    let r: Value = s
        .register_url(&common::spawn(common::grabber("one", &[], seen.clone())).await, None)
        .await
        .json()
        .await
        .unwrap();
    let key = r["key"].as_str().unwrap().to_owned();
    // The first user is an admin; their calendar hands the plugin a grant for them.
    let admin = |path: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/{path}", s.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
    };
    assert_eq!(admin("datasets/telemetry/admin-metrics").await.unwrap().status(), 200);
    admin("calendar").await.unwrap();
    let grant = seen.lock().unwrap()[0].clone();

    let as_plugin = reqwest::Client::new()
        .get(format!("{}/api/v1/datasets/telemetry/admin-metrics", s.plugins))
        .bearer_auth(&key)
        .header(GRANT_HEADER, &grant)
        .send()
        .await
        .unwrap();
    assert_eq!(as_plugin.status(), 403, "it never declared, nor was approved for, manage_plugins");
}
