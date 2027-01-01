//! A catalogue names its titles' covers as images of its own. Through a real
//! server, what each manager shows of such a title, found, wanted or on the
//! calendar, has one that loads. (A test file of its own: the managers'
//! folders come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CatalogueLookup, CatalogueResults, CatalogueTitle, ImageSize,
    Manifest, OfferedCapability, env_name, image_ref,
    runtime::{ImageResponse, Plugin, PluginError},
    testing::TempDir,
};
use palantarr_stack_tests::{Server, requests::Ui};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const TITLE: &str = "Lantern Weekly";
const COVER: &[u8] = b"\xFF\xD8\xFFits cover";

/// A catalogue of one title, of `media_type`.
struct Catalogue {
    media_type: &'static str,
}

impl Catalogue {
    fn title(&self) -> CatalogueTitle {
        CatalogueTitle {
            id: "42".into(),
            media_type: self.media_type.into(),
            title: TITLE.into(),
            year: Some(2026),
            release_date: Some("2026-12-15".into()),
            image: Some(image_ref("cover/42.jpg")),
            external_ids: [("cat".to_owned(), "42".to_owned())].into(),
            parts: serde_json::from_value(json!([{ "id": "s1", "label": "Season 1", "kind": "season", "number": 1,
                "parts": [{ "id": "s1e1", "label": "One", "kind": "episode", "number": 1, "released": "2026-12-15" }] }]))
            .unwrap(),
            ..Default::default()
        }
    }
}

#[async_trait]
impl Plugin for Catalogue {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "catalogue".into(),
            name: "Catalogue".into(),
            version: "0".into(),
            offers: ["catalogue.search", "catalogue.lookup", "artwork"]
                .map(|c| OfferedCapability::new(c).media_type(self.media_type))
                .into(),
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec!["cat".into()],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, _: Value) -> Result<Value, PluginError> {
        match capability {
            "catalogue.search" => Ok(json!(CatalogueResults { items: vec![self.title()] })),
            "catalogue.lookup" => Ok(json!(CatalogueLookup { item: Some(self.title()) })),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn artwork_resolve(&self, asked: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(asked.covers("cat", |id| Some(format!("cover/{id}.jpg"))))
    }

    async fn image(&self, reference: &str, _: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok((reference == "cover/42.jpg").then(|| ImageResponse::new("image/jpeg", COVER.to_vec())))
    }
}

/// The image of the catalogue's title wherever `plugin` gave it in `rows`,
/// `of` a screen, each as a browser loads it.
async fn load(ui: &Ui, plugin: &str, of: &str, rows: &Value) {
    let ours = |r: &&Value| r["plugin"] == plugin && r["title"].as_str().is_some_and(|t| t.starts_with(TITLE));
    let rows: Vec<&Value> = rows.as_array().unwrap().iter().filter(ours).collect();
    assert!(!rows.is_empty(), "{plugin} shows nothing {of}");
    for row in rows {
        let image = row["image"].as_str().unwrap_or_else(|| panic!("{plugin}, {of}: no image: {row}"));
        let path =
            image.strip_prefix("/api/v1/").unwrap_or_else(|| panic!("{plugin}, {of}: not the server's: {image}"));
        let r = ui.call(reqwest::Method::GET, path, ADA).send().await.unwrap();
        let status = r.status().as_u16();
        assert_eq!((status, r.bytes().await.unwrap().as_ref()), (200, COVER), "{plugin}, {of}: {image}");
    }
}

/// `manager`, beside a catalogue of its `media_type`: what it finds, what's
/// asked of it, and (with one of its own) its calendar.
async fn shows_covers<P: Plugin>(manager: P, media_type: &'static str, dated: bool) {
    let id = manager.manifest().id;
    let library = TempDir::new(&format!("{id}-covers"));
    // SAFETY: set before this manager (its only reader) starts.
    unsafe { std::env::set_var(env_name(&id, "libraryRoot"), library.path()) };
    let s = Server::start(None, true).await;
    s.serve(Catalogue { media_type }).await;
    s.run(Requests).await;
    s.run(manager).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);

    let (_, found) = ui.get("search?q=lantern", ADA).await;
    load(&ui, &id, "found", &found["results"]).await;

    let asked = json!({ "plugin": id, "media_type": media_type, "item_id": "42", "title": TITLE });
    let (status, made) = ui.post("plugins/palantarr-requests/app/requests", ADA, asked).await;
    assert_eq!(status, 200, "{made}");
    let (_, wanted) = ui.get("library/page?limit=500", ADA).await;
    load(&ui, &id, "wanted", &wanted["rows"]).await;

    if dated {
        let (_, calendar) = ui.get("calendar?start=2026-12-01&end=2026-12-31", ADA).await;
        load(&ui, &id, "on the calendar", &calendar["entries"]).await;
    }
}

#[tokio::test]
async fn a_films() {
    shows_covers(palantarr_plugin_palantarr_movies::Movies::default(), "movie", true).await;
}

#[tokio::test]
async fn a_series() {
    shows_covers(palantarr_plugin_palantarr_tv::Tv::default(), "series", true).await;
}

#[tokio::test]
async fn a_comics() {
    shows_covers(palantarr_plugin_palantarr_comics::Comics::default(), "comic", true).await;
}

#[tokio::test]
async fn a_games() {
    shows_covers(palantarr_plugin_palantarr_games::Games::default(), "game", true).await;
}

#[tokio::test]
async fn a_wish() {
    // Its calendar is of what's grabbed: its own tests'.
    shows_covers(palantarr_plugin_palantarr_wanted::Wanted::default(), "file", false).await;
}
