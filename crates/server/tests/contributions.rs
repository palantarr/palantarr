//! Plugins adding views, slots and fills: merged by a real server in the
//! order the app shows them; a declarative fill's data fetched for the user;
//! a plugin whose manifest has problems refused, and told why.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    ANY_MEDIA_TYPE, Dataset, DatasetRows, Doc, Field, FieldKind, Fill, FillContent, FillContext, FillData, FillKind,
    Manifest, MediaType, OfferedCapability, ParamOption, PluginReport, Section, Setting, SettingKind, Slot, Ui, View,
    WidgetParam, WidgetSize,
    runtime::{Plugin, PluginError, caller},
};
use serde_json::{Value, json};

fn ui(name: &str) -> Ui {
    Ui { module: format!("{name}.js"), element: format!("x-{name}") }
}

fn view(id: &str, label: &str, section: Section, order: i32) -> View {
    View {
        id: id.into(),
        label: label.into(),
        icon: None,
        section,
        order,
        ui: ui(id),
        needs: None,
        by_media_type: false,
        unlisted: false,
        search_results: false,
        plugins_page: false,
        reads: vec![],
    }
}

fn fill(id: &str, slot: &str, order: i32, content: FillContent) -> Fill {
    Fill { id: id.into(), slot: slot.into(), label: id.into(), order, content, needs: None, ..Default::default() }
}

/// A plugin with the manifest it's given; its fills answer who asked and for
/// which item.
struct Contributes(Manifest);

#[async_trait]
impl Plugin for Contributes {
    fn manifest(&self) -> Manifest {
        self.0.clone()
    }
    async fn fill(&self, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        let who = caller().map(|c| c.user).unwrap_or_default();
        let caption = context.item_id.clone().or_else(|| {
            let mut parts = vec![];
            if let Some(tr) = &context.time_range {
                parts.push(format!("tr={tr}"));
            }
            for (k, v) in &context.params {
                parts.push(format!("{k}={v}"));
            }
            (!parts.is_empty()).then(|| parts.join(","))
        });
        Ok(FillData::Stat { value: format!("{id} for {who}"), caption, tone: None, link: None })
    }
    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        let who = caller().map(|c| c.user).unwrap_or_default();
        match id {
            "public-metrics" | "admin-metrics" => Ok(DatasetRows {
                rows: vec![BTreeMap::from([
                    ("dataset".into(), json!(id)),
                    ("who".into(), json!(who)),
                    ("value".into(), json!(42.0)),
                ])],
            }),
            _ => Err(PluginError::Unsupported),
        }
    }
}

fn manifest(id: &str, views: Vec<View>, slots: Vec<Slot>, fills: Vec<Fill>) -> Manifest {
    Manifest { id: id.into(), name: id.into(), version: "0".into(), views, slots, fills, ..Default::default() }
}

async fn contributions(server: &common::Server) -> Value {
    reqwest::get(format!("{}/api/v1/contributions", server.ui)).await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn views_slots_and_fills_merge_in_the_order_shown() {
    let server = common::Server::start(None, false).await;
    // A fills the library's slot before the library is there.
    let a = manifest(
        "a",
        vec![view("requests", "Requests", Section::Main, 20), view("home", "Home", Section::Main, -10)],
        vec![],
        vec![
            fill("open", "home.widget", 5, FillContent::Stat),
            fill("badge", "library.item-badge", 0, FillContent::Stat),
            fill("chart", "home.widget", 5, FillContent::Component { ui: ui("chart") }),
        ],
    );
    assert!(server.register(Contributes(a), None).await.status().is_success());
    let c = contributions(&server).await;
    let fills: Vec<&str> = c["fills"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(fills, ["chart", "open"], "the library's slot isn't offered yet");

    let library = manifest(
        "library",
        vec![view("library", "Library", Section::Main, 20), view("registry", "Marketplace", Section::Admin, 0)],
        vec![Slot { id: "library.item-badge".into(), label: "Item badge".into(), accepts: vec![FillKind::Stat] }],
        vec![],
    );
    assert!(server.register(Contributes(library), None).await.status().is_success());
    let c = contributions(&server).await;

    let views: Vec<String> = c["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| format!("{}:{}", v["plugin"].as_str().unwrap(), v["label"].as_str().unwrap()))
        .collect();
    // Main before admin; within a section by order, then label.
    assert_eq!(views, ["a:Home", "library:Library", "a:Requests", "library:Marketplace"]);

    let slots: Vec<String> = c["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| format!("{}@{}", s["id"].as_str().unwrap(), s["owner"].as_str().unwrap()))
        .collect();
    assert_eq!(slots.first().unwrap(), "home.widget@shell");
    assert_eq!(slots.last().unwrap(), "library.item-badge@library");

    // By slot, then order, then label.
    let fills: Vec<String> = c["fills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| format!("{}:{}", f["slot"].as_str().unwrap(), f["id"].as_str().unwrap()))
        .collect();
    assert_eq!(fills, ["home.widget:chart", "home.widget:open", "library.item-badge:badge"]);
    assert_eq!(
        c["fills"][0]["content"],
        json!({"kind": "component", "ui": {"module": "chart.js", "element": "x-chart"}})
    );
}

#[tokio::test]
async fn a_plugin_adds_screens_fills_and_datasets_once_set_up_and_an_item_fill_for_its_media_types() {
    let server = common::Server::start(None, false).await;
    let shelf = Manifest {
        media_types: vec![MediaType::new("zine", "Zines")],
        ..manifest(
            "shelf",
            vec![],
            vec![],
            vec![
                fill("own", "item.panel", 0, FillContent::List),
                fill("named", "item.panel", 1, FillContent::List).for_media_types(&["comic", "zine"]),
            ],
        )
    };
    let unset = Manifest {
        settings: vec![Setting::new("url", "URL", SettingKind::Url).required()],
        datasets: vec![Dataset {
            id: "rows".into(),
            label: "Rows".into(),
            description: None,
            fields: vec![],
            needs: None,
        }],
        docs: vec![Doc::administering("Unset", "How to set it up.")],
        ..manifest(
            "unset",
            vec![view("screen", "Screen", Section::Main, 0)],
            vec![],
            vec![
                fill("panel", "item.panel", 0, FillContent::List).for_media_types(&[ANY_MEDIA_TYPE]),
                fill("tile", "home.widget", 0, FillContent::Stat),
            ],
        )
    };
    assert!(server.register(Contributes(shelf), None).await.status().is_success());
    assert!(server.register_reporting(Contributes(unset), json!({"url": "missing"})).await.status().is_success());
    let c = contributions(&server).await;
    let fills: Vec<(String, Value)> = c["fills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (format!("{}:{}", f["plugin"].as_str().unwrap(), f["id"].as_str().unwrap()), f["media_types"].clone()))
        .collect();
    assert_eq!(
        fills,
        [("shelf:own".into(), json!(["zine"])), ("shelf:named".into(), json!(["comic", "zine"]))],
        "a plugin not set up offers nothing to fill; an item fill names its media types"
    );
    // Nor a screen or a dataset, and it isn't asked; its docs say how to set it up.
    assert_eq!(c["views"], json!([]));
    assert_eq!(c["datasets"], json!([]));
    assert_eq!(c["docs"].as_array().unwrap().len(), 1);
    for path in ["fills/unset/tile", "datasets/unset/rows"] {
        let r = reqwest::get(format!("{}/api/v1/{path}", server.ui)).await.unwrap();
        assert_eq!(r.status(), 409, "{path}");
        assert!(r.text().await.unwrap().contains("not configured"), "{path}");
    }
}

#[tokio::test]
async fn a_plugin_that_is_off_adds_nothing_and_is_never_asked() {
    const KEY: &str = "0123456789abcdef0123456789abcdef";
    let server = common::Server::start(Some(KEY), false).await;
    let stranger = Manifest {
        offers: vec![OfferedCapability::new("thing.lookup")],
        datasets: vec![Dataset {
            id: "public-metrics".into(),
            label: "Metrics".into(),
            description: None,
            fields: vec![],
            needs: None,
        }],
        ..manifest(
            "stranger",
            vec![view("screen", "Screen", Section::Main, 0)],
            vec![],
            vec![fill("tile", "home.widget", 0, FillContent::Stat)],
        )
    };
    let token = palantarr_server::plugin_tokens::PluginTokens::new(KEY).token("stranger");
    let answers = common::Answers::default();
    assert!(server.register_watched(Contributes(stranger), Some(&token), answers.clone()).await.status().is_success());
    let server = &server;
    let switch = |enabled: bool| async move {
        let r = reqwest::Client::new()
            .put(format!("{}/api/v1/providers/thing.lookup", server.ui))
            .json(&json!([{ "plugin": "stranger", "enabled": enabled }]))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "{}", r.status());
    };
    let shown = || async {
        let c = contributions(server).await;
        let datasets: Value =
            reqwest::get(format!("{}/api/v1/datasets", server.ui)).await.unwrap().json().await.unwrap();
        let ids = |v: &Value| v.as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_owned()).collect();
        let shown: [Vec<String>; 3] = [ids(&c["views"]), ids(&c["fills"]), ids(&datasets)];
        shown
    };
    let asked = || async {
        let mut status = vec![];
        for path in ["datasets/stranger/public-metrics", "fills/stranger/tile"] {
            status.push(reqwest::get(format!("{}/api/v1/{path}", server.ui)).await.unwrap().status().as_u16());
        }
        status
    };
    let called = || {
        let answers = answers.lock().unwrap();
        answers.iter().filter(|(path, _)| path.starts_with("/v1/datasets/") || path.starts_with("/v1/fills/")).count()
    };
    let none: [Vec<String>; 3] = Default::default();

    assert_eq!(shown().await, none, "a new plugin starts off");
    assert_eq!(asked().await, [409, 409]);
    assert_eq!(called(), 0, "never asked, so never given a grant");

    switch(true).await;
    assert_eq!(shown().await, [vec!["screen".to_owned()], vec!["tile".into()], vec!["public-metrics".into()]]);
    assert_eq!(asked().await, [200, 200]);

    switch(false).await;
    assert_eq!(shown().await, none, "switched off");
    assert_eq!(asked().await, [409, 409]);
    assert_eq!(called(), 2, "switched off, never asked again");
}

#[tokio::test]
async fn a_plugin_with_a_settings_group_is_set_up_once_any_of_it_has_a_value() {
    let server = common::Server::start(None, false).await;
    let grouped = |id: &str| Manifest {
        settings: vec![
            Setting::new("feeds", "Feeds", SettingKind::List)
                .fields(vec![Setting::new("url", "URL", SettingKind::Url)])
                .required_group("source"),
            Setting::new("folder", "Folder", SettingKind::Text).required_group("source"),
        ],
        ..manifest(id, vec![view(&format!("{id}-screen"), id, Section::Main, 0)], vec![], vec![])
    };
    let neither = json!({"feeds": "missing", "folder": "invalid"});
    assert!(server.register_reporting(Contributes(grouped("unset")), neither).await.status().is_success());
    let one = json!({"feeds": "missing", "folder": "stored"});
    assert!(server.register_reporting(Contributes(grouped("set")), one).await.status().is_success());

    let c = contributions(&server).await;
    let views: Vec<&str> = c["views"].as_array().unwrap().iter().map(|v| v["plugin"].as_str().unwrap()).collect();
    assert_eq!(views, ["set"], "neither of the group set: no screen");
    let plugins: Value = reqwest::get(format!("{}/api/v1/plugins", server.ui)).await.unwrap().json().await.unwrap();
    let of = |id: &str| plugins.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
    assert!(of("set").get("unconfigured").is_none(), "{}", of("set"));
    assert_eq!(
        of("unset")["unconfigured"],
        "not configured: Feeds (set PALANTARR_UNSET_FEEDS, or in Settings) or Folder (set PALANTARR_UNSET_FOLDER, or in Settings)"
    );
}

#[tokio::test]
async fn a_fill_is_asked_for_the_user_and_the_item() {
    let server = common::Server::start(None, true).await;
    let m = manifest(
        "a",
        vec![],
        vec![],
        vec![
            fill("count", "item.panel", 0, FillContent::List).for_media_types(&["book"]),
            fill("self", "home.widget", 0, FillContent::Component { ui: ui("self") }),
        ],
    );
    assert!(server.register(Contributes(m), None).await.status().is_success());
    let get = |path: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/fills/{path}", server.ui))
            .header("X-Auth-Request-Email", "ada@example.com")
            .send()
    };
    let data: Value = get("a/count?media_type=book&item_id=b1").await.unwrap().json().await.unwrap();
    assert_eq!(data, json!({"kind": "stat", "value": "count for ada@example.com", "caption": "b1"}));
    assert_eq!(get("a/self").await.unwrap().status(), 422, "a component draws itself");
    assert_eq!(get("a/missing").await.unwrap().status(), 404);
    assert_eq!(get("nobody/count").await.unwrap().status(), 404);
}

#[tokio::test]
async fn a_plugin_with_manifest_problems_is_refused_and_told_why() {
    let server = common::Server::start(None, false).await;
    let bad = manifest(
        "bad",
        vec![View { ui: Ui { module: "../x.js".into(), element: "x".into() }, ..view("v", "V", Section::Main, 0) }],
        vec![],
        vec![fill("s", "settings.section", 0, FillContent::Stat)],
    );
    let r = server.register(Contributes(bad), None).await;
    assert_eq!(r.status(), 422);
    let body: Value = r.json().await.unwrap();
    let error = body["error"].as_str().unwrap();
    for expected in
        ["\"../x.js\" must be a relative", "\"x\" is not a custom element name", "takes [Component], not Stat"]
    {
        assert!(error.contains(expected), "{error}");
    }
    let plugins: Value = reqwest::get(format!("{}/api/v1/plugins", server.ui)).await.unwrap().json().await.unwrap();
    assert_eq!(plugins, json!([]));
}

#[tokio::test]
async fn docs_merge_by_plugin_and_respect_permissions() {
    let server = common::Server::start(None, true).await;
    // Register two plugins out of order, one with an admin-only doc.
    let b = Manifest {
        id: "beta".into(),
        name: "Beta".into(),
        version: "0".into(),
        docs: vec![Doc::operating("Beta", "Beta user guide."), Doc::administering("Beta", "Beta admin guide.")],
        ..Default::default()
    };
    let a = Manifest {
        id: "alpha".into(),
        name: "Alpha".into(),
        version: "0".into(),
        docs: vec![Doc::operating("Alpha", "Alpha guide.")],
        ..Default::default()
    };
    assert!(server.register(Contributes(b), None).await.status().is_success());
    assert!(server.register(Contributes(a), None).await.status().is_success());

    let get = |email: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/contributions", server.ui))
            .header("X-Auth-Request-Email", email)
            .send()
    };
    // First user is admin: sees every doc, grouped by plugin id, with section tags.
    let admin: Value = get("admin@example.com").await.unwrap().json().await.unwrap();
    let ids: Vec<String> = admin["docs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            format!(
                "{}:{}:{}",
                d["plugin"].as_str().unwrap(),
                d["id"].as_str().unwrap(),
                d["section"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(ids, ["alpha:operating:operating", "beta:operating:operating", "beta:administering:administering"]);

    // Second user is a regular member: does not see the manage_plugins doc.
    let member: Value = get("member@example.com").await.unwrap().json().await.unwrap();
    let ids: Vec<String> = member["docs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            format!(
                "{}:{}:{}",
                d["plugin"].as_str().unwrap(),
                d["id"].as_str().unwrap(),
                d["section"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(ids, ["alpha:operating:operating", "beta:operating:operating"]);
}

#[tokio::test]
async fn plugins_badge_fill_merges_and_respects_permissions() {
    let server = common::Server::start(None, true).await;
    let store = Manifest {
        id: "store".into(),
        name: "Store".into(),
        version: "0".into(),
        fills: vec![Fill {
            id: "updates".into(),
            slot: "plugins.badge".into(),
            label: "Plugin updates".into(),
            order: 0,
            content: FillContent::Stat,
            needs: Some("manage_plugins".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(server.register(Contributes(store), None).await.status().is_success());

    let get = |email: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/contributions", server.ui))
            .header("X-Auth-Request-Email", email)
            .send()
    };
    let admin: Value = get("admin@example.com").await.unwrap().json().await.unwrap();
    assert!(admin["fills"].as_array().unwrap().iter().any(|f| f["slot"] == "plugins.badge" && f["id"] == "updates"));

    let member: Value = get("member@example.com").await.unwrap().json().await.unwrap();
    assert!(!member["fills"].as_array().unwrap().iter().any(|f| f["slot"] == "plugins.badge"));
}

#[tokio::test]
async fn datasets_and_plugin_reports_merge_query_and_respect_permissions() {
    let server = common::Server::start(None, true).await;
    let m = Manifest {
        id: "telemetry".into(),
        name: "Telemetry".into(),
        version: "0".into(),
        datasets: vec![
            Dataset {
                id: "public-metrics".into(),
                label: "Public metrics".into(),
                description: None,
                fields: vec![Field::new("value", "Value", FieldKind::Number)],
                needs: None,
            },
            Dataset {
                id: "admin-metrics".into(),
                label: "Admin metrics".into(),
                description: None,
                fields: vec![Field::new("value", "Value", FieldKind::Number)],
                needs: Some("manage_plugins".into()),
            },
        ],
        reports: vec![
            PluginReport {
                id: "public-rep".into(),
                name: "Public summary".into(),
                description: Some("Visible to all".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{"source": "dataset:telemetry:public-metrics", "metric": {"kind": "count"}}]
                }),
                needs: None,
                personal: false,
            },
            PluginReport {
                id: "admin-rep".into(),
                name: "Admin summary".into(),
                description: None,
                spec: json!({
                    "render": "stat",
                    "series": [{"source": "dataset:telemetry:admin-metrics", "metric": {"kind": "count"}}]
                }),
                needs: Some("manage_plugins".into()),
                personal: false,
            },
        ],
        ..Default::default()
    };
    assert!(server.register(Contributes(m), None).await.status().is_success());

    let get = |path: &str, email: &str| {
        reqwest::Client::new().get(format!("{}/api/v1/{path}", server.ui)).header("X-Auth-Request-Email", email).send()
    };

    // First user is admin: sees both datasets and both plugin reports, and can query both.
    let admin_ds: Value = get("datasets", "admin@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(admin_ds.as_array().unwrap().len(), 2);
    let admin_rep: Value = get("reports/templates", "admin@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(admin_rep.as_array().unwrap().len(), 2);
    let rows: Value = get("datasets/telemetry/admin-metrics", "admin@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(rows["rows"][0]["dataset"], "admin-metrics");
    assert_eq!(rows["rows"][0]["who"], "admin@example.com");

    // Second user is a regular member: only sees public dataset/report, forbidden on admin dataset.
    let member_ds: Value = get("datasets", "member@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(member_ds.as_array().unwrap().len(), 1);
    assert_eq!(member_ds[0]["id"], "public-metrics");
    let member_rep: Value = get("reports/templates", "member@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(member_rep.as_array().unwrap().len(), 1);
    assert_eq!(member_rep[0]["id"], "public-rep");
    assert_eq!(get("datasets/telemetry/admin-metrics", "member@example.com").await.unwrap().status(), 403);
    let pub_rows: Value =
        get("datasets/telemetry/public-metrics", "member@example.com").await.unwrap().json().await.unwrap();
    assert_eq!(pub_rows["rows"][0]["value"], 42.0);
    assert_eq!(get("datasets/telemetry/missing", "admin@example.com").await.unwrap().status(), 404);
    assert_eq!(get("datasets/nobody/public-metrics", "admin@example.com").await.unwrap().status(), 404);
}

/// A server with one Home widget, `widgets/feed`, sized and with parameters.
async fn widget_server() -> common::Server {
    let server = common::Server::start(None, true).await;
    let m = Manifest {
        id: "widgets".into(),
        name: "Widgets".into(),
        version: "0".into(),
        fills: vec![Fill {
            id: "feed".into(),
            slot: "home.widget".into(),
            label: "Feed".into(),
            order: 0,
            content: FillContent::Stat,
            needs: None,
            size: Some(WidgetSize::new(6, 4).min(3, 2)),
            parameters: vec![
                WidgetParam::select(
                    "range",
                    "Range",
                    vec![ParamOption::new("7d", "7 days"), ParamOption::new("30d", "30 days")],
                )
                .default_value("7d"),
                WidgetParam::text("media_type", "Media type"),
            ],
            uses_time_range: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(server.register(Contributes(m), None).await.status().is_success());
    server
}

#[tokio::test]
async fn a_home_widget_says_its_size_and_parameters() {
    let server = widget_server().await;
    let client = reqwest::Client::new();
    // Contributions expose size, parameters, and uses_time_range.
    let c: Value = client
        .get(format!("{}/api/v1/contributions", server.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let f = c["fills"].as_array().unwrap().iter().find(|f| f["id"] == "feed").unwrap();
    assert_eq!(f["size"]["w"], 6);
    assert_eq!(f["size"]["min_w"], 3);
    assert_eq!(f["uses_time_range"], true);
    assert_eq!(f["parameters"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_home_widget_is_asked_with_its_time_range_and_parameters() {
    let server = widget_server().await;
    let client = reqwest::Client::new();
    // Fill queries forward time_range and param.* values to the plugin.
    let data: Value = client
        .get(format!("{}/api/v1/fills/widgets/feed?time_range=30d&param.range=14d&param.media_type=movie", server.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(data["caption"], "tr=30d,media_type=movie,range=14d");
}

#[tokio::test]
async fn the_default_home_layout_is_set_by_an_admin_and_read_by_all() {
    let server = widget_server().await;
    let client = reqwest::Client::new();
    // Instance default Home layout: unset -> null, non-admin PUT -> 403, admin PUT -> readable by all, PUT null clears.
    let initial: Value = client
        .get(format!("{}/api/v1/home/default", server.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(initial.is_null());

    let layout = json!({
        "version": 1,
        "context": { "time_range": "30d", "refresh_secs": 60 },
        "widgets": [{ "id": "w-1", "plugin": "widgets", "widget": "feed", "x": 0, "y": 0, "w": 6, "h": 4, "parameters": { "range": "30d" } }]
    });
    let forbidden = client
        .put(format!("{}/api/v1/home/default", server.ui))
        .header("X-Auth-Request-Email", "member@example.com")
        .json(&layout)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), 403);

    let saved = client
        .put(format!("{}/api/v1/home/default", server.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .json(&layout)
        .send()
        .await
        .unwrap();
    assert!(saved.status().is_success());

    let read_member: Value = client
        .get(format!("{}/api/v1/home/default", server.ui))
        .header("X-Auth-Request-Email", "member@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(read_member, layout);

    let cleared = client
        .put(format!("{}/api/v1/home/default", server.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .json(&Value::Null)
        .send()
        .await
        .unwrap();
    assert!(cleared.status().is_success());
    let after: Value = client
        .get(format!("{}/api/v1/home/default", server.ui))
        .header("X-Auth-Request-Email", "admin@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(after.is_null());
}

#[tokio::test]
async fn registration_rejects_ssrf_urls_and_duplicate_live_ids() {
    let server = common::Server::start(None, true).await;
    let client = reqwest::Client::new();

    // 1. Disallowed registration URLs are rejected before probing.
    for bad in ["http://169.254.169.254/latest/meta-data", "file:///etc/passwd", "http://user:pass@127.0.0.1:8080"] {
        let r = client
            .post(format!("{}/api/v1/plugins", server.plugins))
            .json(&json!({ "url": bad }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 422, "expected 422 for {bad}");
    }

    // 2. First plugin registers successfully; a second instance with the same id
    //    at a different URL is refused with 409 Conflict while the first is live.
    let m = Manifest { id: "dup-check".into(), name: "Dup".into(), version: "0.1.0".into(), ..Default::default() };
    let first = server.register(Contributes(m.clone()), None).await;
    assert!(first.status().is_success());

    let second = server.register(Contributes(m), None).await;
    assert_eq!(second.status(), 409);
}

#[tokio::test]
async fn a_live_plugins_key_goes_only_to_the_plugin_holding_it() {
    let server = common::Server::start(Some("k3y"), true).await;
    let token = palantarr_server::plugin_tokens::PluginTokens::new("k3y").token("keyed");
    let m = Manifest { id: "keyed".into(), name: "Keyed".into(), version: "0.1.0".into(), ..Default::default() };
    let url = common::spawn(palantarr_sdk::runtime::router(std::sync::Arc::new(Contributes(m)))).await;
    let first: Value = server.register_url(&url, Some(&token)).await.json().await.unwrap();
    let key = first["key"].as_str().unwrap().to_owned();

    let again = |key: Option<&str>| {
        let mut body = json!({ "url": url });
        if let Some(k) = key {
            body["key"] = json!(k);
        }
        reqwest::Client::new().post(format!("{}/api/v1/plugins", server.plugins)).bearer_auth(&token).json(&body).send()
    };

    // Anyone with its token, at the plugin's own URL: refused, and no key.
    let taken = again(None).await.unwrap();
    assert_eq!(taken.status(), 403);
    assert!(!taken.text().await.unwrap().contains(&key));
    let wrong = again(Some("not-the-key")).await.unwrap();
    assert_eq!(wrong.status(), 403);

    // The plugin, presenting its key, registers again and keeps it.
    let heartbeat = again(Some(&key)).await.unwrap();
    assert_eq!(heartbeat.status(), 200);
    assert_eq!(heartbeat.json::<Value>().await.unwrap()["key"], key);
}

#[tokio::test]
async fn registration_never_follows_a_redirect() {
    // A plugin URL that redirects could send the server's probe anywhere.
    let server = common::Server::start(None, true).await;
    let m = Manifest { id: "bounced".into(), name: "Bounced".into(), version: "0.1.0".into(), ..Default::default() };
    let real = common::spawn(palantarr_sdk::runtime::router(std::sync::Arc::new(Contributes(m)))).await;
    let bouncer = common::spawn(axum::Router::new().route(
        "/v1/manifest",
        axum::routing::get(move || {
            let to = format!("{real}/v1/manifest");
            async move { axum::response::Redirect::temporary(&to) }
        }),
    ))
    .await;
    let r = server.register_url(&bouncer, None).await;
    assert_eq!(r.status(), 502, "{}", r.text().await.unwrap());
}
