//! The built-in reports plugin through a real server: templates for
//! everyone, a report run over a plugin's library, and reports kept per
//! user (not for a guest).
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_plugin_reports::Reports;
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{
    Dataset, DatasetRows, Field, FieldKind, Item, LibraryQuery, Manifest, MediaType, OfferedCapability, PluginReport,
    runtime::{Plugin, PluginError},
    service,
};
use reqwest::Method;
use serde_json::{Value, json};

struct Shop;

fn item(id: &str, available: bool) -> Item {
    Item {
        content_rating: None,
        id: id.into(),
        media_type: "thing".into(),
        title: id.into(),
        subtitle: None,
        overview: None,
        image: None,
        link: None,
        available,
        fields: Default::default(),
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
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::LIBRARY)],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![item("1", true), item("2", true), item("3", false)])
    }
}

struct Ui(String);

impl Ui {
    async fn call(&self, method: Method, path: &str, user: &str, body: Option<Value>) -> (u16, Value) {
        let mut req = reqwest::Client::new()
            .request(method, format!("{}/api/v1/{path}", self.0))
            .header("X-Auth-Request-Email", user);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn reports_run_over_the_library_and_are_kept_per_user() {
    let s = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(Reports).await;
        s
    };
    assert!(s.register(Shop, None).await.status().is_success());
    let ui = Ui(s.ui.clone());
    for who in ["ada@example.com", "bo@example.com", "cy@example.com"] {
        assert_eq!(ui.call(Method::GET, "me", who, None).await.0, 200);
    }
    let guest = json!({"group": "guest"});
    assert_eq!(ui.call(Method::PUT, "users/cy@example.com", "ada@example.com", Some(guest)).await.0, 200);
    eventually(|| ui.call(Method::GET, "plugins/reports/app/reports", "ada@example.com", None), |r| r.0 == 200).await;

    // Everyone gets the templates; a template runs.
    let (_, list) = ui.call(Method::GET, "plugins/reports/app/reports", "bo@example.com", None).await;
    let template =
        list["templates"].as_array().unwrap().iter().find(|t| t["name"] == "In the library or wanted").unwrap().clone();
    assert_eq!(list["saved"], json!([]));
    let (status, ran) =
        ui.call(Method::POST, "plugins/reports/app/run", "cy@example.com", Some(json!({"spec": template}))).await;
    assert_eq!(status, 200, "{ran}");
    assert_eq!(
        ran["result"]["series"][0]["points"],
        json!([{"label": "yes", "value": 2.0}, {"label": "no", "value": 1.0}])
    );

    // A user keeps their own; a template's name is taken; a guest keeps none.
    let mine = json!({"spec": {"name": "Things", "render": "stat", "series": [{"source": "library"}]}});
    let (status, saved) = ui.call(Method::POST, "plugins/reports/app/save", "bo@example.com", Some(mine.clone())).await;
    assert_eq!(status, 200, "{saved}");
    let (_, list) = ui.call(Method::GET, "plugins/reports/app/reports", "bo@example.com", None).await;
    assert_eq!(list["saved"][0]["name"], "Things");
    let (_, theirs) = ui.call(Method::GET, "plugins/reports/app/reports", "ada@example.com", None).await;
    assert_eq!(theirs["saved"], json!([]));
    let clash = json!({"spec": {"name": "Library by media type", "render": "bar", "series": [{"source": "library"}]}});
    assert_eq!(ui.call(Method::POST, "plugins/reports/app/save", "bo@example.com", Some(clash)).await.0, 422);
    assert_eq!(ui.call(Method::POST, "plugins/reports/app/save", "cy@example.com", Some(mine)).await.0, 403);

    // Renamed, then deleted.
    let renamed = json!({"spec": {"name": "My things", "render": "stat", "series": [{"source": "library"}]}, "replaces": "Things"});
    assert_eq!(ui.call(Method::POST, "plugins/reports/app/save", "bo@example.com", Some(renamed)).await.0, 200);
    let (_, list) = ui.call(Method::GET, "plugins/reports/app/reports", "bo@example.com", None).await;
    let names: Vec<&str> = list["saved"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["My things"]);
    let gone = json!({"name": "My things"});
    assert_eq!(ui.call(Method::POST, "plugins/reports/app/delete", "bo@example.com", Some(gone)).await.0, 200);
    let (_, list) = ui.call(Method::GET, "plugins/reports/app/reports", "bo@example.com", None).await;
    assert_eq!(list["saved"], json!([]));
}

struct MetricsPlugin;

#[async_trait]
impl Plugin for MetricsPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "metrics-demo".into(),
            name: "Metrics demo".into(),
            version: "0".into(),
            datasets: vec![
                Dataset {
                    id: "hosts".into(),
                    label: "Hosts".into(),
                    description: None,
                    fields: vec![
                        Field::new("host", "Host", FieldKind::Text),
                        Field::new("load", "Load %", FieldKind::Number),
                    ],
                    ..Default::default()
                },
                Dataset {
                    id: "fleet".into(),
                    label: "Fleet".into(),
                    description: None,
                    fields: vec![Field::new("host", "Host", FieldKind::Text)],
                    needs: Some("manage_plugins".into()),
                },
            ],
            reports: vec![PluginReport {
                id: "load-by-host".into(),
                name: "Load by host".into(),
                description: Some("Average load per host".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Load %",
                        "source": "dataset:metrics-demo:hosts",
                        "metric": {"kind": "average", "field": "load"},
                        "group_by": "host",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        match id {
            "hosts" => Ok(DatasetRows {
                rows: vec![
                    BTreeMap::from([("host".into(), json!("alpha")), ("load".into(), json!(20.0))]),
                    BTreeMap::from([("host".into(), json!("beta")), ("load".into(), json!(75.0))]),
                ],
            }),
            _ => Err(PluginError::Unsupported),
        }
    }
}

#[tokio::test]
async fn reports_run_plugin_datasets_and_canned_reports() {
    let s = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(Reports).await;
        s
    };
    assert!(s.register(MetricsPlugin, None).await.status().is_success());
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.call(Method::GET, "me", "ada@example.com", None).await.0, 200);
    eventually(|| ui.call(Method::GET, "plugins/reports/app/reports", "ada@example.com", None), |r| r.0 == 200).await;

    let (_, list) = ui.call(Method::GET, "plugins/reports/app/reports", "ada@example.com", None).await;
    let ids = |l: &Value| l["datasets"].as_array().unwrap().iter().map(|d| d["id"].clone()).collect::<Vec<_>>();
    assert!(list["datasets"].as_array().unwrap().iter().all(|d| d["plugin"] == "metrics-demo"), "{list}");
    // A dataset gated to admins: an admin sees it through Reports, a user doesn't.
    assert_eq!(ids(&list), vec![json!("fleet"), json!("hosts")], "{list}");
    let canned = list["plugin_reports"][0].clone();
    assert_eq!(canned["plugin"], "metrics-demo");
    assert_eq!(canned["name"], "Load by host");
    assert_eq!(canned["builtin"], true);

    let (status, ran) =
        ui.call(Method::POST, "plugins/reports/app/run", "ada@example.com", Some(json!({"spec": canned}))).await;
    assert_eq!(status, 200, "{ran}");
    assert_eq!(ran["failures"], json!([]));
    assert_eq!(
        ran["result"]["series"][0]["points"],
        json!([{"label": "beta", "value": 75.0}, {"label": "alpha", "value": 20.0}])
    );

    assert_eq!(ui.call(Method::GET, "me", "bo@example.com", None).await.0, 200);
    let (_, theirs) = ui.call(Method::GET, "plugins/reports/app/reports", "bo@example.com", None).await;
    assert_eq!(ids(&theirs), vec![json!("hosts")], "{theirs}");

    // A plugin report's name cannot be overwritten by a user save.
    let clash = json!({"spec": {"name": "Load by host", "render": "bar", "series": [{"source": "dataset:metrics-demo:hosts"}]}});
    assert_eq!(ui.call(Method::POST, "plugins/reports/app/save", "ada@example.com", Some(clash)).await.0, 422);
}
