//! The Inbox against a fake server: what settles itself imported when set
//! to, an identifier failing kept and asked again, a file gone from the
//! folder forgotten, and a catalogue searched for what none of a file's
//! candidates is.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_plugin_inbox::{Config, Inbox, State};
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, Candidate, CatalogueResults, CatalogueSearchRequest, CatalogueTitle, Download,
    DownloadImported, Failure, FileTag, FileTags, FileTagsRequest, Identified, IdentifiedItem, IdentifyRequest,
    ImageSize, TaggedFile,
    runtime::Plugin as _,
    testing::{FakeServer, TempDir},
};
use serde_json::json;

/// Answers `identify` with a film for every file, `sure` how sure, and
/// `download.import` with its title; with `failing`, identify fails. No
/// assistant answers `llm`.
fn identifier(server: &FakeServer, sure: u8, failing: bool) {
    server.answer_broker(move |req| {
        let answer = match req.capability.as_str() {
            // No assistant, and no plugin that says what files are: nothing answers.
            "llm" | "file.tags" => return Ok(BrokerResponse::default()),
            "identify" if failing => {
                return Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("films", "timed out")] });
            }
            "identify" => {
                let asked: IdentifyRequest = serde_json::from_value(req.payload.clone()).unwrap();
                let items = asked
                    .items
                    .into_iter()
                    .map(|i| IdentifiedItem {
                        key: i.key,
                        candidates: vec![Candidate {
                            media_type: "movie".into(),
                            title: "Heat".into(),
                            confidence: sure,
                            ..Default::default()
                        }],
                    })
                    .collect();
                json!(Identified { items })
            }
            "download.import" => {
                let d: Download = serde_json::from_value(req.payload.clone()).unwrap();
                assert_eq!(req.plugin.as_deref(), Some("films"));
                json!(DownloadImported { item_id: "heat".into(), title: d.identified.unwrap().title })
            }
            other => panic!("not asked: {other}"),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "films".into(), payload: answer }], failures: vec![] })
    });
}

fn config(folder: &TempDir, import_settled: bool) -> Config {
    Config { folder: folder.path().to_string_lossy().into_owned(), import_settled }
}

#[tokio::test]
async fn what_settles_itself_is_imported_when_set_to_and_what_doesnt_waits() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let folder = TempDir::new("inbox-settled");
            std::fs::write(folder.path().join("Heat.1995.mkv"), b"heat").unwrap();
            let inbox = Inbox::default();

            identifier(&server, 50, false);
            let scanned = inbox.scan_with(&config(&folder, true)).await.unwrap();
            assert_eq!((scanned.identified, scanned.imported, scanned.waiting), (1, 0, 1));
            assert_eq!(inbox.waiting().await.unwrap()[0].asks.as_deref(), Some("not sure: movie Heat at 50"));

            // Changed, it's asked again, and now sure.
            std::fs::write(folder.path().join("Heat.1995.mkv"), b"heat, the whole film").unwrap();
            identifier(&server, 80, false);
            let scanned = inbox.scan_with(&config(&folder, true)).await.unwrap();
            assert_eq!((scanned.identified, scanned.imported, scanned.waiting), (1, 1, 0));
            let f = &inbox.files.list().await.unwrap()[0];
            assert_eq!((f.state, f.outcome.as_deref()), (State::Imported, Some("imported by films as Heat")));
            assert!(inbox.waiting().await.unwrap().is_empty());
        })
        .await;
}

#[tokio::test]
async fn an_identifier_that_fails_is_said_and_asked_again_and_a_file_gone_is_forgotten() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let folder = TempDir::new("inbox-failing");
            let file = folder.path().join("Heat.1995.mkv");
            std::fs::write(&file, b"heat").unwrap();
            let inbox = Inbox::default();

            identifier(&server, 80, true);
            inbox.scan_with(&config(&folder, false)).await.unwrap();
            let waiting = inbox.waiting().await.unwrap();
            assert_eq!(waiting[0].asks.as_deref(), Some("no identifier answered"));
            assert_eq!(waiting[0].unanswered, ["films: timed out"]);

            identifier(&server, 80, false);
            let scanned = inbox.scan_with(&config(&folder, false)).await.unwrap();
            assert_eq!(scanned.identified, 1);
            let waiting = inbox.waiting().await.unwrap();
            assert_eq!((waiting[0].asks.as_deref(), waiting[0].unanswered.len()), (None, 0));

            std::fs::remove_file(&file).unwrap();
            inbox.scan_with(&config(&folder, false)).await.unwrap();
            assert!(inbox.files.list().await.unwrap().is_empty());
        })
        .await;
}

#[tokio::test]
async fn an_identifiers_unreadable_answer_is_said_and_asked_again() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| match req.capability.as_str() {
        "identify" => Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "films".into(), payload: json!("not an answer") }],
            failures: vec![],
        }),
        _ => Ok(BrokerResponse::default()),
    });
    server
        .within(async {
            let folder = TempDir::new("inbox-unreadable");
            std::fs::write(folder.path().join("Heat.1995.mkv"), b"heat").unwrap();
            let inbox = Inbox::default();

            inbox.scan_with(&config(&folder, false)).await.unwrap();
            let waiting = inbox.waiting().await.unwrap();
            assert_eq!(waiting[0].asks.as_deref(), Some("no identifier answered"));
            assert_eq!(waiting[0].unanswered.len(), 1, "{:?}", waiting[0].unanswered);
            assert!(waiting[0].unanswered[0].starts_with("films: unreadable answer"), "{:?}", waiting[0].unanswered);

            // Asked again, though unchanged.
            identifier(&server, 80, false);
            assert_eq!(inbox.scan_with(&config(&folder, false)).await.unwrap().identified, 1);
        })
        .await;
}

#[tokio::test]
async fn an_import_a_manager_doubts_waits_here_and_goes_back_to_it_as_picked() {
    use palantarr_sdk::{DownloadReview, ReviewHeld, runtime::Plugin};
    let server = FakeServer::start().await;
    server
        .within(async {
            let (folder, downloads) = (TempDir::new("inbox-held"), TempDir::new("inbox-held-downloads"));
            let file = downloads.path().join("Toy.Story.1995.mkv");
            std::fs::write(&file, b"film").unwrap();
            let inbox = Inbox::default();
            let candidate = |title: &str, confidence| Candidate {
                media_type: "movie".into(),
                title: title.into(),
                confidence,
                ..Default::default()
            };
            let review = DownloadReview {
                importer: "films".into(),
                path: file.to_string_lossy().into_owned(),
                size_bytes: Some(4),
                candidates: vec![candidate("Toy Story", 55), candidate("Heat", 0)],
                asks: "it reads as Toy Story (1995)".into(),
                withdrawn: false,
            };
            let held = inbox.handle_capability("download.review", json!(review)).await.unwrap();
            assert_eq!(serde_json::from_value::<ReviewHeld>(held).unwrap(), ReviewHeld { held: true });
            let waiting = inbox.waiting().await.unwrap();
            assert_eq!(waiting.len(), 1);
            let f = &waiting[0];
            assert_eq!(
                (f.name.as_str(), f.asks.as_deref()),
                ("Toy.Story.1995.mkv", Some("it reads as Toy Story (1995)"))
            );
            let offered: Vec<_> =
                f.candidates.iter().map(|o| (o.plugin.as_str(), o.candidate.title.as_str())).collect();
            assert_eq!(offered, [("films", "Toy Story"), ("films", "Heat")]);

            // Outside the folder, a scan keeps it while it's there.
            identifier(&server, 80, false);
            inbox.scan_with(&config(&folder, false)).await.unwrap();
            assert_eq!(inbox.waiting().await.unwrap().len(), 1);

            // A person's pick goes back to the manager that asked.
            let id = f.id.clone();
            let filed = inbox.import(&id, Some(1)).await.unwrap();
            assert_eq!((filed.state, filed.outcome.as_deref()), (State::Imported, Some("imported by films as Heat")));

            // Asked again of a file a person settled, it stays as they said.
            let held = inbox.handle_capability("download.review", json!(review)).await.unwrap();
            assert_eq!(serde_json::from_value::<ReviewHeld>(held).unwrap(), ReviewHeld { held: true });
            assert!(inbox.waiting().await.unwrap().is_empty());

            // Gone from where it was, it's forgotten.
            std::fs::remove_file(&file).unwrap();
            inbox.scan_with(&config(&folder, false)).await.unwrap();
            assert!(inbox.files.list().await.unwrap().is_empty());
        })
        .await;
}

#[tokio::test]
async fn what_a_manager_asked_and_takes_back_goes_unless_a_person_acted_on_it() {
    use palantarr_sdk::{DownloadReview, ReviewHeld, runtime::Plugin};
    let server = FakeServer::start().await;
    server
        .within(async {
            let library = TempDir::new("inbox-withdrawn");
            let inbox = Inbox::default();
            let review = async |importer: &str, name: &str, withdrawn: bool| {
                let file = library.path().join(name);
                std::fs::write(&file, b"film").unwrap();
                let named = Candidate { media_type: "movie".into(), title: name.into(), ..Default::default() };
                let asked = DownloadReview {
                    importer: importer.into(),
                    path: file.to_string_lossy().into_owned(),
                    candidates: if withdrawn { vec![] } else { vec![named] },
                    withdrawn,
                    ..Default::default()
                };
                let held = inbox.handle_capability("download.review", json!(asked)).await.unwrap();
                serde_json::from_value::<ReviewHeld>(held).unwrap().held
            };
            let kept = async || {
                let mut kept: Vec<_> =
                    inbox.files.list().await.unwrap().into_iter().map(|f| (f.name, f.state)).collect();
                kept.sort_by(|a, b| a.0.cmp(&b.0));
                kept
            };
            for name in ["ignored.mkv", "refused.mkv", "untouched.mkv"] {
                assert!(review("films", name, false).await);
            }
            let id = |name: &str| palantarr_manager::path::id(&library.path().join(name).to_string_lossy());
            inbox.ignore(&id("ignored.mkv")).await.unwrap();
            // Nothing imports it: it waits on, and says what came of it.
            let refused = inbox.import(&id("refused.mkv"), None).await.unwrap();
            assert_eq!(refused.state, State::Waiting);

            // Another manager's question isn't its to take back.
            assert!(!review("shows", "untouched.mkv", true).await);
            assert_eq!(kept().await.len(), 3);

            for name in ["ignored.mkv", "refused.mkv", "untouched.mkv", "never-asked.mkv"] {
                assert!(!review("films", name, true).await);
                assert!(library.path().join(name).is_file(), "{name} is left where it is");
            }
            assert_eq!(kept().await, [("ignored.mkv".into(), State::Ignored), ("refused.mkv".into(), State::Waiting)]);
        })
        .await;
}

/// What an importer was handed: the plugin it was sent to, and the download.
type Handed = std::sync::Arc<std::sync::Mutex<Vec<(Option<String>, Download)>>>;

/// Answers `catalogue.search` from `catalogue` (with `items` for a search
/// of `media_type`, nothing offering it for another) and `download.import`
/// from `importer`, handing what it's given to `imported`.
fn catalogue_and_importer(server: &FakeServer, media_type: &'static str, items: Vec<CatalogueTitle>, imported: Handed) {
    server.answer_broker(move |req| {
        let (plugin, answer) = match req.capability.as_str() {
            "catalogue.search" => {
                let asked: CatalogueSearchRequest = serde_json::from_value(req.payload.clone()).unwrap();
                assert_eq!(asked.media_type, req.media_type, "asked for the type it's routed by");
                if req.media_type.as_deref() != Some(media_type) {
                    return Ok(BrokerResponse::default());
                }
                let found: Vec<_> = items.iter().filter(|t| t.title.contains(&asked.query)).cloned().collect();
                ("catalogue", json!(CatalogueResults { items: found }))
            }
            "download.import" => {
                let d: Download = serde_json::from_value(req.payload.clone()).unwrap();
                let title = d.identified.as_ref().unwrap().title.clone();
                imported.lock().unwrap().push((req.plugin.clone(), d));
                ("films", json!(DownloadImported { item_id: "1".into(), title }))
            }
            other => panic!("not asked: {other}"),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: plugin.into(), payload: answer }], failures: vec![] })
    });
}

#[tokio::test]
async fn a_catalogue_search_lists_the_types_titles_and_a_pick_is_imported_as_that_title() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let folder = TempDir::new("inbox-search");
            std::fs::write(folder.path().join("IMG_0423.mp4"), b"film").unwrap();
            let inbox = Inbox::default();
            identifier(&server, 50, true);
            inbox.scan_with(&config(&folder, false)).await.unwrap();
            let id = inbox.waiting().await.unwrap()[0].id.clone();

            let heat = CatalogueTitle {
                id: "949".into(),
                media_type: "movie".into(),
                title: "Heat".into(),
                year: Some(1995),
                overview: Some("A crew and a detective.".into()),
                image: Some("plugin-image:poster/949".into()),
                external_ids: [("cat".to_owned(), "949".to_owned())].into(),
                ..Default::default()
            };
            let imported = Handed::default();
            catalogue_and_importer(&server, "movie", vec![heat.clone()], imported.clone());

            // The catalogue's titles for the type asked, from whichever
            // catalogue answered, its image the inbox's own (a screen in a
            // frame shows only its own plugin's), read from the catalogue
            // through the server.
            let found = inbox.search("movie", "Heat").await.unwrap();
            assert_eq!(found.reason, None);
            assert_eq!(found.items.len(), 1);
            let title = &found.items[0];
            assert_eq!((title.plugin.as_str(), title.title.title.as_str()), ("catalogue", "Heat"));
            let cover = "relay/catalogue.search/movie/catalogue/poster/949";
            assert_eq!(title.title.image.as_deref(), Some(format!("/api/v1/plugins/inbox/images/{cover}").as_str()));
            server.image("catalogue", "poster/949", "image/jpeg", b"heat");
            let image = inbox.image(cover, ImageSize::Card).await.unwrap().unwrap();
            assert_eq!((image.content_type.as_str(), image.body.as_slice()), ("image/jpeg", b"heat".as_slice()));

            // Picked, it goes to whatever imports the type, identified as it.
            let pick = Candidate {
                media_type: "movie".into(),
                title: "Heat".into(),
                year: Some(1995),
                external_ids: heat.external_ids.clone(),
                ..Default::default()
            };
            let filed = inbox.import_picked(&id, pick).await.unwrap();
            assert_eq!((filed.state, filed.outcome.as_deref()), (State::Imported, Some("imported by films as Heat")));
            let handed = imported.lock().unwrap().clone();
            assert_eq!(handed.len(), 1);
            let (plugin, d) = &handed[0];
            assert_eq!((plugin.as_deref(), d.media_type.as_deref()), (None, Some("movie")));
            let identified = d.identified.as_ref().unwrap();
            assert_eq!((identified.title.as_str(), identified.year), ("Heat", Some(1995)));
            assert_eq!(identified.external_ids, heat.external_ids);
            assert_eq!(filed.filed.as_ref().map(|o| o.plugin.as_str()), Some("films"));
        })
        .await;
}

#[tokio::test]
async fn no_catalogue_for_a_type_is_an_empty_answer_with_a_reason() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let inbox = Inbox::default();
            // Nothing offers it: the broker answers no one.
            let found = inbox.search("comic", "Saga").await.unwrap();
            assert!(found.items.is_empty());
            assert_eq!(found.reason.as_deref(), Some("no catalogue searches comic"));

            // Every catalogue failing, or the broker refusing, is said too.
            server.answer_broker(|_| {
                Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("catalogue", "timed out")] })
            });
            let found = inbox.search("comic", "Saga").await.unwrap();
            assert_eq!((found.items.len(), found.reason.as_deref()), (0, Some("catalogue: timed out")));
            server.answer_broker(|_| Err("not approved".into()));
            let found = inbox.search("comic", "Saga").await.unwrap();
            assert!(found.reason.is_some_and(|r| r.contains("not approved")));
        })
        .await;
}

/// A file is asked about as what it's said to hold, whatever its name says;
/// with none to say, as its name does.
#[tokio::test]
async fn a_misnamed_file_is_asked_of_the_identifiers_of_what_it_holds() {
    let server = FakeServer::start().await;
    let folder = TempDir::new("inbox-misnamed");
    for file in ["Heat.1995.txt", "Ronin.1998.mkv", "untitled"] {
        std::fs::write(folder.path().join(file), file).unwrap();
    }
    for (said, kinds) in [
        // The untitled one is said to be nothing that's sure.
        (true, [None, Some("mkv"), Some("mkv")]),
        (false, [None, Some("mkv"), Some("txt")]),
    ] {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let heard = asked.clone();
        server.answer_broker(move |req| {
            if req.capability == "identify" {
                let items = serde_json::from_value::<IdentifyRequest>(req.payload.clone()).unwrap().items;
                heard.lock().unwrap().extend(items.into_iter().map(|i| (i.name, req.tag.clone())));
            }
            if req.capability != "file.tags" || !said {
                return Ok(BrokerResponse::default());
            }
            let files = serde_json::from_value::<FileTagsRequest>(req.payload.clone()).unwrap().files.into_iter();
            let files = files.map(|f| TaggedFile {
                tags: vec![FileTag::new("format", "mkv", if f.name == "untitled" { 20 } else { 95 }, "its header")],
                key: f.key,
                unread: None,
            });
            let payload = json!(FileTags { files: files.collect() });
            Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "says".into(), payload }], failures: vec![] })
        });
        server.within(Inbox::default().scan_with(&config(&folder, false))).await.unwrap();
        let mut asked = asked.lock().unwrap().clone();
        asked.sort_by(|a, b| b.0.cmp(&a.0));
        assert_eq!(asked.iter().map(|(_, kind)| kind.as_deref()).collect::<Vec<_>>(), kinds, "{asked:?}");
    }
}

/// The folder is walked on a blocking thread, not the runtime's.
#[test]
fn the_folder_is_walked_off_the_runtime() {
    use std::sync::atomic::Ordering::SeqCst;
    let folder = TempDir::new("inbox-blocking");
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    let (before, after) = rt.block_on(async {
        let server = FakeServer::start().await;
        let before = started.load(SeqCst);
        server.within(Inbox::default().scan_with(&config(&folder, false))).await.unwrap();
        (before, started.load(SeqCst))
    });
    assert!(after > before, "{after} threads started by the scan, {before} before");
}
