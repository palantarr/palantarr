//! The CLI against a real server, with one made-up plugin registered.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{Days, NaiveTime, Utc};
use clap::Parser;
use palantarr_cli::{Cli, run};
use palantarr_sdk::{
    AppRequest, CalendarEntry, CalendarQuery, Item, LibraryQuery, Manifest, MediaType, OfferedCapability, SearchQuery,
    SearchResult,
    runtime::{self, Plugin, PluginError},
    service,
};
use palantarr_server::{api, registry::Registry};

async fn spawn(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

/// A shelf of things.
struct Shelf;

fn thing(id: &str, title: &str, available: bool) -> Item {
    Item { id: id.into(), media_type: "thing".into(), title: title.into(), available, ..Default::default() }
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "1.2.3".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::CALENDAR),
            ],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![thing("a", "Anvil", true), thing("b", "Bellows", false), thing("c", "Crucible", true)])
    }
    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok([thing("a", "Anvil", true), thing("z", "Zither", false)]
            .into_iter()
            .filter(|i| i.title.to_lowercase().contains(&q.q.to_lowercase()))
            .map(|i| SearchResult { in_library: i.available, item: i })
            .collect())
    }
    async fn app(&self, r: AppRequest) -> Result<serde_json::Value, PluginError> {
        Ok(serde_json::json!({ "method": r.method, "path": r.path, "body": r.body }))
    }
    async fn calendar(&self, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let day = q.start.checked_add_days(Days::new(2)).unwrap();
        Ok(vec![CalendarEntry {
            id: "e".into(),
            media_type: "thing".into(),
            title: "Zither".into(),
            label: "Arrives".into(),
            at: day.and_time(NaiveTime::MIN).and_utc(),
            all_day: true,
            ..Default::default()
        }])
    }
}

async fn cli(server: &str, args: &[&str]) -> Result<String, String> {
    // Logins kept apart from the user's own.
    let tmp = palantarr_sdk::testing::TempDir::new("cli-test");
    let logins = tmp.path().join("logins.json").to_str().unwrap().to_owned();
    let mut argv = vec!["palantarr", "--server", server, "--logins", &logins];
    argv.extend_from_slice(args);
    run(&Cli::try_parse_from(argv).map_err(|e| e.to_string())?).await
}

#[tokio::test]
async fn it_reads_what_the_app_reads() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let ui = spawn(api::router(state.clone())).await;
    let plugins = spawn(api::plugin_router(state)).await;
    let shelf = spawn(runtime::router(Arc::new(Shelf))).await;
    let r = reqwest::Client::new()
        .post(format!("{plugins}/api/v1/plugins"))
        .json(&serde_json::json!({ "url": shelf }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.status());

    let health = cli(&ui, &["health"]).await.unwrap();
    assert!(health.starts_with("palantarr-server "), "{health}");
    assert!(cli(&ui, &["me"]).await.unwrap().contains("not signed in"));

    let lib = cli(&ui, &["library", "--wanted"]).await.unwrap();
    assert!(lib.contains("Bellows") && !lib.contains("Anvil"), "{lib}");
    assert!(lib.ends_with("1-1 of 1\n"), "{lib}");
    let page = cli(&ui, &["library", "--limit", "2", "--offset", "1"]).await.unwrap();
    assert!(page.contains("Bellows") && page.contains("Crucible") && page.ends_with("2-3 of 3\n"), "{page}");

    let found = cli(&ui, &["search", "zith"]).await.unwrap();
    assert!(found.contains("Zither") && found.contains("shelf"), "{found}");
    let json: serde_json::Value =
        serde_json::from_str(&cli(&ui, &["--json", "search", "anvil"]).await.unwrap()).unwrap();
    assert_eq!(json["results"][0]["in_library"], true);

    let cal = cli(&ui, &["calendar", "--days", "7"]).await.unwrap();
    let day = Utc::now().date_naive().checked_add_days(Days::new(2)).unwrap().to_string();
    assert!(cal.contains(&day) && cal.contains("Arrives"), "{cal}");

    let listed = cli(&ui, &["plugins"]).await.unwrap();
    assert!(listed.lines().any(|l| l.starts_with("shelf") && l.contains("1.2.3") && l.contains("thing")), "{listed}");
    let doctor = cli(&ui, &["doctor"]).await.unwrap();
    let health = doctor.lines().next().unwrap_or_default();
    assert!(["health: green", "health: amber", "health: red"].contains(&health), "{doctor}");
    assert!(doctor.lines().any(|l| l.contains("Shelf")), "a row a check: {doctor}");

    // A plugin's own endpoint: GET without a body, POST with one.
    let got: serde_json::Value = serde_json::from_str(&cli(&ui, &["app", "shelf", "mine"]).await.unwrap()).unwrap();
    assert_eq!((got["method"].as_str(), got["path"].as_str()), (Some("GET"), Some("mine")), "{got}");
    let sent = cli(&ui, &["app", "shelf", "requests", "--data", r#"{"item_id": "z"}"#]).await.unwrap();
    let got: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!((got["method"].as_str(), got["body"]["item_id"].as_str()), (Some("POST"), Some("z")), "{got}");
    assert!(cli(&ui, &["app", "shelf", "x", "--data", "{nope"]).await.unwrap_err().contains("isn't JSON"));
    // The server routes a plugin's endpoint for GET and POST alone.
    for other in ["PUT", "DELETE", "PATCH"] {
        let err = cli(&ui, &["app", "shelf", "x", "--method", other]).await.unwrap_err();
        assert!(err.contains("GET or POST"), "{err}");
    }

    // Nothing there, and something that isn't the API.
    let err = cli("http://127.0.0.1:9", &["health"]).await.unwrap_err();
    assert!(err.contains("can't reach"), "{err}");
    let not_api = spawn(axum::Router::new().fallback(|| async { "<html>a login page</html>" })).await;
    let err = cli(&not_api, &["health"]).await.unwrap_err();
    assert!(err.contains("isn't the API's"), "{err}");
    let login = spawn(
        axum::Router::new().fallback(|| async { (axum::http::StatusCode::FOUND, [("location", "/oauth2/start")], "") }),
    )
    .await;
    assert!(cli(&login, &["me"]).await.unwrap_err().contains("--cookie"));
}

/// Media is read through the public media API, as any outside app reads it.
#[tokio::test]
async fn media_is_read_through_the_public_media_api() {
    use axum::routing::get;
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let answer = |body: serde_json::Value| {
        let asked = asked.clone();
        move |uri: axum::http::Uri| {
            let asked = asked.clone();
            let body = body.clone();
            async move {
                asked.lock().unwrap().push(uri.to_string());
                axum::Json(body)
            }
        }
    };
    let row = serde_json::json!({ "media_type": "thing", "title": "Anvil", "plugin": "shelf", "available": true });
    let media = axum::Router::new()
        .route("/api/media/v1/search", get(answer(serde_json::json!({ "results": [row], "failures": [] }))))
        .route("/api/media/v1/library/page", get(answer(serde_json::json!({ "rows": [row], "offset": 0, "total": 1 }))))
        .route(
            "/api/media/v1/calendar",
            get(answer(
                serde_json::json!({ "entries": [{ "at": "2026-01-02", "title": "Anvil", "label": "Arrives" }] }),
            )),
        );
    let server = spawn(media).await;

    assert!(cli(&server, &["search", "anvil", "--type", "thing"]).await.unwrap().contains("Anvil"));
    assert!(cli(&server, &["library", "--wanted"]).await.unwrap().contains("Anvil"));
    assert!(cli(&server, &["calendar", "--days", "3"]).await.unwrap().contains("Arrives"));

    let asked = asked.lock().unwrap().clone();
    assert!(asked[0].starts_with("/api/media/v1/search?q=anvil&media_types=thing"), "{asked:?}");
    assert!(asked[1].starts_with("/api/media/v1/library/page?") && asked[1].contains("have=no"), "{asked:?}");
    let today = Utc::now().date_naive();
    let end = today.checked_add_days(Days::new(3)).unwrap();
    assert_eq!(asked[2], format!("/api/media/v1/calendar?start={today}&end={end}"), "{asked:?}");
}
