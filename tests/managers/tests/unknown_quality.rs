//! A file on disk whose quality its name doesn't say, through a real server
//! and the real quality plugin: it isn't known to be below its profile's
//! cutoff, so no manager downloads it again on its own. (A test file of its
//! own: the managers' folders come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use palantarr_sdk::{
    CatalogueExport, ExportedFile, ExportedTitle, Manifest, OfferedCapability, env_name,
    runtime::{Plugin, PluginError},
    testing::TempDir,
};
use palantarr_stack_tests::{
    Server,
    managers::{Feeds, release},
};
use serde_json::{Value, json};

/// Sets `manager`'s library and downloads folders to new ones.
fn folders(manager: &str) -> (TempDir, TempDir) {
    let (library, downloads) = (TempDir::new(&format!("{manager}-lib")), TempDir::new(&format!("{manager}-dl")));
    // SAFETY: set before this manager (their only reader) starts; each
    // test's manager reads its own.
    unsafe {
        std::env::set_var(env_name(manager, "libraryRoot"), library.path());
        std::env::set_var(env_name(manager, "downloadsRoot"), downloads.path());
    }
    (library, downloads)
}

async fn post(base: &str, plugin: &str, path: &str, body: Value) -> Value {
    let url = format!("{base}/api/v1/plugins/{plugin}/app/{path}");
    let r = reqwest::Client::new().post(url).json(&body).send().await.unwrap();
    let status = r.status();
    let answer: Value = r.json().await.unwrap_or(Value::Null);
    assert!(status.is_success(), "{plugin} {path}: {status} {answer}");
    answer
}

#[tokio::test]
async fn a_scanned_episode_of_no_known_quality_is_not_searched_again() {
    let (library, _downloads) = folders("palantarr-tv");
    let season = library.path().join("Some Show (2020)").join("Season 01");
    std::fs::create_dir_all(&season).unwrap();
    std::fs::write(season.join("Some Show - S01E01.mkv"), b"episode").unwrap();
    let feeds = Feeds { releases: vec![release("Some.Show.S01E01.1080p.WEB-DL.x264-GRP")], ..Default::default() };
    let s = Server::start(None, false).await;
    s.run(palantarr_plugin_palantarr_quality::Quality).await;
    s.run(palantarr_plugin_palantarr_tv::Tv::default()).await;
    s.serve(feeds.clone()).await;

    let scanned = post(&s.ui, "palantarr-tv", "scan", json!({})).await;
    assert_eq!(scanned["total"], 1, "{scanned}");
    let r = reqwest::get(format!("{}/api/v1/plugins/palantarr-tv/app/series", s.ui)).await.unwrap();
    let series: Value = r.json().await.unwrap();
    let id = series["series"][0]["id"].as_str().unwrap().to_owned();
    let searched = post(&s.ui, "palantarr-tv", "search", json!({ "item_id": id })).await;
    assert_eq!(searched["grabbed"], json!([]), "{searched}");
    assert_eq!(feeds.handed(), Vec::<String>::new());
}

/// Exports one monitored film whose file names no quality.
struct Exporter;

#[async_trait]
impl Plugin for Exporter {
    fn manifest(&self) -> Manifest {
        Manifest {
            offers: vec![OfferedCapability::new("catalogue.export").media_type("movie")],
            ..Manifest::new("other-films", "Other films", "0")
        }
    }

    async fn handle_capability(&self, capability: &str, _: Value) -> Result<Value, PluginError> {
        if capability != "catalogue.export" {
            return Err(PluginError::Unsupported);
        }
        let film = ExportedTitle {
            title: "Some Film".into(),
            year: Some(1999),
            external_ids: [("tmdb".to_owned(), "603".to_owned())].into(),
            monitored: true,
            folder: Some("Some Film (1999)".into()),
            file: Some(ExportedFile { path: "Some Film (1999).mkv".into(), ..Default::default() }),
            ..Default::default()
        };
        Ok(json!(CatalogueExport { titles: vec![film] }))
    }
}

#[tokio::test]
async fn an_imported_film_of_no_known_quality_is_not_searched_again() {
    let (library, _downloads) = folders("palantarr-movies");
    let folder = library.path().join("Some Film (1999)");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Some Film (1999).mkv"), b"film").unwrap();
    let feeds = Feeds { releases: vec![release("Some.Film.1999.1080p.WEB-DL.x264-GRP")], ..Default::default() };
    let s = Server::start(None, false).await;
    s.run(palantarr_plugin_palantarr_quality::Quality).await;
    s.run(palantarr_plugin_palantarr_movies::Movies::default()).await;
    s.serve(Exporter).await;
    s.serve(feeds.clone()).await;

    let imported = post(&s.ui, "palantarr-movies", "import", json!({})).await;
    assert_eq!(imported["created"], 1, "{imported}");
    let searched = post(&s.ui, "palantarr-movies", "search-wanted", json!({})).await;
    assert_eq!(feeds.handed(), Vec::<String>::new(), "{searched}");
}
