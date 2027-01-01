//! Home's tiles from the built-in library and calendar plugins, through a
//! real server: a size per media type (a `stats` fill), and the week ahead.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use chrono::{Days, Utc};
use palantarr_plugin_calendar::Calendar;
use palantarr_plugin_library::Library;
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Item, LibraryQuery, Manifest, MediaType, OfferedCapability,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

/// Two things, one widget, and a thing out in three days and another in a
/// fortnight.
struct Shop;

fn item(id: &str, media_type: &str) -> Item {
    Item {
        content_rating: None,
        id: id.into(),
        media_type: media_type.into(),
        title: id.into(),
        subtitle: None,
        overview: None,
        image: None,
        link: None,
        available: true,
        fields: Default::default(),
        ..Default::default()
    }
}

fn entry(id: &str, days: u64) -> CalendarEntry {
    let at = (Utc::now().date_naive() + Days::new(days)).and_hms_opt(0, 0, 0).unwrap().and_utc();
    CalendarEntry {
        content_rating: None,
        id: id.into(),
        media_type: "thing".into(),
        title: format!("Thing {id}"),
        subtitle: None,
        label: "Out".into(),
        at,
        all_day: true,
        available: false,
        image: None,
        link: None,
        ..Default::default()
    }
}

#[async_trait]
impl Plugin for Shop {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shop".into(),
            name: "Shop".into(),
            version: "0".into(),
            media_types: vec![
                MediaType::new("thing", "Things").icon("data:image/svg+xml,t"),
                MediaType::new("widget", "Widgets"),
            ],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::CALENDAR)],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![item("1", "thing"), item("2", "thing"), item("9", "widget")])
    }
    async fn calendar(&self, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok([entry("soon", 3), entry("later", 14)]
            .into_iter()
            .filter(|e| e.at.date_naive() >= q.start && e.at.date_naive() <= q.end)
            .collect())
    }
}

async fn fill(base: &str, path: &str) -> Value {
    reqwest::get(format!("{base}/api/v1/fills/{path}")).await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn home_gets_library_sizes_and_the_week_ahead_from_plugins() {
    let s = {
        let s = palantarr_stack_tests::Server::start(None, false).await;
        s.run(Library).await;
        s.run(Calendar).await;
        s
    };
    assert!(s.register(Shop, None).await.status().is_success());
    eventually(
        || async {
            let c: Value = reqwest::get(format!("{}/api/v1/contributions", s.ui)).await.unwrap().json().await.unwrap();
            c
        },
        |c| c["in_app"] == json!(["calendar", "library"]),
    )
    .await;

    let sizes = fill(&s.ui, "library/sizes").await;
    assert_eq!(sizes["kind"], "stats", "{sizes}");
    assert_eq!(
        sizes["items"],
        json!([
            {"label": "Things", "value": "2", "link": "#view?plugin=library&id=library&type=thing", "icon": "data:image/svg+xml,t"},
            {"label": "Widgets", "value": "1", "link": "#view?plugin=library&id=library&type=widget"},
        ])
    );

    let week = fill(&s.ui, "calendar/week").await;
    assert_eq!(week["kind"], "list", "{week}");
    let items = week["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Thing soon");
    let day = (Utc::now().date_naive() + Days::new(3)).to_string();
    assert_eq!(items[0]["link"], format!("#view?plugin=calendar&id=calendar&date={day}&open=shop:soon"));
    assert_eq!(items[0]["subtitle"], "Out");
    assert!(items[0]["at"].as_str().is_some());
}
