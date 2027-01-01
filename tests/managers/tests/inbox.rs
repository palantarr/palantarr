//! Blind identification across the real managers, through a real server:
//! the Inbox's cross-type corpus (`plugins/inbox/tests/blind_corpus.json`,
//! "these facts, this winner"), each case a file dropped in the inbox
//! folder and the best of every manager's candidates held to its claim,
//! with a catalogue knowing a film and a series; then a film imported by
//! Movies as its best candidate. (A test file of its own: the plugins'
//! settings come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use palantarr_plugin_inbox::Inbox;
use palantarr_plugin_palantarr_comics::Comics;
use palantarr_plugin_palantarr_games::Games;
use palantarr_plugin_palantarr_movies::Movies;
use palantarr_plugin_palantarr_quality::Quality;
use palantarr_plugin_palantarr_tv::Tv;
use palantarr_sdk::{
    Candidate, CatalogueResults, CatalogueSearchRequest, CatalogueTitle, IdentifiedItem, IdentifyCase, Manifest,
    OfferedCapability, env_name,
    runtime::{Plugin, PluginError},
    testing::TempDir,
};
use palantarr_stack_tests::{Server, requests::Ui};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";

/// A catalogue of two titles: searched, it answers those of the type asked
/// whose title holds the query.
struct Catalogue;

#[async_trait]
impl Plugin for Catalogue {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "catalogue".into(),
            name: "Catalogue".into(),
            version: "0".into(),
            offers: vec![OfferedCapability::new("catalogue.search")],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        if capability != "catalogue.search" {
            return Err(PluginError::Unsupported);
        }
        let asked = CatalogueSearchRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        let title = |id: &str, media_type: &str, title: &str, year: Option<i32>| CatalogueTitle {
            id: id.into(),
            media_type: media_type.into(),
            title: title.into(),
            year,
            external_ids: [(if media_type == "movie" { "tmdb" } else { "tvdb" }.to_owned(), id.to_owned())].into(),
            ..Default::default()
        };
        let known = [title("949", "movie", "Heat", Some(1995)), title("81189", "series", "Some Show", Some(2008))];
        let items = known
            .into_iter()
            .filter(|t| asked.media_type.as_deref().is_none_or(|m| m == t.media_type))
            .filter(|t| t.title.to_lowercase().contains(&asked.query.to_lowercase()))
            .collect();
        Ok(json!(CatalogueResults { items }))
    }
}

#[tokio::test]
async fn files_of_no_known_type_are_named_by_the_best_of_every_manager_and_imported_as_picked() {
    let (inbox, media) = (TempDir::new("inbox-blind"), TempDir::new("inbox-media"));
    let cases: Vec<IdentifyCase> =
        serde_json::from_str(include_str!("../../../plugins/inbox/tests/blind_corpus.json")).unwrap();
    for case in &cases {
        let at = inbox.path().join(case.facts.path.as_deref().unwrap_or(&case.facts.name));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, case.case.as_bytes()).unwrap();
    }
    // SAFETY: set before any plugin (their only readers) starts.
    unsafe {
        std::env::set_var(env_name("inbox", "folder"), inbox.path());
        for (plugin, folder) in [
            ("palantarr-movies", "movies"),
            ("palantarr-tv", "tv"),
            ("palantarr-comics", "comics"),
            ("palantarr-games", "games"),
        ] {
            for (setting, kind) in
                [("libraryRoot", "library"), ("downloadsRoot", "downloads"), ("recycleDir", "recycle")]
            {
                std::env::set_var(env_name(plugin, setting), media.path().join(kind).join(folder));
            }
        }
    }
    let s = Server::start(None, true).await;
    s.run(Quality).await;
    s.serve(Catalogue).await;
    s.run(Movies::default()).await;
    s.run(Tv::default()).await;
    s.run(Comics::default()).await;
    s.run(Games::default()).await;
    s.run(Inbox::default()).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);
    let (status, scanned) = ui.post("plugins/inbox/app/scan", ADA, json!({})).await;
    assert_eq!(status, 200, "{scanned}");
    let (_, files) = ui.get("plugins/inbox/app/files", ADA).await;
    let files = files["files"].as_array().cloned().unwrap_or_default();

    let mut wrong = vec![];
    for case in &cases {
        let name = case.facts.path.as_deref().unwrap_or(&case.facts.name);
        let Some(file) = files.iter().find(|f| f["name"] == name) else {
            wrong.push(format!("{}: not in the inbox", case.case));
            continue;
        };
        let candidates: Vec<Candidate> = file["candidates"].as_array().unwrap().iter().map(candidate).collect();
        let answer = IdentifiedItem { key: case.facts.key.clone(), candidates };
        if let Err(e) = case.check(&answer) {
            wrong.push(format!("{e}\n  answered {file}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {} cases wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));

    // The film, as its best candidate: Movies files it.
    let heat = files.iter().find(|f| f["name"] == "Heat.1995.1080p.BluRay.x264-GRP.mkv").unwrap();
    let id = heat["id"].as_str().unwrap();
    let (status, after) = ui.post(&format!("plugins/inbox/app/files/{id}/import"), ADA, json!({})).await;
    assert_eq!(status, 200, "{after}");
    assert_eq!(after["outcome"], "imported by palantarr-movies as Heat", "{after}");
    let (_, library) = ui.get("library/page?limit=500", ADA).await;
    let films: Vec<_> =
        library["rows"].as_array().unwrap().iter().filter(|i| i["plugin"] == "palantarr-movies").collect();
    assert_eq!(films.len(), 1, "{library}");
    assert_eq!(films[0]["title"], "Heat");
    let placed = media.path().join("library/movies/Heat (1995)");
    assert_eq!(std::fs::read_dir(&placed).map(|d| d.count()).unwrap_or(0), 1, "{}", placed.display());
}

/// A candidate as the Inbox lists it (its plugin beside it).
fn candidate(v: &Value) -> Candidate {
    serde_json::from_value(v.clone()).unwrap()
}
