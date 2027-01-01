//! The Inbox's choice across identifiers, through a real server: each file
//! asked only of the identifiers reading its kind, their candidates ranked
//! together, a close rival of another type left to a person, and a pick
//! imported by the plugin that named it; a catalogue searched, of the
//! types something imports, for a file none of them names. The
//! identifiers and the catalogue are fakes. (A test file of its own: the
//! plugins' settings come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use palantarr_plugin_inbox::Inbox;
use palantarr_sdk::{
    Candidate, CatalogueResults, CatalogueTitle, Download, DownloadImported, Identified, IdentifiedItem,
    IdentifyRequest, Manifest, MediaType, OfferedCapability, env_name,
    runtime::{Plugin, PluginError},
    testing::TempDir,
};
use palantarr_stack_tests::{Server, requests::Ui};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";

/// An identifier of `media_type` reading files of `kinds`: what it names,
/// by a word in the file's name and how sure; what it was asked about and
/// handed to import.
#[derive(Clone)]
struct Identifier {
    id: &'static str,
    media_type: &'static str,
    kinds: &'static [&'static str],
    names: &'static [(&'static str, &'static str, u8)],
    asked: Arc<Mutex<Vec<String>>>,
    imported: Arc<Mutex<Vec<Download>>>,
}

impl Identifier {
    fn new(
        id: &'static str,
        media_type: &'static str,
        kinds: &'static [&'static str],
        names: &'static [(&'static str, &'static str, u8)],
    ) -> Self {
        Identifier { id, media_type, kinds, names, asked: Default::default(), imported: Default::default() }
    }

    fn asked(&self) -> Vec<String> {
        let mut asked = self.asked.lock().unwrap().clone();
        asked.sort();
        asked
    }
}

#[async_trait]
impl Plugin for Identifier {
    fn manifest(&self) -> Manifest {
        let identify = self.kinds.iter().fold(OfferedCapability::new("identify"), |o, k| o.tag(*k));
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "0".into(),
            media_types: vec![MediaType::new(self.media_type, self.media_type)],
            offers: vec![identify, OfferedCapability::new("download.import")],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        let bad = |e: serde_json::Error| PluginError::BadRequest(e.to_string());
        match capability {
            "identify" => {
                let asked: IdentifyRequest = serde_json::from_value(payload).map_err(bad)?;
                let mut items = vec![];
                for i in asked.items {
                    assert_eq!(i.media_type, None, "asked blind");
                    self.asked.lock().unwrap().push(i.name.clone());
                    let candidates = self
                        .names
                        .iter()
                        .filter(|(word, _, _)| i.name.contains(word))
                        .map(|(_, title, confidence)| Candidate {
                            media_type: self.media_type.into(),
                            title: (*title).into(),
                            confidence: *confidence,
                            ..Default::default()
                        })
                        .collect();
                    items.push(IdentifiedItem { key: i.key, candidates });
                }
                Ok(json!(Identified { items }))
            }
            "download.import" => {
                let d: Download = serde_json::from_value(payload).map_err(bad)?;
                let title = d.identified.as_ref().map(|c| c.title.clone()).unwrap_or_default();
                self.imported.lock().unwrap().push(d);
                Ok(json!(DownloadImported { item_id: "1".into(), title }))
            }
            _ => Err(PluginError::Unsupported),
        }
    }
}

/// A catalogue of series that also names books, which nothing imports.
struct Catalogue;

#[async_trait]
impl Plugin for Catalogue {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "catalogue".into(),
            name: "catalogue".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("series", "series"), MediaType::new("book", "book")],
            offers: vec![OfferedCapability::new("catalogue.search").media_type("series")],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, _: Value) -> Result<Value, PluginError> {
        match capability {
            "catalogue.search" => Ok(json!(CatalogueResults {
                items: vec![CatalogueTitle {
                    id: "2316".into(),
                    media_type: "series".into(),
                    title: "The Office".into(),
                    year: Some(2005),
                    image: Some("plugin-image:poster/2316".into()),
                    external_ids: [("cat".to_owned(), "2316".to_owned())].into(),
                    ..Default::default()
                }],
            })),
            _ => Err(PluginError::Unsupported),
        }
    }
}

/// The waiting file called `name`.
fn named<'a>(files: &'a Value, name: &str) -> Option<&'a Value> {
    files["files"].as_array()?.iter().find(|f| f["name"] == name)
}

#[tokio::test]
async fn each_file_is_asked_of_its_kinds_identifiers_ranked_together_and_imported_by_the_one_picked() {
    let inbox = TempDir::new("inbox-choice");
    for name in ["Heat.mkv", "The.Office.mkv", "README", "notes.txt"] {
        std::fs::write(inbox.path().join(name), name).unwrap();
    }
    // SAFETY: set before any plugin (its only reader) starts.
    unsafe { std::env::set_var(env_name("inbox", "folder"), inbox.path()) };
    let films = Identifier::new("films", "movie", &["mkv"], &[("Heat", "Heat", 80)]);
    let shows = Identifier::new("shows", "series", &["mkv"], &[("Heat", "Heat", 70), ("Office", "The Office", 90)]);
    let comics = Identifier::new("comics", "comic", &["cbz"], &[("README", "Readme", 90)]);
    let s = Server::start(None, true).await;
    for identifier in [&films, &shows, &comics] {
        s.serve(identifier.clone()).await;
    }
    s.serve(Catalogue).await;
    s.run(Inbox::default()).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);

    let (status, scanned) = ui.post("plugins/inbox/app/scan", ADA, json!({})).await;
    assert_eq!(status, 200, "{scanned}");
    assert_eq!((scanned["identified"].as_u64(), scanned["waiting"].as_u64()), (Some(3), Some(3)), "{scanned}");
    // Asked only of those reading its kind; one of no kind, of everyone;
    // one of a kind nothing reads, of no one.
    assert_eq!(films.asked(), ["Heat.mkv", "README", "The.Office.mkv"]);
    assert_eq!(shows.asked(), ["Heat.mkv", "README", "The.Office.mkv"]);
    assert_eq!(comics.asked(), ["README"]);

    let (_, files) = ui.get("plugins/inbox/app/files", ADA).await;
    assert!(named(&files, "notes.txt").is_none(), "{files}");
    let heat = named(&files, "Heat.mkv").unwrap_or_else(|| panic!("{files}"));
    let ranked: Vec<_> =
        heat["candidates"].as_array().unwrap().iter().map(|c| (c["plugin"].clone(), c["confidence"].clone())).collect();
    assert_eq!(ranked, [(json!("films"), json!(80)), (json!("shows"), json!(70))]);
    assert_eq!(heat["asks"], "it reads as movie Heat or series Heat");
    let office = named(&files, "The.Office.mkv").unwrap();
    assert!(office.get("asks").is_none(), "settled: {office}");
    assert_eq!(named(&files, "README").unwrap()["candidates"][0]["media_type"], "comic");

    // The person picks the series: only the plugin that named it imports it,
    // as that candidate.
    let id = heat["id"].as_str().unwrap();
    let (status, after) =
        ui.post(&format!("plugins/inbox/app/files/{id}/import"), ADA, json!({ "candidate": 1 })).await;
    assert_eq!(status, 200, "{after}");
    assert_eq!(
        (after["state"].as_str(), after["outcome"].as_str()),
        (Some("imported"), Some("imported by shows as Heat"))
    );
    assert!(films.imported.lock().unwrap().is_empty());
    let handed = shows.imported.lock().unwrap().clone();
    assert_eq!(handed.len(), 1);
    let picked = handed[0].identified.clone().unwrap();
    assert_eq!((picked.media_type.as_str(), picked.title.as_str()), ("series", "Heat"));
    assert_eq!(handed[0].path.as_deref(), Some(inbox.path().join("Heat.mkv").to_string_lossy().as_ref()));

    // Left alone, it's no longer waiting; scanned again, nothing's asked twice.
    let readme = named(&files, "README").unwrap()["id"].as_str().unwrap().to_owned();
    assert_eq!(ui.post(&format!("plugins/inbox/app/files/{readme}/ignore"), ADA, json!({})).await.0, 200);
    let (_, files) = ui.get("plugins/inbox/app/files", ADA).await;
    let left: Vec<_> = files["files"].as_array().unwrap().iter().map(|f| f["name"].clone()).collect();
    assert_eq!(left, [json!("The.Office.mkv")]);

    // None of its candidates right, a person searches a catalogue: of the
    // types something imports, for one a catalogue has.
    let (status, types) = ui.get("plugins/inbox/app/types", ADA).await;
    assert_eq!(status, 200, "{types}");
    let mut ids: Vec<_> = types["types"].as_array().unwrap().iter().map(|t| t["id"].clone()).collect();
    ids.sort_by_key(ToString::to_string);
    assert_eq!(ids, [json!("comic"), json!("movie"), json!("series")], "no book: nothing imports it");
    let (_, none) = ui.post("plugins/inbox/app/search", ADA, json!({ "media_type": "movie", "query": "Office" })).await;
    assert_eq!((none["items"].clone(), none["reason"].as_str()), (json!([]), Some("no catalogue searches movie")));
    let (status, found) =
        ui.post("plugins/inbox/app/search", ADA, json!({ "media_type": "series", "query": "Office" })).await;
    assert_eq!(status, 200, "{found}");
    let title = &found["items"][0];
    assert_eq!((title["plugin"].as_str(), title["title"].as_str()), (Some("catalogue"), Some("The Office")));
    // Relayed under the inbox, so its framed screen may show it.
    assert_eq!(title["image"], "/api/v1/plugins/inbox/images/relay/catalogue.search/series/catalogue/poster/2316");
    let office = named(&files, "The.Office.mkv").unwrap()["id"].as_str().unwrap().to_owned();
    let pick = json!({ "media_type": "series", "title": "The Office", "year": 2005, "external_ids": title["external_ids"], "parts": ["s1e1"] });
    let (status, after) =
        ui.post(&format!("plugins/inbox/app/files/{office}/import"), ADA, json!({ "pick": pick })).await;
    assert_eq!(status, 200, "{after}");
    assert_eq!(after["outcome"], "imported by shows as The Office", "{after}");
    let handed = shows.imported.lock().unwrap().last().cloned().unwrap();
    let picked = handed.identified.unwrap();
    assert_eq!(
        (picked.title.as_str(), picked.year, picked.parts.as_slice()),
        ("The Office", Some(2005), &["s1e1".to_owned()][..])
    );
    assert_eq!(picked.external_ids, [("cat".to_owned(), "2316".to_owned())].into());
    let (_, again) = ui.post("plugins/inbox/app/scan", ADA, json!({})).await;
    assert_eq!(again["identified"], 0, "{again}");
    assert_eq!(comics.asked().len(), 1);

    // What a person imported, as a corpus case.
    let (_, cases) = ui.get("plugins/inbox/app/cases", ADA).await;
    assert_eq!(cases[0]["claim"], json!({ "media_type": "series", "title": "Heat", "min_confidence": 0 }), "{cases}");
}
