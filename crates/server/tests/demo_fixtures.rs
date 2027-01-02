//! The static demo (`web/assets/demo/*.json`) answers as this server does:
//! each fixture of a server answer has every field the server's answer has,
//! so the app never meets a shape in the demo it won't meet for real.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::collections::BTreeSet;

use async_trait::async_trait;
use chrono::{Duration, Utc};
use common::{
    Server,
    arcade::ADA,
    shelf::{reaching, shelf},
};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Field, FrontendViewRef, Item, KeepRules, LibraryQuery, Manifest, MediaType,
    OfferedCapability, PremadeFrontend, SearchQuery, SearchResult, Section, SessionRequest, SessionStart, Ui, View,
    Viewer, ViewerOpen, ViewerVerb,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

/// A plugin with one film, with the fields the demo's plugins give (no
/// image: theirs have none, and artwork is its sources'): what each item
/// in the demo's answers is held to.
struct Acme;

fn film() -> Item {
    Item {
        id: "1".into(),
        media_type: "film".into(),
        title: "A Film".into(),
        subtitle: Some("2026".into()),
        overview: Some("What it's about.".into()),
        link: Some("https://films.example/1".into()),
        available: true,
        fields: [("year".to_owned(), json!(2026))].into(),
        external_ids: [("filmref".to_owned(), "1".to_owned())].into(),
        ..Default::default()
    }
}

#[async_trait]
impl Plugin for Acme {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "acme".into(),
            name: "Acme".into(),
            version: "1".into(),
            media_types: vec![MediaType::new("film", "Films").field(Field::year()).browsed_by("year")],
            offers: [service::CALENDAR, service::LIBRARY, service::SEARCH].map(OfferedCapability::new).into(),
            views: vec![View {
                id: "desk".into(),
                label: "Desk".into(),
                ui: Ui { module: "desk.js".into(), element: "acme-desk".into() },
                icon: Some("data:image/svg+xml,".into()),
                section: Section::Main,
                order: 0,
                needs: Some("request".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            frontends: vec![PremadeFrontend {
                id: "portal".into(),
                name: "Desk".into(),
                description: Some("A desk.".into()),
                default_slug: "desk".into(),
                views: vec![FrontendViewRef { plugin: "acme".into(), view: "desk".into() }],
                widgets: vec![],
                allow_search: false,
                hide_sidebar: true,
                media_types: vec!["film".into()],
                keep: Some(KeepRules { requested: true, ..Default::default() }),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        // Of two years: a library browsed by them.
        Ok(vec![film(), Item { id: "2".into(), fields: [("year".to_owned(), json!(2025))].into(), ..film() }])
    }
    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(vec![SearchResult { item: film(), in_library: true }])
    }
    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let f = film();
        Ok(vec![CalendarEntry {
            id: f.id,
            media_type: f.media_type,
            title: f.title,
            subtitle: f.subtitle,
            label: "Release".into(),
            at: Utc::now() + Duration::days(1),
            link: f.link,
            ..Default::default()
        }])
    }
}

/// A plugin with a viewer, registered after the rest are checked (the
/// demo's contributions have none): `viewers-available` and
/// `viewers-session` are held to it.
struct Viewing;

#[async_trait]
impl Plugin for Viewing {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "viewing".into(),
            name: "Viewing".into(),
            version: "1".into(),
            viewers: vec![Viewer {
                open: ViewerOpen::Session,
                ..Viewer::link("play", "Play", ViewerVerb::Play, ["*/*"])
            }],
            ..Default::default()
        }
    }
    async fn start_session(&self, _: SessionRequest) -> Result<SessionStart, PluginError> {
        Ok(SessionStart::Full { message: "Come back later".into() })
    }
}

/// Maps whose keys are data (a field, an id scheme, a setting), not shape.
const MAPS: [&str; 4] = ["fields", "external_ids", "artwork", "values"];

/// Of storage of a user's own, held to one linked
/// (`the_demos_own_storage_has_every_field_the_servers_has`).
const OWN_STORAGE: [&str; 3] = ["my-data-storage", "my-data-storage-trouble", "my-data-storage-5e1f0a9c2b7d-copies"];

/// Every field path in `v`: `a.b`, with `[]` for an array's items.
fn paths(v: &Value, at: &str, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                let p = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
                out.insert(p.clone());
                if !MAPS.contains(&k.as_str()) {
                    paths(v, &p, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| paths(v, &format!("{at}[]"), out)),
        _ => {}
    }
}

/// An answer's body: NDJSON as the list of its lines, a stream of events as
/// its first, as the demo keeps them.
async fn body(mut r: reqwest::Response) -> Value {
    let kind = r.headers()["content-type"].to_str().unwrap().to_owned();
    match kind.as_str() {
        "application/x-ndjson" => Value::Array(common::lines(r).await),
        "text/event-stream" => {
            let mut text = String::new();
            while !text.contains("\n\n") {
                text.push_str(std::str::from_utf8(&r.chunk().await.unwrap().unwrap()).unwrap());
            }
            let data = text.lines().find_map(|l| l.strip_prefix("data:")).unwrap();
            serde_json::from_str(data).unwrap()
        }
        _ => r.json().await.unwrap(),
    }
}

fn fixture(name: &str) -> Value {
    let file = format!("{}/../../web/assets/demo/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // A fixture with dates is `{ _anchor, data }`.
    if v.get("_anchor").is_some() { v["data"].clone() } else { v }
}

/// The fields the server's `real` answer has that fixture `name` lacks.
fn lacks(name: &str, real: &Value) -> Vec<String> {
    let (mut want, mut have) = (BTreeSet::new(), BTreeSet::new());
    paths(real, "", &mut want);
    paths(&fixture(name), "", &mut have);
    want.difference(&have).map(|p| format!("{name}.json: {p}")).collect()
}

/// The demo's fixtures of the server's own answers: all but the plugins'
/// (`fills-<plugin>-<id>`, `plugins-<plugin>-app-<path>`), which the
/// plugins print.
fn server_answers() -> Vec<String> {
    let dir = format!("{}/../../web/assets/demo", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
        .filter(|n| !n.starts_with("fills-") && !(n.starts_with("plugins-") && n.contains("-app-")))
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn the_demo_fixtures_have_every_field_the_server_answers_with() {
    let s = Server::start(None, false).await;
    assert!(s.register(Acme, None).await.status().is_success());
    let http = reqwest::Client::new();
    // A premade frontend answers once an admin turns it on.
    let on = http.post(format!("{}/api/v1/frontends/premade/acme/portal", s.ui)).json(&json!({})).send().await.unwrap();
    assert!(on.status().is_success(), "{}", on.text().await.unwrap());
    let told = json!({ "at": "2026-12-28T08:00:00Z", "level": "warn", "message": "slow", "fields": {} });
    palantarr_server::log::recent().told("acme", vec![serde_json::from_value(told).unwrap()]);
    let mut missing = vec![];
    let checked = [
        ("me", "me"),
        ("log", "log"),
        ("plugins", "plugins"),
        ("health", "health"),
        ("doctor", "doctor"),
        ("settings", "settings"),
        ("media-types", "media-types"),
        ("contributions", "contributions"),
        ("library-summary", "library/summary"),
        ("library", "library/page?limit=500"),
        ("calendar", "calendar"),
        ("search", "search?q=a"),
        ("branding", "branding"),
        ("broker-grants", "broker/grants"),
        ("frontends", "frontends"),
        ("frontends-requests-bootstrap", "frontends/desk/bootstrap"),
        ("frontends-reading-demo-bootstrap", "frontends/desk/bootstrap"),
        ("home-default", "home/default"),
        ("media-address", "media-address"),
        ("jobs", "jobs"),
        ("tags", "tags"),
        ("sync-status", "sync/status"),
        ("kept", "kept"),
        ("followed", "followed"),
        ("my-data", "my-data"),
    ];
    // Checked after the others, with a viewer registered.
    let later =
        [("viewers-available", "viewers/viewing/play/available"), ("viewers-session", "viewers/viewing/play/sessions")];
    let known = |f: &str| checked.iter().chain(&later).any(|(name, _)| *name == f) || OWN_STORAGE.contains(&f);
    let unchecked: Vec<_> = server_answers().into_iter().filter(|f| !known(f)).collect();
    assert!(unchecked.is_empty(), "the demo's fixtures of server answers left unchecked: {unchecked:?}");
    for (name, path) in checked {
        let mut real = body(http.get(format!("{}/api/v1/{path}", s.ui)).send().await.unwrap()).await;
        if name == "library" {
            // The library the demo cuts its pages from: every page's rows as its items.
            real = json!({ "fields": real["fields"], "items": real["rows"], "failures": real["failures"] });
        }
        missing.extend(lacks(name, &real));
    }
    assert!(s.register(Viewing, None).await.status().is_success());
    let [(available, asked), (session, started)] = later;
    let real = body(http.get(format!("{}/api/v1/{asked}", s.ui)).send().await.unwrap()).await;
    missing.extend(lacks(available, &real));
    let item = json!({ "item": { "plugin": "acme", "media_type": "film", "item_id": "1" } });
    let real = body(http.post(format!("{}/api/v1/{started}", s.ui)).json(&item).send().await.unwrap()).await;
    assert_eq!(real["state"], "full");
    missing.extend(lacks(session, &real));
    assert!(missing.is_empty(), "the demo's fixtures lack fields the server answers with:\n{}", missing.join("\n"));
}

#[tokio::test]
async fn the_demos_own_storage_has_every_field_the_servers_has() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    let id = s.linked(&json!({})).await;
    assert!(s.rested().await["copied_at"].is_string());
    let copies = format!("my-data/storage/{id}/copies");
    let paths = ["my-data/storage", "my-data/storage/trouble", &copies];
    let mut missing = vec![];
    for (name, path) in OWN_STORAGE.into_iter().zip(paths) {
        missing.extend(lacks(name, &s.get(ADA, path).await));
    }
    assert!(missing.is_empty(), "the demo's fixtures lack fields the server answers with:\n{}", missing.join("\n"));
}

/// The demo's media types and contributions are what this server makes of
/// the demo's plugins (`plugins.json`, each its manifest: see
/// `.github/scripts/demo-files.mjs`), but for what the fixture says itself:
/// what turns on trust, and the plugins' datasets and reports, which the demo
/// has no rows for. `PALANTARR_WRITE_DEMO=1` writes them so.
#[tokio::test]
async fn the_demo_merges_its_plugins_as_the_server_does() {
    let s = Server::start(None, false).await;
    let Value::Array(plugins) = fixture("plugins") else { panic!("plugins.json is a list") };
    for p in plugins {
        let m: Manifest = serde_json::from_value(p).unwrap();
        let id = m.id.clone();
        assert!(s.register(common::Fixed(m), None).await.status().is_success(), "{id} didn't register");
    }
    let http = reqwest::Client::new();
    let mut differ = vec![];
    for (name, path, trust) in [
        ("media-types", "media-types", &[][..]),
        ("contributions", "contributions", &["in_app", "connect", "datasets", "reports"][..]),
    ] {
        let mut real: Value = http.get(format!("{}/api/v1/{path}", s.ui)).send().await.unwrap().json().await.unwrap();
        let have = fixture(name);
        for k in trust {
            real[*k] = have[*k].clone();
        }
        if real != have {
            if std::env::var_os("PALANTARR_WRITE_DEMO").is_some() {
                let file = format!("{}/../../web/assets/demo/{name}.json", env!("CARGO_MANIFEST_DIR"));
                std::fs::write(file, serde_json::to_string_pretty(&real).unwrap() + "\n").unwrap();
            } else {
                differ.push(name);
            }
        }
    }
    assert!(
        differ.is_empty(),
        "the demo's {differ:?} aren't what the server makes of plugins.json: PALANTARR_WRITE_DEMO=1 cargo test -p palantarr-server --test demo_fixtures"
    );
}
