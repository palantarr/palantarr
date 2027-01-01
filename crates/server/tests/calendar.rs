//! A fake plugin registers with a real server, and the server's calendar
//! carries its entries.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{NaiveDate, TimeZone, Utc};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Manifest, MediaType, OfferedCapability,
    runtime::{self, Plugin, PluginError},
    service,
};
mod common;

use serde_json::Value;

struct Fake;

#[async_trait]
impl Plugin for Fake {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "fake".into(),
            name: "Fake".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }

    async fn calendar(&self, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let entry = |id: &str, day: u32| CalendarEntry {
            content_rating: None,
            id: id.into(),
            media_type: "movie".into(),
            title: format!("Film {id}"),
            subtitle: None,
            label: "Digital release".into(),
            at: Utc.with_ymd_and_hms(2026, 12, day, 0, 0, 0).unwrap(),
            all_day: true,
            available: false,
            image: None,
            link: None,
            ..Default::default()
        };
        assert_eq!(q.start, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        Ok(vec![entry("b", 20), entry("a", 5)])
    }
}

#[tokio::test]
async fn registered_plugin_feeds_the_calendar() {
    let s = common::Server::start(None, false).await;
    let plugin = common::spawn(runtime::router(Arc::new(Fake))).await;
    let http = reqwest::Client::new();

    let ok = s.register_url(&plugin, None).await;
    assert!(ok.status().is_success());
    // Its key, for the plugin API.
    let key: serde_json::Value = ok.json().await.unwrap();
    assert_eq!(key["key"].as_str().unwrap().len(), 64);
    // Registering is on the plugin port only.
    let ui =
        http.post(format!("{}/api/v1/plugins", s.ui)).json(&serde_json::json!({ "url": plugin })).send().await.unwrap();
    assert_eq!(ui.status(), 405);
    let server = s.ui;

    let types: Value = http.get(format!("{server}/api/v1/media-types")).send().await.unwrap().json().await.unwrap();
    assert_eq!(types[0]["id"], "movie");
    assert_eq!(types[0]["plugins"][0], "fake");

    let cal: Value = http
        .get(format!("{server}/api/v1/calendar?start=2026-12-01&end=2026-12-31"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let titles: Vec<_> = cal["entries"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Film a", "Film b"]);
    assert_eq!(cal["entries"][0]["plugin"], "fake");
    assert!(cal["failures"].as_array().unwrap().is_empty());
}

/// A calendar plugin of another media type, that never answers.
struct Elsewhere;

#[async_trait]
impl Plugin for Elsewhere {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "elsewhere".into(),
            name: "Elsewhere".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("song", "Songs")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Err(PluginError::Upstream("away".into()))
    }
}

#[tokio::test]
async fn a_media_types_calendar_asks_only_the_plugins_offering_it() {
    let s = common::Server::start(None, false).await;
    assert!(s.register(Fake, None).await.status().is_success());
    assert!(s.register(Elsewhere, None).await.status().is_success());

    let url = |q: &str| format!("{}/api/v1/calendar?start=2026-12-01&end=2026-12-31{q}", s.ui);
    let all: Value = reqwest::get(url("")).await.unwrap().json().await.unwrap();
    assert_eq!(all["failures"][0]["plugin"], "elsewhere", "{all}");

    let films: Value = reqwest::get(url("&media_types=movie")).await.unwrap().json().await.unwrap();
    assert_eq!(films["entries"].as_array().unwrap().len(), 2, "{films}");
    assert_eq!(films["failures"], serde_json::json!([]), "not asked: {films}");
}
