//! A manager's store, history and catalogue mapping.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::{History, catalogue_item};
use palantarr_sdk::testing::FakeServer;
use serde_json::json;

/// Things a scan can't do for one title take turns: each is said once,
/// until something else happens to it.
#[tokio::test]
async fn failures_that_take_turns_are_each_said_once() {
    FakeServer::serving(async {
        let h = History::default();
        for _ in 0..3 {
            h.record_failure("Alpha", "Couldn't import a".into()).await;
            h.record_failure("Alpha", "Couldn't import b".into()).await;
            h.once("held", "Alpha", "Waiting for a person: c".into()).await;
        }
        assert_eq!(h.list().await.unwrap().len(), 3);
        h.append("grabbed", "Alpha", None, None).await;
        h.record_failure("Alpha", "Couldn't import a".into()).await;
        assert_eq!(h.list().await.unwrap().len(), 5);
    })
    .await;
}

#[tokio::test]
async fn history_is_newest_first_and_a_repeated_failure_is_said_once() {
    FakeServer::serving(async {
        let h = History::default();
        h.append("grabbed", "Alpha", Some("1080p".into()), None).await;
        h.record_failure("Alpha", "no release found".into()).await;
        h.record_failure("Alpha", "no release found".into()).await;
        let all = h.list().await.unwrap();
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!((all[0].event_type.as_str(), all[0].details.as_deref()), ("failed", Some("no release found")));
        assert_eq!((all[1].event_type.as_str(), all[1].quality.as_deref()), ("grabbed", Some("1080p")));
        // A clone is the same history.
        h.clone().append("imported", "Beta", None, None).await;
        assert_eq!(h.list().await.unwrap().len(), 3);
        // At once, the same title twice: both kept.
        h.append("imported", "Gamma", None, None).await;
        h.append("imported", "Gamma", None, None).await;
        assert_eq!(h.list().await.unwrap().len(), 5);
    })
    .await;
}

#[tokio::test]
async fn a_history_that_cant_be_read_is_an_error_not_an_empty_one() {
    use palantarr_sdk::HistoryRequest;
    let server = FakeServer::start().await;
    server
        .within(async {
            let h = History::default();
            h.append("grabbed", "Alpha", None, None).await;
            server.fail_store(Some("disk full"));
            assert!(h.list().await.is_err());
            assert!(h.answer("film", &HistoryRequest::default()).await.is_err());
        })
        .await;
}

#[tokio::test]
async fn a_failure_isnt_recorded_again_when_the_history_cant_be_read() {
    use palantarr_sdk::runtime::Expect;
    let server = FakeServer::start().await;
    server
        .within(async {
            let h = History::default();
            // An entry that isn't one: Alpha's history can't be read.
            let store = palantarr_manager::served().unwrap().store();
            store.put("history", "bad", &json!({ "title": "Alpha" }), Expect::Any).await.unwrap().unwrap();
            h.record_failure("Alpha", "Search failed: down".into()).await;
            h.record_failure("Alpha", "Search failed: down".into()).await;
            let written = store.list_all::<serde_json::Value>("history", "", None).await.unwrap();
            assert_eq!(written.len(), 1, "{written:?}");
        })
        .await;
}

#[test]
fn a_catalogue_answer_reads_as_an_item_of_the_managers_type() {
    let title = |v| serde_json::from_value(v).unwrap();
    let item = catalogue_item(
        title(
            json!({ "id": "42", "media_type": "", "title": " Alpha ", "year": 2026, "genres": ["Drama"], "rating": 7.5,
                 "external_ids": { "tmdb": "42" }, "subtitle": "2026" }),
        ),
        "film",
    )
    .unwrap();
    assert_eq!((item.id.as_str(), item.media_type.as_str(), item.title.as_str()), ("42", "film", "Alpha"));
    assert_eq!(item.fields["genre"], json!(["Drama"]));
    assert_eq!(item.external_ids["tmdb"], "42");
    assert!(catalogue_item(title(json!({ "id": "", "media_type": "film", "title": "x" })), "film").is_none());
}

#[test]
fn an_arrived_file_is_announced_with_its_folder() {
    use palantarr_manager::arrived;
    use palantarr_sdk::events::ArrivedFile;

    let m = arrived("Arrival", "Films/Arrival (2016)/Arrival.mkv");
    assert_eq!(m.dir.as_deref(), Some("Films/Arrival (2016)"));
    assert_eq!(m.files, [ArrivedFile { path: "Films/Arrival (2016)/Arrival.mkv".into(), ..Default::default() }]);
    assert_eq!(arrived("Loose", "Loose.mkv").dir, None, "no folder of its own");
}

#[test]
fn an_arrival_is_named_under_the_media_root_by_its_librarys_own_folder() {
    use palantarr_manager::{arrived, in_media_root};

    // Each manager's library is a folder of the media root: what arrived in
    // it is named from there, so a sidecar is written beside its file.
    for (library, file, dir, path) in [
        (
            "/media/library/films",
            "Driftmoor (1903)/Driftmoor (1903) [480p].mp4",
            "films/Driftmoor (1903)",
            "films/Driftmoor (1903)/Driftmoor (1903) [480p].mp4",
        ),
        ("/media/library/comics/", "Inkwell/Inkwell #2.cbr", "comics/Inkwell", "comics/Inkwell/Inkwell #2.cbr"),
        (
            "/data/media/games",
            "gb/Lobster (2021)/Lobster.zip",
            "games/gb/Lobster (2021)",
            "games/gb/Lobster (2021)/Lobster.zip",
        ),
    ] {
        let m = in_media_root(library, arrived("A title", file));
        assert_eq!(m.dir.as_deref(), Some(dir), "{library}");
        assert_eq!(m.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), [path], "{library}");
    }
    let loose = in_media_root("/media/library/films", arrived("Loose", "Loose.mkv"));
    assert_eq!((loose.dir, loose.files[0].path.as_str()), (None, "films/Loose.mkv"), "still no folder of its own");
}

#[test]
fn a_finished_download_and_its_progress_are_read_alike_by_every_manager() {
    use palantarr_manager::{download_for, finished, queue_item, queued, release_names};
    use palantarr_sdk::{
        BrokerAnswer, BrokerResponse, Download, DownloadQueue,
        events::{DOWNLOAD_COMPLETED, DOWNLOAD_FAILED},
    };

    let d = |id: &str, title: &str, media_type: Option<&str>, item_id: Option<&str>| Download {
        id: id.into(),
        title: title.into(),
        status: "downloading".into(),
        progress: 40.0,
        media_type: media_type.map(str::to_owned),
        item_id: item_id.map(str::to_owned),
        path: Some(format!("/downloads/{title}")),
        ..Default::default()
    };
    let heard = |kind: &str, dl: &Download| dl.event(kind).stamped("1".into(), "a-client");

    // Finished: ours, by its media type or, saying none, by the category it
    // was filed under; not another's, nor one saying neither, nor a failure.
    let ours = d("h1", "Arrival.2016.1080p", Some("film"), Some("42"));
    let filed = |category: Option<&str>| Download { category: category.map(str::to_owned), ..d("h2", "x", None, None) };
    assert_eq!(
        finished(&heard(DOWNLOAD_COMPLETED, &ours), "film", "movies").unwrap().path.as_deref(),
        Some("/downloads/Arrival.2016.1080p")
    );
    assert!(finished(&heard(DOWNLOAD_COMPLETED, &filed(Some("movies"))), "film", "movies").is_some());
    assert!(finished(&heard(DOWNLOAD_COMPLETED, &filed(Some("tv"))), "film", "movies").is_none());
    assert!(finished(&heard(DOWNLOAD_COMPLETED, &filed(None)), "film", "movies").is_none(), "no one's");
    assert!(finished(&heard(DOWNLOAD_COMPLETED, &d("h3", "x", Some("song"), Some("1"))), "film", "movies").is_none());
    assert!(finished(&heard(DOWNLOAD_FAILED, &ours), "film", "movies").is_none());

    // What it is, by the names it goes by: its path's last part, then the client's.
    let names = |path: Option<&str>, title: &str| {
        let dl = Download { path: path.map(str::to_owned), ..d("h4", title, None, None) };
        release_names(&dl).map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(names(Some("/downloads/Some.Film.2001-GRP/"), "Some Film"), ["Some.Film.2001-GRP", "Some Film"]);
    assert_eq!(names(Some(r"D:\dl\Film.mkv"), " "), ["Film.mkv"]);
    assert_eq!(names(None, "Some.Film.2001-GRP"), ["Some.Film.2001-GRP"]);

    // In progress: every client's queue, ours by type or by category.
    let answers = BrokerResponse {
        answers: vec![
            BrokerAnswer {
                plugin: "torrents".into(),
                payload: serde_json::to_value(DownloadQueue {
                    items: vec![ours, d("h3", "Song", Some("song"), Some("1"))],
                })
                .unwrap(),
            },
            BrokerAnswer {
                plugin: "usenet".into(),
                payload: serde_json::to_value(DownloadQueue {
                    items: vec![
                        Download { category: Some("movies".into()), ..d("n1", "Dune.2021.2160p", None, None) },
                        d("n2", "Unfiled", None, None),
                    ],
                })
                .unwrap(),
            },
        ],
        ..Default::default()
    };
    let downloads = queued(&answers, "film", "movies").unwrap();
    assert_eq!(downloads.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["h1", "n1"]);
    // Its row says which of whose it is; one for a title with none, nothing.
    let row = queue_item("film", "42", "Dune", true, &downloads, |_| false);
    assert_eq!(
        (row.id.as_str(), row.client.as_deref(), row.client_id.as_deref()),
        ("42", Some("torrents"), Some("h1"))
    );
    let row = queue_item("film", "7", "Arrival", true, &downloads, |_| false);
    assert_eq!((row.client, row.client_id), (None, None));
    // An answer that isn't a queue: beside others, they're the queue; alone,
    // a failure, not an empty queue.
    let odd = BrokerAnswer { plugin: "odd".into(), payload: json!("not a queue") };
    let mut beside = answers;
    beside.answers.push(odd.clone());
    assert_eq!(queued(&beside, "film", "movies").unwrap().len(), 2);
    let alone = BrokerResponse { answers: vec![odd], ..Default::default() };
    let why = queued(&alone, "film", "movies").unwrap_err();
    assert!(why.starts_with("odd: unreadable queue"), "{why}");
    // A title's own download, by its id, or else by its name.
    assert_eq!(download_for(&downloads, "42", |_| false).map(|d| d.id.as_str()), Some("h1"));
    assert_eq!(download_for(&downloads, "7", |name| name.starts_with("Dune")).map(|d| d.id.as_str()), Some("n1"));
    assert_eq!(download_for(&downloads, "7", |_| false), None);
}

#[tokio::test]
async fn a_managers_downloads_are_the_queue_its_media_type_reaches() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse};

    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        assert_eq!((asked.capability.as_str(), asked.media_type.as_deref()), ("queue", Some("film")));
        assert!(asked.payload.is_null(), "every download, those not saying what they're for too");
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer {
                plugin: "a-client".into(),
                payload: json!({ "items": [
                    { "id": "1", "title": "Arrival", "status": "downloading", "media_type": "film" },
                    { "id": "2", "title": "Filed", "status": "downloading", "category": "movies" },
                    { "id": "3", "title": "Episode", "status": "downloading", "media_type": "tv" },
                    { "id": "4", "title": "Unsaid", "status": "downloading" },
                ] }),
            }],
            failures: vec![],
        })
    });
    let got = server.within(palantarr_manager::downloads("film", "movies")).await.unwrap();
    let need = palantarr_manager::downloads_need("film");
    assert_eq!((need.capability.as_str(), need.media_types.as_slice()), ("queue", ["film".to_owned()].as_slice()));
    assert_eq!(got.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["1", "2"]);

    // No client answering for one that failed, or none asked, is a failure,
    // not an empty queue; none offering it is nothing being fetched.
    server.answer_broker(|_| {
        Ok(BrokerResponse { answers: vec![], failures: vec![palantarr_sdk::Failure::new("a-client", "refused")] })
    });
    let why = server.within(palantarr_manager::downloads("film", "movies")).await.unwrap_err().to_string();
    assert!(why.contains("refused"), "{why}");
    server.answer_broker(|_| Err("broker down".into()));
    assert!(server.within(palantarr_manager::downloads("film", "movies")).await.is_err());
    assert!(palantarr_manager::downloads("film", "movies").await.is_err(), "unregistered");
    server.answer_broker(|_| Ok(BrokerResponse::default()));
    assert!(server.within(palantarr_manager::downloads("film", "movies")).await.unwrap().is_empty());
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Shelf {
    id: String,
    name: String,
}

impl palantarr_manager::Keyed for Shelf {
    const COLLECTION: &'static str = "shelves";
    fn key(&self) -> &str {
        &self.id
    }
}

#[tokio::test]
async fn a_collection_is_kept_in_the_servers_store_and_failing_or_unregistered_is_an_error() {
    use palantarr_manager::Collection;
    let shelf = |id: &str| Shelf { id: id.into(), name: id.to_uppercase() };
    let c = Collection::<Shelf>::default();
    let server = FakeServer::start().await;
    server
        .within(async {
            c.put(&shelf("b")).await.unwrap();
            c.put(&shelf("a")).await.unwrap();
            let mut all = c.list().await.unwrap();
            all.sort_by(|x, y| x.id.cmp(&y.id));
            assert_eq!(all, [shelf("a"), shelf("b")]);
            assert_eq!(c.get("a").await.unwrap(), Some(shelf("a")));
            assert!(c.delete("a").await.unwrap());
            assert!(!c.delete("a").await.unwrap());
            assert_eq!(c.get("a").await.unwrap(), None);
            server.fail_store(Some("disk full"));
            assert!(c.list().await.is_err());
            assert!(c.get("b").await.is_err());
            assert!(c.put(&shelf("c")).await.is_err());
        })
        .await;
    assert!(c.list().await.is_err(), "unregistered");
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Ledger {
    id: String,
    note: String,
    updated_at: String,
}

impl palantarr_manager::Keyed for Ledger {
    const COLLECTION: &'static str = "ledgers";
    fn key(&self) -> &str {
        &self.id
    }
    fn stamp_mut(&mut self) -> Option<&mut String> {
        Some(&mut self.updated_at)
    }
}

#[tokio::test]
async fn a_record_kept_as_it_was_but_for_its_stamp_isnt_written_again() {
    use palantarr_manager::{Collection, testing::versions};
    let ledger = |note: &str, at: &str| Ledger { id: "l".into(), note: note.into(), updated_at: at.into() };
    let c = Collection::<Ledger>::default();
    FakeServer::serving(async {
        let mut kept = c.list().await.unwrap();
        assert!(c.keep(&mut kept, ledger("first", "then")).await.unwrap(), "new");
        assert!(!c.keep(&mut kept, ledger("first", "now")).await.unwrap(), "only its stamp differs");
        assert_eq!(versions::<Ledger>().await, [("l".to_owned(), 1)].into());
        assert!(c.keep(&mut kept, ledger("second", "then")).await.unwrap(), "changed");
        assert_eq!(versions::<Ledger>().await, [("l".to_owned(), 2)].into());
        let stored = c.get("l").await.unwrap().unwrap();
        assert_eq!(stored.note, "second");
        assert_ne!(stored.updated_at, "then", "stamped as written");
        assert_eq!(kept, [stored], "kept as written");
    })
    .await;
}

#[tokio::test]
async fn a_managers_search_and_hand_off_ask_for_its_media_type_and_say_why_not() {
    use palantarr_manager::{hand_off, indexer_search, joined};
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure, IndexerSearchRequest, Release};
    let server = FakeServer::start().await;
    let release = Release {
        title: "Arrival.2016.1080p".into(),
        download_url: Some("https://idx/a.nzb".into()),
        protocol: "nzb".into(),
        ..Default::default()
    };
    let failure = |plugin: &str, error: &str| Failure::new(plugin, error);
    let (r, f) = (release.clone(), failure("idx-b", "timed out"));
    server.answer_broker(move |asked| {
        assert_eq!(asked.media_type.as_deref(), Some("film"));
        Ok(match asked.capability.as_str() {
            "indexer.search" => {
                assert_eq!(asked.payload["media_type"], "film");
                assert_eq!(asked.payload["query"], "Arrival");
                BrokerResponse {
                    answers: vec![BrokerAnswer { plugin: "idx-a".into(), payload: json!({ "results": [r] }) }],
                    failures: vec![f.clone()],
                }
            }
            "download.submit" if asked.tag.as_deref() == Some("nzb") => {
                assert_eq!(asked.payload["media_type"], "film");
                assert_eq!(asked.payload["url"], "https://idx/a.nzb");
                assert_eq!(asked.payload["name"], "Arrival.2016.1080p");
                assert_eq!(asked.payload["item_id"], "arrival");
                assert_eq!(asked.payload["category"], "films");
                assert_eq!(asked.payload["quality"], "1080p");
                BrokerResponse {
                    answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
                    failures: vec![],
                }
            }
            _ => BrokerResponse::default(),
        })
    });
    let host = server.host();
    let asked = IndexerSearchRequest { query: "Arrival".into(), ..Default::default() };
    let (found, failures) = indexer_search(&host, "film", asked).await.unwrap();
    assert_eq!(found, std::slice::from_ref(&release));
    assert!(joined(&failures).starts_with("idx-b: timed out (backing off until "), "{failures:?}");
    assert_eq!(joined(&[failure("a", "x"), failure("b", "y")]), "a: x; b: y");

    let handed = hand_off(&host, "film", &release, "arrival", "films", Some("1080p".into()), None).await.unwrap();
    assert_eq!(handed, "https://idx/a.nzb");
    let torrent = Release { protocol: "torrent".into(), ..release.clone() };
    let why = hand_off(&host, "film", &torrent, "arrival", "films", None, None).await.unwrap_err();
    assert_eq!(why, "Couldn't hand off Arrival.2016.1080p: no download client for torrent");
    let nothing = Release { download_url: None, ..release };
    let why = hand_off(&host, "film", &nothing, "arrival", "films", None, None).await.unwrap_err();
    assert_eq!(why, "Couldn't hand off Arrival.2016.1080p: it has nothing to fetch");
}

#[test]
fn a_managers_storage_is_a_library_folder_sharing_a_filesystem_with_its_downloads() {
    use palantarr_manager::check_storage;
    use palantarr_manager::remote::{Mapping, RemotePaths};
    use palantarr_sdk::testing::TempDir;
    let tmp = TempDir::new("manager-storage");
    let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
    std::fs::create_dir_all(&dl).unwrap();
    let (lib_s, dl_s) = (lib.to_string_lossy().into_owned(), dl.to_string_lossy().into_owned());
    let none = RemotePaths::default();
    let ready = check_storage(&lib_s, &dl_s, &none);
    assert!(ready.ok, "{}", ready.message);
    assert!(lib.is_dir(), "a fresh install's library folder is made");

    // Missing folders above it are made too, on a volume that's there.
    let deeper = tmp.path().join("media").join("library").join("movies");
    assert!(check_storage(&deeper.to_string_lossy(), &dl_s, &none).ok);
    assert!(deeper.is_dir());

    // Nothing of it there but the filesystem's root: its volume isn't mounted.
    let unmounted = format!("/palantarr-unmounted-{}/library/movies", std::process::id());
    let gone = check_storage(&unmounted, &dl_s, &none);
    assert!(!gone.ok && gone.message.contains("is its volume mounted?"), "{}", gone.message);
    assert!(!std::path::Path::new(&unmounted).exists());

    // A file where it should be isn't a library.
    let file = tmp.path().join("a-file");
    std::fs::write(&file, b"").unwrap();
    let not_dir = check_storage(&file.to_string_lossy(), &dl_s, &none);
    assert!(!not_dir.ok && not_dir.message.contains("libraryRoot"), "{}", not_dir.message);

    // A remote path mapping's local folder must be there.
    let gone = tmp.path().join("client-downloads");
    let mapped = |local: &std::path::Path| {
        RemotePaths::new(vec![Mapping {
            client: "a-client".into(),
            remote: "/downloads".into(),
            local: local.to_string_lossy().into_owned(),
        }])
    };
    let unmapped = check_storage(&lib_s, &dl_s, &mapped(&gone));
    assert!(!unmapped.ok && unmapped.message.contains("a-client's `/downloads` maps to"), "{}", unmapped.message);
    assert!(check_storage(&lib_s, &dl_s, &mapped(&dl)).ok);
}

#[test]
fn a_slug_is_lowercase_dashes_cut_to_length_or_the_fallback() {
    use palantarr_manager::slug;
    assert_eq!(slug("The Matrix: Reloaded!", 40, "movie"), "the-matrix--reloaded");
    assert_eq!(slug("Abcdefgh", 4, "x"), "abcd");
    assert_eq!(slug("!!!", 40, "game"), "game");
}

#[tokio::test]
async fn a_removed_titles_files_are_recycled_and_its_removal_recorded_and_announced() {
    use palantarr_manager::testing::recycle;
    use palantarr_sdk::{TitleRemoved, testing::TempDir};

    let (lib, bin) = (TempDir::new("manager-remove-lib"), TempDir::new("manager-remove-bin"));
    std::fs::create_dir_all(lib.path().join("Alpha")).unwrap();
    std::fs::write(lib.path().join("Alpha/a.mkv"), b"a").unwrap();
    let (root, recycle_dir) = (lib.path().to_str().unwrap(), bin.path().to_str().unwrap());

    // Only what's there moves; a path out of the library is refused.
    let moved = recycle(root, recycle_dir, &["Alpha/a.mkv".into(), "Alpha/gone.mkv".into()]).await.unwrap();
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert!(!lib.path().join("Alpha/a.mkv").exists() && std::path::Path::new(&moved[0]).is_file());
    assert!(recycle(root, recycle_dir, &["../elsewhere.mkv".into()]).await.is_err());

    let server = FakeServer::start().await;
    let h = History::default();
    let gone =
        TitleRemoved { item_id: "alpha".into(), title: "Alpha".into(), recycled: moved.clone(), ..Default::default() };
    let answer = server.within(h.removed("film", Some("1080p".into()), true, gone)).await;
    assert!(answer.deleted_files && answer.recycled == moved, "{answer:?}");
    let part =
        TitleRemoved { item_id: "beta".into(), title: "Beta".into(), part: Some("S01".into()), ..Default::default() };
    let answer = server.within(h.removed("film", None, false, part)).await;
    assert!(!answer.deleted_files, "{answer:?}");

    let history = server.within(h.list()).await.unwrap();
    let said = |title: &str| history.iter().find(|e| e.title == title).cloned().unwrap();
    let (alpha, beta) = (said("Alpha"), said("Beta"));
    assert_eq!((alpha.event_type.as_str(), alpha.quality.as_deref()), ("deleted", Some("1080p")));
    assert_eq!(alpha.details, Some(format!("Recycled to {}", moved[0])));
    assert_eq!(beta.details.as_deref(), Some("Removed part S01"));
    let events = server.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!((events[0].kind.as_str(), events[0].item_id.as_deref()), ("media.removed", Some("alpha")));
    assert_eq!(events[0].payload["delete_files"], true);
    assert_eq!(events[1].payload["part"], "S01");
}

/// `from` placed as `template` says in the library `root`, `recycle`
/// beside it, for a title that's the only one.
async fn place(
    root: &std::path::Path,
    template: &str,
    ctx: &palantarr_file_ops::TemplateContext,
    from: &std::path::Path,
) -> Result<palantarr_manager::Placed, palantarr_sdk::runtime::PluginError> {
    let (library, bin) = (root.to_string_lossy(), root.with_file_name("recycle"));
    let shelves = palantarr_manager::Shelves { library_root: &library, recycle_dir: &bin.to_string_lossy() };
    let placing = palantarr_manager::Placing { shelves, template, ctx, from };
    placing.place(&History::default(), "Alpha", |_| async { Ok(None) }).await
}

#[tokio::test]
async fn an_imported_file_is_placed_where_its_template_says_and_never_outside_the_library() {
    use palantarr_file_ops::TemplateContext;
    use palantarr_sdk::testing::TempDir;

    let (lib, dl) = (TempDir::new("manager-place-lib"), TempDir::new("manager-place-dl"));
    let root = lib.path().join("Library");
    let src = dl.path().join("alpha.2026.mkv");
    std::fs::write(&src, b"alpha").unwrap();
    let ctx = TemplateContext::new().with("title", "Alpha").with("ext", "mkv");

    // The library folder is made if it's missing; placing again replaces.
    let placed = place(&root, "{title}/{title}.{ext}", &ctx, &src).await.unwrap();
    assert_eq!((placed.path.as_str(), placed.size_bytes), ("Alpha/Alpha.mkv", Some(5)));
    assert_eq!(std::fs::read(root.join("Alpha/Alpha.mkv")).unwrap(), b"alpha");
    let better = dl.path().join("alpha.2026.v2.mkv");
    std::fs::write(&better, b"alpha v2").unwrap();
    let again = place(&root, "{title}/{title}.{ext}", &ctx, &better).await.unwrap();
    assert_eq!(again.size_bytes, Some(8));
    assert_eq!(std::fs::read(again.recycled.unwrap()).unwrap(), b"alpha");

    assert!(place(&root, "../{title}.{ext}", &ctx, &src).await.is_err());
}

#[tokio::test]
async fn a_template_naming_a_placeholder_there_isnt_places_nothing_and_says_which_there_are() {
    use palantarr_file_ops::TemplateContext;
    use palantarr_sdk::testing::TempDir;

    let dir = TempDir::new("manager-place-unknown");
    let (root, src) = (dir.path().join("Library"), dir.path().join("alpha.mkv"));
    std::fs::write(&src, b"alpha").unwrap();
    let ctx = TemplateContext::new().with("title", "Alpha").with("ext", "mkv");
    let why = place(&root, "{titel}/{title}.{ext}", &ctx, &src).await.unwrap_err().to_string();
    assert!(why.contains("renameTemplate: {titel} isn't one of its placeholders: {ext}, {title}"), "{why}");
    assert!(src.is_file() && !root.exists());
}

#[tokio::test]
async fn a_wanted_search_counts_each_title_searched_grabbed_or_skipped_and_stops_at_an_error() {
    use palantarr_manager::search_each;
    use palantarr_sdk::runtime::PluginError;

    let summary = search_each(["a", "b", "c"], |t| async move { Ok(t != "b") }).await.unwrap();
    assert_eq!((summary.searched, summary.grabbed, summary.skipped), (3, 2, 1));
    assert_eq!(summary.said("wanted film(s)"), "Searched 3 wanted film(s), grabbed 2, skipped 1.");
    assert_eq!(serde_json::to_value(&summary).unwrap(), json!({ "searched": 3, "grabbed": 2, "skipped": 1 }));

    let failed = search_each(["a", "b"], |t| async move {
        if t == "b" { Err(PluginError::Upstream("store".into())) } else { Ok(true) }
    });
    assert!(failed.await.is_err());
}

#[tokio::test]
async fn quality_is_asked_once_for_each_profile_and_quality_on_hand() {
    use palantarr_manager::Judge;
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, ReleaseScoreRequest, ReleaseScores, testing::FakeServer};
    use std::sync::{Arc, Mutex};

    let server = FakeServer::start().await;
    let asked: Arc<Mutex<Vec<ReleaseScoreRequest>>> = Arc::default();
    let seen = asked.clone();
    server.answer_broker(move |r| {
        assert_eq!(r.capability, "release.score");
        let req: ReleaseScoreRequest = serde_json::from_value(r.payload.clone()).unwrap();
        let answer = ReleaseScores {
            profile: req.profile.clone().unwrap_or("default".into()).to_lowercase(),
            cutoff_met: req.have.as_deref() == Some("Bluray 1080p"),
            scores: vec![],
        };
        seen.lock().unwrap().push(req);
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "q".into(), payload: serde_json::to_value(answer).unwrap() }],
            failures: vec![],
        })
    });
    let mut judge = Judge::new("films");
    let got = server
        .within(async {
            [
                judge.cutoff(Some("HD"), Some("Bluray 1080p")).await.unwrap(),
                judge.cutoff(Some("HD"), Some("Bluray 1080p")).await.unwrap(),
                judge.cutoff(Some("HD"), Some("HDTV 720p")).await.unwrap(),
                judge.cutoff(None, None).await.unwrap(),
            ]
        })
        .await;
    assert_eq!(got, [("hd".into(), true), ("hd".into(), true), ("hd".into(), false), ("default".into(), false)]);
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 3, "the second is remembered");
    assert!(asked.iter().all(|r| r.media_type == "films" && r.releases.is_empty()));
}

#[tokio::test]
async fn without_a_quality_plugin_judging_says_so() {
    use palantarr_manager::Judge;
    use palantarr_sdk::{BrokerResponse, testing::FakeServer};

    let server = FakeServer::start().await;
    server.answer_broker(|_| Ok(BrokerResponse::default()));
    let err = server.within(Judge::new("films").cutoff(None, None)).await.unwrap_err();
    assert!(err.to_string().contains("release.score"), "{err}");
}

#[tokio::test]
async fn releases_are_judged_knowing_the_release_on_hand_and_taken_by_score() {
    use palantarr_manager::releases::{Look, judge};
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Release, ReleaseScore, ReleaseScoreRequest, ReleaseScores};
    use std::sync::{Arc, Mutex};

    let server = FakeServer::start().await;
    let asked: Arc<Mutex<Option<ReleaseScoreRequest>>> = Arc::default();
    let seen = asked.clone();
    server.answer_broker(move |r| {
        let req: ReleaseScoreRequest = serde_json::from_value(r.payload.clone()).unwrap();
        // The quality plugin's scores, a custom format's included.
        let scores = [345, 395].map(|score| ReleaseScore {
            accepted: true,
            score,
            quality: "WEB-DL 1080p".into(),
            reasons: vec![],
        });
        let answer = ReleaseScores { profile: "hd".into(), cutoff_met: false, scores: scores.to_vec() };
        *seen.lock().unwrap() = Some(req);
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "q".into(), payload: serde_json::to_value(answer).unwrap() }],
            failures: vec![],
        })
    });
    let mut grabs = palantarr_manager::Grabs::default();
    grabs.grabbed("Alpha.2001.1080p.WEB-DL.x264-GRP");
    grabs.arrived(None);
    let release = |title: &str| Release { title: title.into(), ..Default::default() };
    let looks = ["Alpha.2001.1080p.WEB-DL.x264-OTHER", "Alpha.2001.1080p.WEB-DL.HDR-GRP"]
        .map(|t| Look::of(&release(t), None))
        .to_vec();
    let judged = server.within(judge("films", Some("HD"), Some("WEB-DL 1080p"), &grabs, looks)).await.unwrap();
    assert_eq!(judged[0].candidate.title, "Alpha.2001.1080p.WEB-DL.HDR-GRP");
    let asked = asked.lock().unwrap().clone().unwrap();
    assert_eq!(asked.have.as_deref(), Some("WEB-DL 1080p"));
    assert_eq!(asked.have_release.as_deref(), Some("Alpha.2001.1080p.WEB-DL.x264-GRP"));
}

#[tokio::test]
async fn a_library_to_import_is_the_one_plugin_exporting_it_or_says_why_not() {
    use palantarr_manager::fetch_export;
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure, runtime::PluginError};

    let server = FakeServer::start().await;
    let answered = std::sync::Arc::new(std::sync::Mutex::new(BrokerResponse::default()));
    let reply = answered.clone();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    server.answer_broker(move |r| {
        seen.lock().unwrap().push((r.capability.clone(), r.plugin.clone(), r.media_type.clone(), r.payload.clone()));
        Ok(reply.lock().unwrap().clone())
    });
    let host = server.host();
    let answer =
        |plugin: &str| BrokerAnswer { plugin: plugin.into(), payload: json!({ "titles": [{ "title": "Alpha" }] }) };
    let set = |r: BrokerResponse| *answered.lock().unwrap() = r;

    set(BrokerResponse { answers: vec![answer("other")], failures: vec![] });
    let (from, export) = fetch_export(&host, "film", None, "films").await.unwrap();
    assert_eq!((from.as_str(), export.titles[0].title.as_str()), ("other", "Alpha"));
    let (capability, plugin, media_type, payload) = asked.lock().unwrap()[0].clone();
    assert_eq!((capability.as_str(), plugin, media_type.as_deref()), ("catalogue.export", None, Some("film")));
    assert_eq!(payload["media_type"], "film");

    let refused = |e: PluginError| match e {
        PluginError::BadRequest(m) => m,
        other => panic!("{other:?}"),
    };
    set(BrokerResponse { answers: vec![answer("a"), answer("b")], failures: vec![] });
    let why = refused(fetch_export(&host, "film", None, "films").await.unwrap_err());
    assert_eq!(why, "several plugins export films (a, b): name one in `from`");
    set(BrokerResponse::default());
    assert_eq!(refused(fetch_export(&host, "film", None, "films").await.unwrap_err()), "no plugin exports films");
    assert_eq!(refused(fetch_export(&host, "film", Some("x"), "films").await.unwrap_err()), "x doesn't export films");
    set(BrokerResponse { answers: vec![], failures: vec![Failure::new("x", "down")] });
    assert!(
        matches!(fetch_export(&host, "film", Some("x"), "films").await, Err(PluginError::Upstream(m)) if m == "x: down")
    );
    set(BrokerResponse { answers: vec![BrokerAnswer { plugin: "x".into(), payload: json!(3) }], failures: vec![] });
    assert!(matches!(fetch_export(&host, "film", None, "films").await, Err(PluginError::Upstream(_))));
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Book {
    id: String,
    title: String,
    genre: String,
    owned: bool,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    external_ids: std::collections::BTreeMap<String, String>,
}

impl palantarr_manager::Keyed for Book {
    const COLLECTION: &'static str = "books";
    fn key(&self) -> &str {
        &self.id
    }
}

impl palantarr_manager::Title for Book {
    fn to_item(&self) -> palantarr_sdk::Item {
        palantarr_sdk::Item {
            id: self.id.clone(),
            media_type: "book".into(),
            title: self.title.clone(),
            content_rating: palantarr_sdk::ContentRating::of(None, (self.genre == "Romance").then_some(18)),
            ..Default::default()
        }
    }
    fn external_ids(&self) -> &std::collections::BTreeMap<String, String> {
        &self.external_ids
    }
    fn in_library(&self) -> bool {
        self.owned
    }
    const WORDS: &'static [&'static str] = &["title", "genre"];
}

#[tokio::test]
async fn a_managers_search_and_items_are_the_catalogues_marked_by_its_library_or_else_its_own() {
    use palantarr_manager::Collection;
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure, SearchQuery};

    let book = |id: &str, title: &str, genre: &str, owned: bool| Book {
        id: id.into(),
        title: title.into(),
        genre: genre.into(),
        owned,
        external_ids: [("isbn".to_owned(), format!("isbn-{id}"))].into(),
    };
    let books = Collection::<Book>::default();
    let query = |q: &str, media_type: Option<&str>| SearchQuery { q: q.into(), media_type: media_type.map(Into::into) };
    let ids = |found: Vec<palantarr_sdk::SearchResult>| {
        found.into_iter().map(|r| (r.item.id, r.in_library)).collect::<Vec<_>>()
    };

    // With no catalogue, its own titles by any of their words.
    let server = FakeServer::start().await;
    server
        .within(async {
            books.put(&book("a", "Alpha", "Mystery", true)).await.unwrap();
            books.put(&book("b", "Beta", "Romance", false)).await.unwrap();
            let mut found = ids(books.search("book", &query(" mystery ", None)).await.unwrap());
            found.sort();
            assert_eq!(found, [("a".to_owned(), true)]);
            assert_eq!(
                ids(books.search("book", &query("beta", Some("book"))).await.unwrap()),
                [("b".to_owned(), false)]
            );
            assert!(books.search("book", &query("alpha", Some("film"))).await.unwrap().is_empty());
            assert!(books.search("book", &query("  ", None)).await.unwrap().is_empty());
            assert_eq!(books.item("book", "book", "a").await.unwrap().unwrap().title, "Alpha");
            assert_eq!(books.item("film", "book", "a").await.unwrap(), None);
            assert_eq!(books.item("book", "book", "zzz").await.unwrap(), None);
            // Its library is everything kept, by title.
            books.put(&book("c", "aardvark", "Nature", true)).await.unwrap();
            let library = |media_type: Option<&str>| {
                books.library("book", palantarr_sdk::LibraryQuery { media_type: media_type.map(Into::into) })
            };
            let titles: Vec<String> = library(None).await.unwrap().into_iter().map(|i| i.title).collect();
            assert_eq!(titles, ["aardvark", "Alpha", "Beta"]);
            // However many there are, past what the store gives at once.
            for n in 0..600 {
                books.put(&book(&format!("n{n:03}"), &format!("Zebra {:03}", 599 - n), "Nature", true)).await.unwrap();
            }
            let many = library(None).await.unwrap();
            assert_eq!((many.len(), many[3].id.as_str(), many[602].id.as_str()), (603, "n599", "n000"));
            assert!(library(Some("film")).await.unwrap().is_empty());
        })
        .await;

    // With one, its titles, in the library when one owned here shares an id.
    server.answer_broker(|r| {
        let payload = match r.capability.as_str() {
            "catalogue.search" => json!({ "items": [
                { "id": "9", "media_type": "book", "title": "Alpha", "external_ids": { "isbn": "isbn-a" } },
                { "id": "8", "media_type": "book", "title": "Beta", "external_ids": { "isbn": "isbn-b" } },
            ]}),
            _ => json!({ "item": { "id": "7", "media_type": "book", "title": "Gamma" } }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "cat".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let found = books.search("book", &query("a", None)).await.unwrap();
            let ages: Vec<_> = found.iter().map(|r| r.item.content_rating.as_ref().and_then(|c| c.min_age)).collect();
            assert_eq!(ages, [None, Some(18)], "one kept is rated as it is here");
            assert_eq!(ids(found), [("9".to_owned(), true), ("8".to_owned(), false)]);
            assert_eq!(books.item("book", "book", "7").await.unwrap().unwrap().title, "Gamma");
        })
        .await;

    // One kept without ids is the title its name alone says; two of the
    // name aren't guessed between.
    server
        .within(async {
            let unnamed = |id: &str, owned| Book { external_ids: Default::default(), ..book(id, "Alpha", "", owned) };
            books.delete("a").await.unwrap();
            books.put(&unnamed("scanned", true)).await.unwrap();
            let alpha = query("a", None);
            let search = || books.search("book", &alpha);
            assert_eq!(ids(search().await.unwrap()), [("9".to_owned(), true), ("8".to_owned(), false)]);
            books.put(&unnamed("scanned-2", true)).await.unwrap();
            assert_eq!(ids(search().await.unwrap())[0], ("9".to_owned(), false));
            books.put(&book("a", "Alpha", "Mystery", true)).await.unwrap();
        })
        .await;

    // A catalogue that failed, beside none that answered, is a failure: not
    // nothing found, nor the library's own.
    server
        .answer_broker(|_| Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("cat", "rate limited")] }));
    server
        .within(async {
            let why = books.search("book", &query("alpha", None)).await.unwrap_err().to_string();
            assert!(why.contains("rate limited"), "{why}");
            let why = books.item("book", "book", "7").await.unwrap_err().to_string();
            assert!(why.contains("rate limited"), "{why}");
            assert_eq!(books.item("book", "book", "a").await.unwrap().unwrap().title, "Alpha", "kept, not asked");
        })
        .await;
    server.answer_broker(|_| Err("broker down".into()));
    server
        .within(async {
            assert!(books.search("book", &query("alpha", None)).await.is_err());
            assert!(books.item("book", "book", "7").await.is_err());
        })
        .await;
}

#[test]
fn a_managers_folders_are_its_settings_or_under_media_by_its_name() {
    use palantarr_manager::Folders;
    use palantarr_sdk::Resolved;

    let declared = Folders::settings("films", "film");
    let ids: Vec<&str> = declared.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["libraryRoot", "downloadsRoot", "recycleDir", "remotePathMappings"]);
    assert_eq!(declared[0].default, Some(json!("/media/library/films")));
    assert!(declared[2].description.as_deref().unwrap().contains("film files"));

    let stored = [("downloadsRoot".to_owned(), json!("/data/in "))].into();
    let f = Folders::read(&Resolved::from_env("manager-folders-test", &declared, &stored), "films");
    assert_eq!(f.library_root, "/media/library/films");
    assert_eq!(f.downloads_root, "/data/in");
    assert_eq!(f.recycle_dir, "/media/recycle/films");
    assert_eq!(f.remote_paths, Default::default());
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Reel {
    id: String,
    title: String,
    genre: Option<String>,
    profile: String,
    external_ids: std::collections::BTreeMap<String, String>,
}

impl palantarr_manager::Keyed for Reel {
    const COLLECTION: &'static str = "reels";
    fn key(&self) -> &str {
        &self.id
    }
}

impl palantarr_manager::Title for Reel {
    fn to_item(&self) -> palantarr_sdk::Item {
        palantarr_sdk::Item {
            id: self.id.clone(),
            media_type: "reel".into(),
            title: self.title.clone(),
            ..Default::default()
        }
    }
    fn external_ids(&self) -> &std::collections::BTreeMap<String, String> {
        &self.external_ids
    }
    fn in_library(&self) -> bool {
        true
    }
    const WORDS: &'static [&'static str] = &["title"];
}

impl palantarr_manager::Importable for Reel {
    type Context = ();
    const MEDIA_TYPE: &'static str = "reel";
    const WHAT: &'static str = "reels";
    fn import_id(t: &palantarr_sdk::ExportedTitle, _: &()) -> String {
        t.external_ids.get("ref").map_or_else(|| palantarr_manager::slug(&t.title, 20, "reel"), |r| format!("ref-{r}"))
    }
    fn imported(t: palantarr_sdk::ExportedTitle, existing: Option<&Self>, id: String, _: &Self::Context) -> Self {
        Reel {
            id,
            title: t.title,
            genre: t.genres.first().cloned().or_else(|| existing.and_then(|e| e.genre.clone())),
            profile: existing.map(|e| e.profile.clone()).unwrap_or_default(),
            external_ids: t.external_ids,
        }
    }
    fn profile(&self) -> &str {
        &self.profile
    }
    fn judged(self, profile: String, _: bool) -> Self {
        Reel { profile, ..self }
    }
}

#[tokio::test]
async fn another_managers_library_is_imported_once_with_its_profiles_and_a_dry_run_first() {
    use palantarr_manager::Collection;
    use palantarr_sdk::{CatalogueExport, ImportAction, LibraryImportRequest};

    let export = |alpha_genre: &str| -> CatalogueExport {
        serde_json::from_value(json!({ "titles": [
            { "title": "Alpha", "external_ids": { "ref": "1" }, "profile": "Ultra-HD", "genres": [alpha_genre] },
            { "title": "  " },
            { "title": "Beta", "external_ids": { "ref": "2" }, "profile": "Mine" },
            { "title": "Gamma", "profile": "Whatever" }
        ] }))
        .unwrap()
    };
    let reels = Collection::<Reel>::default();
    let history = History::default();
    let dry = LibraryImportRequest {
        dry_run: true,
        profile_map: [("Mine".to_owned(), "custom".to_owned())].into(),
        default_profile: Some("hd".into()),
        ..Default::default()
    };
    // The quality plugin, as far as names go.
    let server = FakeServer::start().await;
    server.answer_broker(|r| {
        fn known(n: &Option<String>) -> Option<&'static str> {
            match n.as_deref() {
                Some("Ultra-HD") => Some("uhd-4k"),
                Some("custom") => Some("custom"),
                Some("hd") => Some("hd"),
                _ => None,
            }
        }
        let req: palantarr_sdk::ReleaseScoreRequest = serde_json::from_value(r.payload.clone()).unwrap();
        let profile = known(&req.profile).or(known(&req.fallback)).unwrap_or("default");
        let answer = palantarr_sdk::ReleaseScores { profile: profile.into(), ..Default::default() };
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![palantarr_sdk::BrokerAnswer {
                plugin: "q".into(),
                payload: serde_json::to_value(answer).unwrap(),
            }],
            failures: vec![],
        })
    });
    server
        .within(async {
            // 1. A dry run says what it would do, and keeps nothing.
            let preview = reels.import(&history, &dry, "reels-a", export("Drama"), &()).await.unwrap();
            assert_eq!((preview.from.as_str(), preview.total, preview.created, preview.skipped), ("reels-a", 4, 3, 1));
            let given: Vec<(&str, &str)> = preview.titles.iter().map(|t| (t.id.as_str(), t.profile.as_str())).collect();
            assert_eq!(given, [("ref-1", "uhd-4k"), ("ref-2", "custom"), ("gamma", "hd")]);
            assert!(reels.list().await.unwrap().is_empty(), "a dry run keeps nothing");
            assert!(history.list().await.unwrap().is_empty());

            // 2. The import keeps them, and says so in the history.
            let apply = LibraryImportRequest { dry_run: false, ..dry.clone() };
            let applied = reels.import(&history, &apply, "reels-a", export("Drama"), &()).await.unwrap();
            assert_eq!((applied.created, applied.updated, applied.unchanged), (3, 0, 0));
            assert_eq!(reels.list().await.unwrap().len(), 3);
            assert_eq!(history.list().await.unwrap()[0].event_type, "imported");

            // 3. Again, one changed: that one updated, the rest unchanged, nothing doubled.
            let again = reels.import(&history, &apply, "reels-a", export("Comedy"), &()).await.unwrap();
            assert_eq!((again.created, again.updated, again.unchanged), (0, 1, 2));
            assert_eq!(again.titles[0].action, ImportAction::Updated);
            assert_eq!(reels.get("ref-1").await.unwrap().unwrap().genre.as_deref(), Some("Comedy"));
            assert_eq!(reels.list().await.unwrap().len(), 3);
        })
        .await;
}

/// A manager importing any file.
fn any(_: &std::path::Path) -> bool {
    true
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Fetching {
    id: String,
    fetching: bool,
    /// What an import filed, as another writer would set it.
    #[serde(default)]
    filed: Vec<String>,
    #[serde(flatten)]
    grabs: palantarr_manager::Grabs,
}

impl palantarr_manager::Keyed for Fetching {
    const COLLECTION: &'static str = "fetching";
    fn key(&self) -> &str {
        &self.id
    }
}

impl palantarr_manager::Fetched for Fetching {
    fn name(&self) -> &str {
        &self.id
    }
    fn grabs(&self) -> &palantarr_manager::Grabs {
        &self.grabs
    }
    fn grabs_mut(&mut self) -> &mut palantarr_manager::Grabs {
        &mut self.grabs
    }
    fn stopped(&mut self) {
        self.fetching = false;
    }
    fn fetching(&mut self) {
        self.fetching = true;
    }
    const MEDIA_TYPE: &'static str = "film";
    const CATEGORY: &'static str = "films";
}

#[tokio::test]
async fn a_download_gone_wrong_blocklists_the_release_its_title_was_fetching() {
    use palantarr_sdk::{Download, events};
    let gone = |kind: &str, title: &str, item: Option<&str>, media_type: Option<&str>| {
        Download {
            id: title.into(),
            title: title.into(),
            media_type: media_type.map(Into::into),
            category: Some("films".into()),
            item_id: item.map(Into::into),
            error: (kind == events::DOWNLOAD_FAILED).then(|| "can't unpack".into()),
            ..Default::default()
        }
        .event(kind)
        .stamped("1".into(), "a-client")
    };
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        grabs.grabbed("Alpha.S01.1080p-GRP");
        grabs.grabbed("Alpha.S02.1080p-GRP");
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();

        // Another media type's, one of no type filed under another's
        // category or none, or a title not kept here: nothing.
        let other = gone(events::DOWNLOAD_FAILED, "Alpha.S01.1080p-GRP", Some("alpha"), Some("book"));
        assert!(titles.went_wrong(&history, &other).await.unwrap().is_none());
        for category in [Some("books"), None] {
            let mut unfiled = gone(events::DOWNLOAD_FAILED, "Alpha.S01.1080p-GRP", None, None);
            unfiled.payload["category"] = serde_json::json!(category);
            assert!(titles.went_wrong(&history, &unfiled).await.unwrap().is_none(), "{category:?}");
        }
        let unknown = gone(events::DOWNLOAD_FAILED, "Beta.S01-GRP", None, Some("film"));
        assert!(titles.went_wrong(&history, &unknown).await.unwrap().is_none());

        // Found by the release it was fetching (filed under its category);
        // the other is still fetched.
        let failed = gone(events::DOWNLOAD_FAILED, "Alpha.S01.1080p-GRP", None, None);
        let alpha = titles.went_wrong(&history, &failed).await.unwrap().unwrap();
        assert_eq!(alpha.grabs.grabbed, ["Alpha.S02.1080p-GRP"]);
        assert!(alpha.fetching && alpha.grabs.blocks("Alpha.S01.1080p-GRP"));
        assert_eq!(
            history.list().await.unwrap()[0].details.as_deref(),
            Some("Alpha.S01.1080p-GRP: can't unpack; blocklisted")
        );

        // Its client names it otherwise: it's the one release being fetched.
        let stalled = gone(events::DOWNLOAD_STALLED, "alpha season 2", Some("alpha"), Some("film"));
        let alpha = titles.went_wrong(&history, &stalled).await.unwrap().unwrap();
        assert!(alpha.grabs.grabbed.is_empty() && !alpha.fetching);
        assert_eq!(alpha.grabs.blocklist[1].reason, events::DOWNLOAD_STALLED);
        assert!(titles.get("alpha").await.unwrap().unwrap().grabs.blocks("Alpha.S02.1080p-GRP"));
    })
    .await;
}

#[tokio::test]
async fn a_failure_heard_twice_is_handled_once() {
    use palantarr_sdk::{Download, events};
    // The server delivers an event again when the first delivery isn't
    // answered in time; a client may say a download stalled, then failed.
    let gone = |kind: &str| {
        Download {
            id: "http-1".into(),
            title: "Alpha.1903.DEAD".into(),
            media_type: Some("film".into()),
            item_id: Some("alpha".into()),
            error: Some("upstream returned HTTP 404".into()),
            ..Default::default()
        }
        .event(kind)
        .stamped("7".into(), "a-client")
    };
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        grabs.grabbed("Alpha.1903.DEAD");
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();

        let mut alpha = titles.went_wrong(&history, &gone(events::DOWNLOAD_FAILED)).await.unwrap().unwrap();
        // Searched again: another release is being fetched.
        alpha.grabs.grabbed("Alpha.1903.GOOD");
        alpha.fetching = true;
        titles.put(&alpha).await.unwrap();

        for again in [events::DOWNLOAD_FAILED, events::DOWNLOAD_STALLED] {
            let heard = titles.went_wrong(&history, &gone(again)).await.unwrap();
            assert!(heard.is_none(), "{again}: handled already, nothing to search for");
        }
        let alpha = titles.get("alpha").await.unwrap().unwrap();
        assert_eq!(alpha.grabs.grabbed, ["Alpha.1903.GOOD"]);
        assert!(alpha.fetching && !alpha.grabs.blocks("Alpha.1903.GOOD"), "{:?}", alpha.grabs.blocklist);
        assert_eq!(alpha.grabs.blocklist.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn a_release_being_fetched_for_a_title_is_never_handed_off_again() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Release};
    let server = FakeServer::start().await;
    let submitted = Arc::new(AtomicUsize::new(0));
    let counted = submitted.clone();
    server.answer_broker(move |asked| {
        Ok(match asked.capability.as_str() {
            "download.submit" => {
                counted.fetch_add(1, Ordering::SeqCst);
                BrokerResponse {
                    answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
                    failures: vec![],
                }
            }
            _ => BrokerResponse::default(),
        })
    });
    let release = |title: &str| Release {
        title: title.into(),
        download_url: Some(format!("https://files.example/{title}.mov")),
        protocol: "http".into(),
        ..Default::default()
    };
    let host = server.host();
    server
        .within(async {
            let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
            titles.put(&Fetching { id: "alpha".into(), ..Default::default() }).await.unwrap();
            let good = release("Alpha.1903.GOOD");

            // Two searches at once, each with the title as it read it.
            let (mut a, mut b) = (titles.kept("alpha").await.unwrap(), titles.kept("alpha").await.unwrap());
            let (by_a, by_b) = tokio::join!(
                titles.grab(&host, &history, &mut a, &good, None, "score 1"),
                titles.grab(&host, &history, &mut b, &good, None, "score 1"),
            );
            assert_eq!([by_a.unwrap(), by_b.unwrap()].iter().filter(|g| **g).count(), 1);
            assert_eq!(submitted.load(Ordering::SeqCst), 1);

            // Later, from a copy read before it was grabbed: not again either,
            // and the copy learns what's being fetched.
            let mut stale = Fetching { id: "alpha".into(), ..Default::default() };
            assert!(!titles.grab(&host, &history, &mut stale, &good, None, "score 1").await.unwrap());
            assert_eq!(submitted.load(Ordering::SeqCst), 1);
            assert_eq!(stale.grabs.grabbed, ["Alpha.1903.GOOD"]);
            assert!(
                history.list().await.unwrap()[0]
                    .details
                    .as_deref()
                    .is_some_and(|d| d.contains("already being fetched"))
            );

            // Another release still can be: a title may fetch several.
            assert!(
                titles.grab(&host, &history, &mut stale, &release("Alpha.1903.OTHER"), None, "score 1").await.unwrap()
            );
            assert_eq!(submitted.load(Ordering::SeqCst), 2);
            let kept = titles.kept("alpha").await.unwrap();
            assert_eq!(kept.grabs.grabbed, ["Alpha.1903.GOOD", "Alpha.1903.OTHER"]);
        })
        .await;
}

#[tokio::test]
async fn a_grab_from_a_stale_copy_keeps_what_was_written_since() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Release};
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        Ok(match asked.capability.as_str() {
            "download.submit" => BrokerResponse {
                answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
                failures: vec![],
            },
            _ => BrokerResponse::default(),
        })
    });
    let host = server.host();
    server
        .within(async {
            let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
            titles.put(&Fetching { id: "alpha".into(), ..Default::default() }).await.unwrap();
            // A search reads the title; an import files a part meanwhile.
            let mut searching = titles.kept("alpha").await.unwrap();
            let mut kept = titles.kept("alpha").await.unwrap();
            kept.filed.push("Alpha.1903.PART1".into());
            titles.put(&kept).await.unwrap();

            let part2 = Release {
                title: "Alpha.1903.PART2".into(),
                download_url: Some("https://files.example/part2.mov".into()),
                protocol: "http".into(),
                ..Default::default()
            };
            assert!(titles.grab(&host, &history, &mut searching, &part2, None, "score 1").await.unwrap());

            let kept = titles.kept("alpha").await.unwrap();
            assert_eq!(kept.filed, ["Alpha.1903.PART1"], "the import isn't undone");
            assert_eq!(kept.grabs.grabbed, ["Alpha.1903.PART2"]);
            assert!(kept.fetching);
            assert_eq!(searching.filed, ["Alpha.1903.PART1"], "the search's copy learns it");
        })
        .await;
}

/// `title` as a manager's import leaves it, once `release`'s file
/// `file` is filed: arrived, and fetching nothing more, stopped.
fn imported(mut title: Fetching, release: &str, file: &str) -> Fetching {
    use palantarr_manager::Fetched;
    title.filed.push(file.into());
    title.grabs.arrived(Some(release));
    if title.grabs.grabbed.is_empty() {
        title.stopped();
    }
    title
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_that_finishes_before_its_hand_off_returns_is_imported_at_once() {
    use std::sync::{Arc, Mutex};

    use palantarr_manager::{Finished, remote::RemotePaths};
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Download, Release, testing::TempDir};
    let tmp = TempDir::new("finished-at-once");
    let root = tmp.path().to_string_lossy().into_owned();
    let file = tmp.path().join("Alpha.1903.GOOD.mov");
    std::fs::write(&file, b"x").unwrap();
    let server = FakeServer::start().await;
    // A client that has the file already: done, and its download.completed
    // heard and handled, before its submit answers.
    let (host, seen) = (server.host(), Arc::new(Mutex::new(None::<Fetching>)));
    let (heard, path) = (seen.clone(), file.to_string_lossy().into_owned());
    server.answer_broker(move |asked| {
        if asked.capability != "download.submit" {
            return Ok(BrokerResponse::default());
        }
        let done = Download {
            id: "1".into(),
            title: "Alpha.1903.GOOD".into(),
            status: "completed".into(),
            item_id: asked.payload["item_id"].as_str().map(str::to_owned),
            path: Some(path.clone()),
            ..Default::default()
        };
        let (root, host) = (root.clone(), host.clone());
        let event = palantarr_sdk::runtime::within(host, async move {
            let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
            let remote = RemotePaths::default();
            let finished = titles.to_import(&history, &remote, &root, any, "a-client", done).await.unwrap();
            let Finished::Import(d) = finished else { panic!("{finished:?}") };
            let title = titles.kept(d.item_id.as_deref().unwrap()).await.unwrap();
            titles.put(&imported(title.clone(), &d.title, "Alpha (1903).mov")).await.unwrap();
            title
        });
        let handle = tokio::runtime::Handle::current();
        *heard.lock().unwrap() = Some(tokio::task::block_in_place(|| handle.block_on(event)));
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
            failures: vec![],
        })
    });
    let host = server.host();
    server
        .within(async {
            let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
            titles.put(&Fetching { id: "alpha".into(), ..Default::default() }).await.unwrap();
            let good = Release {
                title: "Alpha.1903.GOOD".into(),
                download_url: Some("https://files.example/good.mov".into()),
                protocol: "http".into(),
                ..Default::default()
            };
            let mut searching = titles.kept("alpha").await.unwrap();
            assert!(titles.grab(&host, &history, &mut searching, &good, None, "score 1").await.unwrap());

            // The download was heard with its title fetching the release.
            let at_event = seen.lock().unwrap().clone().expect("the download was heard");
            assert!(at_event.fetching && at_event.grabs.grabbed == ["Alpha.1903.GOOD"], "{at_event:?}");
            // And it stands: nothing is left being fetched.
            let kept = titles.kept("alpha").await.unwrap();
            assert_eq!(kept.filed, ["Alpha (1903).mov"]);
            assert!(!kept.fetching && kept.grabs.grabbed.is_empty(), "{kept:?}");
            assert_eq!(kept.grabs.imported_name(), Some("Alpha.1903.GOOD"));
        })
        .await;
}

#[tokio::test]
async fn a_failed_hand_off_leaves_the_title_wanted() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Release};
    let server = FakeServer::start().await;
    // A client for torrents only.
    server.answer_broker(|asked| {
        Ok(match (asked.capability.as_str(), asked.payload["url"].as_str()) {
            ("download.submit", Some(url)) if url.starts_with("magnet:") => BrokerResponse {
                answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
                failures: vec![],
            },
            _ => BrokerResponse::default(),
        })
    });
    let release = |title: &str, url: &str| Release {
        title: title.into(),
        download_url: Some(url.into()),
        protocol: if url.starts_with("magnet:") { "torrent" } else { "http" }.into(),
        ..Default::default()
    };
    let host = server.host();
    server
        .within(async {
            let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
            titles.put(&Fetching { id: "alpha".into(), ..Default::default() }).await.unwrap();
            let mut alpha = titles.kept("alpha").await.unwrap();

            let http = release("Alpha.1903.HTTP", "https://files.example/alpha.mov");
            assert!(!titles.grab(&host, &history, &mut alpha, &http, None, "score 1").await.unwrap());
            let kept = titles.kept("alpha").await.unwrap();
            assert!(!kept.fetching && kept.grabs.grabbed.is_empty() && kept.grabs.grabbed_from.is_empty(), "{kept:?}");
            assert!(!alpha.fetching && alpha.grabs.grabbed.is_empty(), "the copy learns it: {alpha:?}");

            // Beside a release that was handed off: that one is still fetched.
            let torrent = release("Alpha.1903.TORRENT", "magnet:?xt=urn:btih:alpha");
            assert!(titles.grab(&host, &history, &mut alpha, &torrent, None, "score 1").await.unwrap());
            assert!(!titles.grab(&host, &history, &mut alpha, &http, None, "score 1").await.unwrap());
            let kept = titles.kept("alpha").await.unwrap();
            assert!(kept.fetching && kept.grabs.grabbed == ["Alpha.1903.TORRENT"], "{kept:?}");
            // And the failed one may be handed off again.
            assert!(!titles.grab(&host, &history, &mut alpha, &http, None, "score 1").await.unwrap());
            let said = history.list().await.unwrap()[0].details.clone().unwrap();
            assert!(said.contains("no download client") && !said.contains("already being fetched"), "{said}");
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_naming_a_title_not_kept_from_a_release_not_grabbed_is_anothers() {
    use palantarr_sdk::Download;
    let done = |title: &str, item: Option<&str>| Download {
        id: "1".into(),
        title: title.into(),
        item_id: item.map(Into::into),
        ..Default::default()
    };
    FakeServer::serving(async {
        let titles = palantarr_manager::Collection::<Fetching>::default();
        let mut grabs = palantarr_manager::Grabs::default();
        grabs.grabbed("Alpha.S01.1080p-GRP");
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();

        // Its own: by its id, or by the release it grabbed.
        assert!(!titles.anothers(&done("alpha season 1", Some("alpha"))).await.unwrap());
        assert!(!titles.anothers(&done("Alpha.S01.1080p-GRP", Some("an-old-id"))).await.unwrap());
        // Nobody's: added in the client by hand.
        assert!(!titles.anothers(&done("Beta.S01-GRP", None)).await.unwrap());
        // Another plugin's: it names a title kept elsewhere.
        assert!(titles.anothers(&done("Beta.S01-GRP", Some("wish-film-beta"))).await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn a_finished_download_is_mapped_by_the_plugin_reporting_it_not_the_client_its_payload_names() {
    use palantarr_manager::{
        Finished,
        remote::{Mapping, RemotePaths},
    };
    use palantarr_sdk::{Download, testing::TempDir};
    let tmp = TempDir::new("to-import-reporter");
    let (local, root) = (tmp.path().join("a-clients"), tmp.path().join("downloads"));
    std::fs::create_dir_all(local.join("x")).unwrap();
    std::fs::write(local.join("x").join("x.mov"), b"x").unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let root = root.to_string_lossy().into_owned();
    let remote = RemotePaths::new(vec![Mapping {
        client: "a-client".into(),
        remote: "/downloads".into(),
        local: local.to_string_lossy().into_owned(),
    }]);
    let done = |client: Option<&str>| Download {
        id: "1".into(),
        title: "X.2001".into(),
        path: Some("/downloads/x".into()),
        client: client.map(Into::into),
        media_type: Some("film".into()),
        ..Default::default()
    };
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let ours = titles.to_import(&history, &remote, &root, any, "a-client", done(None)).await.unwrap();
        let Finished::Import(ours) = ours else { panic!("{ours:?}") };
        assert_eq!(std::path::PathBuf::from(ours.path.unwrap()), local.join("x"));
        // Another plugin claiming to be the client: not its mapping, and
        // its path is nowhere the manager takes downloads from.
        let claimed = titles.to_import(&history, &remote, &root, any, "b-plugin", done(Some("a-client"))).await;
        assert!(matches!(claimed.unwrap(), Finished::Nothing));
        let all = history.list().await.unwrap();
        assert!(all[0].details.as_deref().is_some_and(|d| d.contains("outside downloadsRoot")), "{all:?}");
    })
    .await;
}

#[tokio::test]
async fn a_finished_download_that_cant_be_imported_is_blocklisted_for_the_title_fetching_it() {
    use palantarr_manager::{Finished, remote::RemotePaths};
    use palantarr_sdk::{Download, testing::TempDir};
    let tmp = TempDir::new("unimportable");
    let (root, elsewhere) = (tmp.path().join("films"), tmp.path().join("http"));
    std::fs::create_dir_all(root.join("Alpha.1903.EMPTY")).unwrap();
    std::fs::write(root.join("Alpha.1903.EMPTY").join("notes.txt"), b"x").unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("Alpha.1903.HTTP.mov"), b"x").unwrap();
    std::fs::write(root.join("Alpha.1903.GOOD.mov"), b"x").unwrap();
    let mov = |p: &std::path::Path| p.extension().is_some_and(|e| e == "mov");
    let done = |release: &str, item: Option<&str>, path: std::path::PathBuf| Download {
        id: release.into(),
        title: release.into(),
        status: "completed".into(),
        media_type: Some("film".into()),
        item_id: item.map(Into::into),
        path: Some(path.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let (root_s, remote) = (root.to_string_lossy().into_owned(), RemotePaths::default());
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        for r in ["Alpha.1903.HTTP", "Alpha.1903.GONE", "Alpha.1903.EMPTY", "Alpha.1903.GOOD"] {
            grabs.grabbed(r);
        }
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();
        titles.put(&Fetching { id: "beta".into(), ..Default::default() }).await.unwrap();

        // Saved outside the downloads folder, gone, or holding nothing it
        // imports: blocklisted, to search again.
        for (release, path, why) in [
            ("Alpha.1903.HTTP", elsewhere.join("Alpha.1903.HTTP.mov"), "outside downloadsRoot"),
            ("Alpha.1903.GONE", root.join("Alpha.1903.GONE.mov"), "isn't there"),
            ("Alpha.1903.EMPTY", root.join("Alpha.1903.EMPTY"), "holds no file it imports"),
        ] {
            let finished = titles.to_import(&history, &remote, &root_s, mov, "a-client", done(release, None, path));
            let Finished::SearchAgain(alpha) = finished.await.unwrap() else { panic!("{release}") };
            assert!(alpha.grabs.blocks(release) && !alpha.grabs.grabbed.iter().any(|g| g == release));
            let said = history.list().await.unwrap()[0].details.clone().unwrap();
            assert!(said.starts_with(&format!("{release}: finished, but not imported: ")), "{said}");
            assert!(said.contains(why) && said.ends_with("; blocklisted"), "{said}");
        }
        let alpha = titles.get("alpha").await.unwrap().unwrap();
        assert!(alpha.fetching && alpha.grabs.grabbed == ["Alpha.1903.GOOD"], "{alpha:?}");

        // Heard again: handled already.
        let again = done("Alpha.1903.HTTP", Some("alpha"), elsewhere.join("Alpha.1903.HTTP.mov"));
        let heard = titles.to_import(&history, &remote, &root_s, mov, "a-client", again).await.unwrap();
        assert!(matches!(heard, Finished::Nothing), "{heard:?}");
        assert_eq!(titles.get("alpha").await.unwrap().unwrap().grabs.blocklist.len(), 3);

        // What it can import is imported.
        let good = done("Alpha.1903.GOOD", None, root.join("Alpha.1903.GOOD.mov"));
        let good = titles.to_import(&history, &remote, &root_s, mov, "a-client", good).await.unwrap();
        assert!(matches!(good, Finished::Import(_)), "{good:?}");

        // A title fetching nothing isn't blocklisted: why is said.
        let owned = done("Beta.1903.OLD", Some("beta"), root.join("Beta.1903.OLD.mov"));
        let owned = titles.to_import(&history, &remote, &root_s, mov, "a-client", owned).await.unwrap();
        assert!(matches!(owned, Finished::Nothing), "{owned:?}");
        assert!(titles.get("beta").await.unwrap().unwrap().grabs.blocklist.is_empty());
        let said = history.list().await.unwrap()[0].details.clone().unwrap();
        assert!(said.starts_with("not imported: ") && said.ends_with("isn't there"), "{said}");
    })
    .await;
}

#[test]
fn every_clients_queue_is_read_as_far_as_it_answers_and_the_unread_named() {
    use palantarr_manager::every_queue_of;
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Download, DownloadQueue, Failure};
    let answer = |plugin: &str, id: &str| BrokerAnswer {
        plugin: plugin.into(),
        payload: serde_json::to_value(DownloadQueue {
            items: vec![Download { id: id.into(), title: id.into(), status: "completed".into(), ..Default::default() }],
        })
        .unwrap(),
    };
    // One client can't be asked: the others' downloads still read, it named.
    let some = BrokerResponse {
        answers: vec![answer("torrents", "t1")],
        failures: vec![Failure::new("usenet", "not configured")],
    };
    let read = every_queue_of(some).unwrap();
    assert_eq!(
        read.items.iter().map(|d| (d.id.as_str(), d.client.as_deref())).collect::<Vec<_>>(),
        [("t1", Some("torrents"))]
    );
    assert_eq!(read.unread, ["usenet: not configured"]);
    // An answer that isn't a queue is unread too, not an empty queue.
    let odd = BrokerResponse {
        answers: vec![answer("torrents", "t1"), BrokerAnswer { plugin: "odd".into(), payload: json!("no") }],
        ..Default::default()
    };
    let read = every_queue_of(odd).unwrap();
    assert_eq!((read.items.len(), read.unread.len()), (1, 1));
    assert!(read.unread[0].starts_with("odd: unreadable queue"), "{:?}", read.unread);
    // None answered: no queue at all.
    let none = BrokerResponse { failures: vec![Failure::new("usenet", "down")], ..Default::default() };
    assert!(every_queue_of(none).unwrap_err().contains("usenet: down"));
    assert!(every_queue_of(BrokerResponse::default()).is_err());
}

#[tokio::test]
async fn a_titles_download_its_client_finished_unheard_or_no_longer_has_is_settled() {
    use palantarr_sdk::{Download, FileRelease};
    let now = chrono::Utc::now();
    let grabbed = |title: &str, releases: &[(&str, i64)]| {
        let mut grabs = palantarr_manager::Grabs::default();
        for (name, minutes_ago) in releases {
            let at = (now - chrono::Duration::minutes(*minutes_ago)).to_rfc3339();
            grabs.grabbed_from(FileRelease { grabbed_at: Some(at), ..FileRelease::named(*name) });
        }
        Fetching { id: title.into(), fetching: true, grabs, ..Default::default() }
    };
    let queued = |title: &str, item: Option<&str>, status: &str| Download {
        id: title.into(),
        title: title.into(),
        status: status.into(),
        media_type: Some("film".into()),
        item_id: item.map(Into::into),
        client: Some("a-client".into()),
        ..Default::default()
    };
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let alpha = grabbed("alpha", &[("Alpha.GONE", 60), ("Alpha.DONE", 60), ("Alpha.NEW", 1)]);
        let beta = grabbed("beta", &[("Beta.X", 60)]);
        let gamma = grabbed("gamma", &[("Gamma.GONE", 60)]);
        for t in [alpha, beta, gamma] {
            titles.put(&t).await.unwrap();
        }
        let queue = [
            queued("Alpha.DONE", Some("alpha"), "completed"),
            // Its client names it otherwise.
            queued("beta by another name", Some("beta"), "downloading"),
            // Another type's.
            Download { media_type: Some("book".into()), ..queued("Beta.X", None, "completed") },
        ];

        let unheard = titles.finished_unheard(&queue).await.unwrap();
        assert_eq!(unheard.iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), ["Alpha.DONE"]);

        // Gone from every client a while after its grab: let go, not blocklisted.
        assert_eq!(titles.gone_from_clients(&history, &queue, now).await.unwrap(), 2);
        let alpha = titles.get("alpha").await.unwrap().unwrap();
        assert_eq!(alpha.grabs.grabbed, ["Alpha.DONE", "Alpha.NEW"]);
        assert!(alpha.fetching && alpha.grabs.blocklist.is_empty());
        assert_eq!(titles.get("beta").await.unwrap().unwrap().grabs.grabbed, ["Beta.X"]);
        let gamma = titles.get("gamma").await.unwrap().unwrap();
        assert!(!gamma.fetching && gamma.grabs.grabbed.is_empty() && gamma.grabs.blocklist.is_empty());
        let said = history.list().await.unwrap()[0].details.clone().unwrap();
        assert_eq!(said, "Gamma.GONE: gone from its download client");
    })
    .await;
}

#[tokio::test]
async fn an_rss_sync_says_which_indexers_failed_beside_what_it_took() {
    let server = FakeServer::start().await;
    server.answer_broker(|_| {
        Ok(serde_json::from_value(json!({
            "answers": [{ "plugin": "up", "payload": { "results": [{ "title": "Alpha.S01-GRP" }] } }],
            "failures": [{ "plugin": "down", "error": "HTTP 503" }],
        }))
        .unwrap())
    });
    let host = server.host();
    let logs = palantarr_sdk::testing::Logs::capture();
    let summary = server
        .within(palantarr_manager::rss_sync(&host, "series", vec![()], |_, feed| async move { Ok(feed.len()) }))
        .await
        .unwrap();
    assert_eq!((summary.releases, summary.grabbed), (1, 1));
    assert_eq!(summary.failures.len(), 1);
    let said = summary.said();
    assert!(
        said.starts_with("1 release(s) in the feed, grabbed 1. Failed: down: HTTP 503 (backing off until "),
        "{said}"
    );
    let logged = logs.text();
    assert!(
        logged.lines().any(|l| l.contains("WARN") && l.contains("indexer=down") && l.contains("HTTP 503")),
        "the indexer's failure, logged: {logged}"
    );
}

#[tokio::test]
async fn a_problem_report_is_acted_on_only_for_a_title_it_keeps() {
    let ask = |payload: serde_json::Value| {
        palantarr_manager::problem_report("films", "film", payload, |req| async move {
            Ok((req.item_id == "1").then(|| format!("searched part {:?}", req.part)))
        })
    };
    let report = |plugin: Option<&str>, media_type: &str, item: &str| serde_json::json!({"plugin": plugin, "media_type": media_type, "item_id": item, "part": "s2", "message": "x"});
    let handled = ask(report(None, "film", "1")).await.unwrap();
    assert_eq!((handled.handled, handled.action.as_deref()), (true, Some("search_triggered")));
    assert_eq!(handled.message, "searched part Some(\"s2\")");
    for (plugin, media_type, item) in [(Some("other"), "film", "1"), (None, "book", "1"), (None, "film", "9")] {
        assert!(!ask(report(plugin, media_type, item)).await.unwrap().handled, "{plugin:?} {media_type} {item}");
    }
}

#[test]
fn a_request_reads_as_what_the_manager_holds_of_it() {
    use palantarr_sdk::{ItemRef, RequestStatus};
    let item = |id: &str| ItemRef { media_type: "film".into(), item_id: id.into(), ..Default::default() };
    let held = |i: &ItemRef| match i.item_id.as_str() {
        "a" => Some("owned"),
        "b" => Some("downloading"),
        "c" => Some("wanted"),
        _ => None,
    };
    let got: Vec<RequestStatus> =
        palantarr_manager::request_statuses(vec![item("a"), item("b"), item("c"), item("d")], held, &["owned"])
            .into_iter()
            .map(|s| s.status)
            .collect();
    assert_eq!(
        got,
        [RequestStatus::Available, RequestStatus::Downloading, RequestStatus::Approved, RequestStatus::Requested]
    );
}

#[test]
fn a_title_is_what_the_catalogue_says_over_what_was_kept() {
    use palantarr_manager::Described;
    let kept = Described {
        title: "Kept".into(),
        year: Some(1999),
        overview: Some("kept overview".into()),
        genres: vec!["Drama".into()],
        external_ids: [("imdb".to_owned(), "tt1".to_owned())].into(),
        ..Default::default()
    };
    let looked_up = palantarr_sdk::CatalogueTitle {
        title: "Looked up".into(),
        year: None,
        overview: Some("new overview".into()),
        content_rating: palantarr_sdk::ContentRating::of(None, Some(18)),
        external_ids: [("tmdb".to_owned(), "9".to_owned())].into(),
        ..Default::default()
    };
    let d = Described::merged("tmdb-9", Some(&looked_up), Some(kept.clone()));
    assert_eq!(d.item("tmdb-9", "film").content_rating, looked_up.content_rating, "a policy goes by it");
    assert_eq!((d.title.as_str(), d.year, d.overview.as_deref()), ("Looked up", Some(1999), Some("new overview")));
    assert_eq!(d.genres, ["Drama"], "an empty list says nothing");
    assert_eq!(d.external_ids.len(), 2);
    assert_eq!(Described::merged("tmdb-9", None, Some(kept.clone())), kept);
    assert_eq!(Described::merged("tmdb-9", None, None).title, "tmdb-9");
}

#[test]
fn a_title_keeps_the_catalogues_other_names_and_is_known_by_them() {
    use palantarr_manager::Described;
    use palantarr_sdk::TitleAlias;
    let kept = Described { title: "Kept".into(), aliases: vec![TitleAlias::new("Old Name")], ..Default::default() };
    let looked_up =
        |aliases| palantarr_sdk::CatalogueTitle { title: "Orbit Line".into(), aliases, ..Default::default() };
    let d = Described::merged("9", Some(&looked_up(vec![])), Some(kept.clone()));
    assert_eq!(d.aliases, kept.aliases, "a catalogue naming none says nothing");
    let d = Described::merged("9", Some(&looked_up(vec![TitleAlias::new("Orbitlinie").lang("de")])), Some(kept));
    assert_eq!(d.aliases, [TitleAlias::new("Orbitlinie").lang("de")]);
    assert_eq!(d.names().collect::<Vec<_>>(), ["Orbit Line", "Orbitlinie"]);
    assert_eq!(d.item("9", "reel").aliases, d.aliases);
}

#[test]
fn a_titles_other_names_are_its_aliases_each_once_and_none_its_title() {
    use palantarr_manager::Described;
    use palantarr_sdk::TitleAlias;
    let aliases = ["orbit-line", "軌道線", "Orbitlinie", "", "軌道線", "ORBITLINIE", "…"];
    let d =
        Described { title: "Orbit Line".into(), aliases: aliases.map(TitleAlias::new).to_vec(), ..Default::default() };
    assert_eq!(d.other_names(), ["軌道線", "Orbitlinie"]);
}

#[test]
fn a_title_keeps_its_catalogues_other_names_each_once_and_a_bounded_few_are_searched_by() {
    use palantarr_manager::{ALIASES_KEPT, Described, OTHER_NAMES_SEARCHED};
    use palantarr_sdk::TitleAlias;
    let many: Vec<TitleAlias> = (0..ALIASES_KEPT + 5).map(|i| TitleAlias::new(format!("Name {i}"))).collect();
    let given = [vec![TitleAlias::new("orbit line"), TitleAlias::new("Name 0"), TitleAlias::new("")], many].concat();
    let looked_up = palantarr_sdk::CatalogueTitle { title: "Orbit Line".into(), aliases: given, ..Default::default() };
    let d = Described::merged("9", Some(&looked_up), None);
    assert_eq!(d.aliases.len(), ALIASES_KEPT, "each once, none its title, at most {ALIASES_KEPT}");
    assert_eq!(d.aliases[..2], [TitleAlias::new("Name 0"), TitleAlias::new("Name 1")]);
    assert_eq!(d.other_names(), ["Name 0", "Name 1", "Name 2"][..OTHER_NAMES_SEARCHED]);
}

#[test]
fn a_title_is_an_item_with_its_year_genres_and_rating_as_fields() {
    let d = palantarr_manager::Described {
        title: "Alpha".into(),
        year: Some(2001),
        genres: vec!["Drama".into()],
        external_ids: [("ref".to_owned(), "1".to_owned())].into(),
        ..Default::default()
    };
    let mut item = d.item("ref-1", "reel");
    assert_eq!((item.id.as_str(), item.media_type.as_str(), item.title.as_str()), ("ref-1", "reel", "Alpha"));
    assert_eq!(item.external_ids, d.external_ids);
    assert_eq!((item.fields.get("year"), item.fields.get("rating")), (Some(&json!(2001)), None));
    assert_eq!(item.fields.get("genre"), Some(&json!(["Drama"])));

    palantarr_manager::with_file(&mut item, Some("Alpha (2001)/Alpha.mkv"), Some(7), None);
    assert_eq!(item.files, [palantarr_sdk::ItemFile::new("Alpha (2001)/Alpha.mkv", Some(7))]);
    assert_eq!(
        (item.fields.get("file_path"), item.fields.get("size_bytes")),
        (Some(&json!("Alpha (2001)/Alpha.mkv")), Some(&json!(7)))
    );
}

#[test]
fn a_title_keeps_the_catalogues_tags_and_is_an_item_with_them() {
    use palantarr_manager::Described;
    let looked_up = |fields: serde_json::Value| palantarr_sdk::CatalogueTitle {
        title: "Orbit Line".into(),
        fields: serde_json::from_value(fields).unwrap(),
        ..Default::default()
    };
    let first = looked_up(json!({
        "director": ["Ada Vance"],
        "cast": ["Bo Lund", "Cy Marr"],
        "seasons": 3,
        "network": "Channel Nine",
        "rated": [1, 2]
    }));
    let d = Described::merged("9", Some(&first), None);
    let tags = |pairs: &[(&str, &[&str])]| {
        pairs.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
    };
    let both: std::collections::BTreeMap<String, Vec<String>> =
        tags(&[("cast", &["Bo Lund", "Cy Marr"]), ("director", &["Ada Vance"])]);
    assert_eq!(d.catalogue_tags, both, "its lists of names, not a count, a name or numbers");
    let item = d.item("9", "reel");
    assert_eq!(
        (item.fields.get("director"), item.fields.get("cast")),
        (Some(&json!(["Ada Vance"])), Some(&json!(["Bo Lund", "Cy Marr"])))
    );

    let again = Described::merged("9", Some(&looked_up(json!({ "cast": ["Dee Holt"], "director": [] }))), Some(d));
    let now: std::collections::BTreeMap<String, Vec<String>> =
        tags(&[("cast", &["Dee Holt"]), ("director", &["Ada Vance"])]);
    assert_eq!(again.catalogue_tags, now, "a prefix the catalogue names again is its now; an empty list says nothing");
    let stored: Described = serde_json::from_value(serde_json::to_value(&again).unwrap()).unwrap();
    assert_eq!(stored, again, "kept with the title");
}

#[test]
fn a_title_is_keyed_by_the_first_scheme_it_has_else_its_title_and_year() {
    use palantarr_manager::title_id;
    let by = [("tvdb", ""), ("tmdb", "tmdb-")];
    let ids = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(title_id(&ids(&[("tmdb", "9"), ("tvdb", "7")]), &by, "Alpha", None, "reel"), "7");
    assert_eq!(title_id(&ids(&[("tmdb", "9"), ("imdb", "tt1")]), &by, "Alpha", None, "reel"), "tmdb-9");
    assert_eq!(title_id(&ids(&[("imdb", "tt1")]), &by, "Alpha: Beta", Some(2001), "reel"), "alpha--beta-2001");
    assert_eq!(title_id(&ids(&[]), &by, "", None, "reel"), "reel");
}

#[test]
fn a_request_asks_for_its_variant_as_its_profile_else_keeps_its_own() {
    let item = |v: Option<&str>| palantarr_sdk::ItemRef { variant: v.map(Into::into), ..Default::default() };
    assert_eq!(palantarr_manager::profile_asked(&item(Some(" 4k ")), Some("hd")), "4k");
    assert_eq!(palantarr_manager::profile_asked(&item(Some(" ")), Some("hd")), "hd");
    assert_eq!(palantarr_manager::profile_asked(&item(None), None), "");
}

#[test]
fn a_title_remembers_the_release_its_file_came_from() {
    let mut grabs = palantarr_manager::Grabs::default();
    grabs.grabbed("Alpha.2001.1080p-GRP");
    grabs.arrived(None);
    assert_eq!(grabs.imported.as_ref().map(|r| r.name.as_str()), Some("Alpha.2001.1080p-GRP"));
    assert!(grabs.imported.as_ref().is_some_and(|r| r.imported_at.is_some()));
    assert!(grabs.grabbed.is_empty() && grabs.grabbed_from.is_empty());
    // Two were being fetched and one arrived unnamed: which is unknown.
    grabs.grabbed("Alpha.2001.720p-GRP");
    grabs.grabbed("Alpha.2001.2160p-GRP");
    grabs.arrived(None);
    assert_eq!(grabs.imported, None);
    assert!(grabs.grabbed_from.is_empty());
}

#[tokio::test]
async fn a_grab_remembers_where_its_release_came_from_and_the_file_it_brings_says_so() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Release};
    let ids = |of: &[(&str, &str)]| -> std::collections::BTreeMap<String, String> {
        of.iter().map(|(scheme, id)| ((*scheme).to_owned(), (*id).to_owned())).collect()
    };
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        Ok(match asked.capability.as_str() {
            "download.submit" => BrokerResponse {
                answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
                failures: vec![],
            },
            _ => BrokerResponse::default(),
        })
    });
    let release = |title: &str| Release {
        title: title.into(),
        indexer: "Example".into(),
        download_url: Some(format!("https://files.example/{title}.mov")),
        protocol: "http".into(),
        external_ids: ids(&[("shop", title), ("filmref", "theirs")]),
        ..Default::default()
    };
    let host = server.host();
    server
        .within(async {
            let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
            let mut alpha = Fetching { id: "alpha".into(), ..Default::default() };
            let quality = Some("WEB-DL 1080p".to_owned());
            for name in ["Alpha.1903.1080p-GRP", "Alpha.1903.720p-GRP"] {
                assert!(
                    titles.grab(&host, &history, &mut alpha, &release(name), quality.clone(), "score 1").await.unwrap()
                );
            }
            let mut kept = titles.kept("alpha").await.unwrap();
            let from = &kept.grabs.grabbed_from[0];
            assert_eq!((from.name.as_str(), from.indexer.as_deref()), ("Alpha.1903.1080p-GRP", Some("Example")));
            assert_eq!(from.quality, quality);
            assert!(from.grabbed_at.is_some() && from.imported_at.is_none());

            // Fetching two, which its art is of isn't known: its own ids.
            let own = ids(&[("filmref", "1")]);
            assert_eq!(kept.grabs.art_ids(&own), own);

            // One fails: what's known of it goes with it.
            kept.grabs.block("Alpha.1903.720p-GRP", "failed");
            assert_eq!(kept.grabs.grabbed_from.len(), 1);
            // Its art's ids are its own, then its release's.
            assert_eq!(kept.grabs.art_ids(&own), ids(&[("filmref", "1"), ("shop", "Alpha.1903.1080p-GRP")]));

            // The other arrives: its file says where it came from.
            kept.grabs.arrived(None);
            let imported = kept.grabs.imported.clone().unwrap();
            assert_eq!(
                (imported.name.as_str(), imported.indexer.as_deref()),
                ("Alpha.1903.1080p-GRP", Some("Example"))
            );
            assert!(imported.grabbed_at.is_some() && imported.imported_at.is_some());
            let mut item = palantarr_sdk::Item::default();
            palantarr_manager::with_file(&mut item, Some("Alpha (1903)/Alpha.mov"), Some(7), Some(&imported));
            assert_eq!(item.files[0].release.as_ref(), Some(&imported));
        })
        .await;
}

#[tokio::test]
async fn a_reported_title_never_gets_the_same_release_again() {
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        grabs.grabbed("Alpha.2001.1080p-GRP");
        grabs.arrived(None);
        let mut alpha = Fetching { id: "alpha".into(), fetching: false, grabs, ..Default::default() };
        titles.put(&alpha).await.unwrap();

        titles.reported(&history, &mut alpha, "no sound").await.unwrap();
        let kept = titles.get("alpha").await.unwrap().unwrap();
        assert!(kept.grabs.blocks("Alpha.2001.1080p-GRP"));
        assert_eq!(
            history.list().await.unwrap()[0].details.as_deref(),
            Some("Alpha.2001.1080p-GRP: no sound; blocklisted")
        );

        // Nothing known of where its file came from: nothing to block.
        let mut beta = Fetching { id: "beta".into(), fetching: false, grabs: Default::default(), ..Default::default() };
        titles.put(&beta).await.unwrap();
        titles.reported(&history, &mut beta, "no sound").await.unwrap();
        assert!(titles.get("beta").await.unwrap().unwrap().grabs.blocklist.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_release_blocklisted_by_hand_is_refused_and_the_one_being_fetched_is_let_go() {
    use palantarr_manager::releases::{Look, verdicts};
    use palantarr_sdk::{Release, ReleaseScore};
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        grabs.grabbed("Alpha.1903.GOOD");
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();
        let block = |body: serde_json::Value| titles.block_asked(&history, Some(body));

        // The one being fetched: let go, so there's another to search for.
        let (alpha, was) =
            block(json!({ "id": "alpha", "release": "Alpha.1903.GOOD", "reason": "wrong language" })).await.unwrap();
        assert!(was && !alpha.fetching && alpha.grabs.grabbed.is_empty());
        assert_eq!(
            history.list().await.unwrap()[0].details.as_deref(),
            Some("Alpha.1903.GOOD: wrong language; blocklisted")
        );
        // One that isn't: kept off, said to be by hand.
        let (alpha, was) = block(json!({ "id": "alpha", "release": "Alpha.1903.FAKE" })).await.unwrap();
        assert!(!was);
        assert_eq!(
            alpha.grabs.blocklist.iter().map(|b| (b.release.as_str(), b.reason.as_str())).collect::<Vec<_>>(),
            [("Alpha.1903.GOOD", "wrong language"), ("Alpha.1903.FAKE", "blocklisted by hand")]
        );

        // A search refuses both, whatever their score.
        let kept = titles.get("alpha").await.unwrap().unwrap();
        let found = ["Alpha.1903.GOOD", "Alpha.1903.FAKE", "Alpha.1903.OTHER"]
            .map(|t| Look::of(&Release { title: t.into(), ..Default::default() }, None));
        let scored = ReleaseScore { accepted: true, score: 1, ..Default::default() };
        let judged = verdicts(&kept.grabs, found.to_vec(), &[scored.clone(), scored.clone(), scored]);
        assert_eq!(
            judged.iter().map(|j| (j.candidate.title.as_str(), j.rejected.as_deref())).collect::<Vec<_>>(),
            [
                ("Alpha.1903.OTHER", None),
                ("Alpha.1903.GOOD", Some("blocklisted")),
                ("Alpha.1903.FAKE", Some("blocklisted"))
            ]
        );

        // A title not kept, or no release named: refused.
        for body in [json!({ "id": "beta", "release": "Beta.1904" }), json!({ "id": "alpha", "release": " " })] {
            let r = block(body.clone()).await;
            assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::BadRequest(_))), "{body}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_catalogue_lookup_that_fails_says_why_and_history_keeps_it() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure};
    let server = FakeServer::start().await;
    let lookup = || palantarr_manager::catalogue_lookup("book", "7");

    server.answer_broker(|_| Err("grant refused".into()));
    server
        .within(async {
            let why = lookup().await.unwrap_err();
            assert!(why.contains("grant refused"), "{why}");
            let h = History::default();
            h.lookup_failed("7", "7", &why).await;
            let all = h.list().await.unwrap();
            assert_eq!((all[0].title.as_str(), all[0].event_type.as_str()), ("7", "failed"));
            let said = all[0].details.clone().unwrap_or_default();
            assert!(said.contains("catalogue") && said.contains("grant refused"), "{said}");
        })
        .await;

    // A catalogue that failed beside none that answered.
    server
        .answer_broker(|_| Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("cat", "rate limited")] }));
    server.within(async { assert_eq!(lookup().await.unwrap_err(), "cat: rate limited") }).await;

    // One that answered, without the title, isn't a failure.
    server.answer_broker(|_| {
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "cat".into(), payload: json!({}) }],
            failures: vec![Failure::new("other", "down")],
        })
    });
    server.within(async { assert_eq!(lookup().await, Ok(None)) }).await;
}

#[tokio::test]
async fn files_a_manager_scans_or_imports_are_identified_as_one_identify_call() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Candidate, IdentifyItem};
    use std::sync::{Arc, Mutex};

    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(Vec::<(String, serde_json::Value)>::new()));
    let seen = asked.clone();
    server.answer_broker(move |req| {
        seen.lock().unwrap().push((req.capability.clone(), req.payload.clone()));
        let payload = match req.capability.as_str() {
            "identify.hints" => json!({ "items": [
                { "key": "1", "external_ids": { "isbn": "9" }, "detail": "listed as Beta" }
            ] }),
            "llm" => json!({ "json": { "files": [
                { "file": "alpha.epub", "title": "Alpha Book", "confidence": 0.9 }
            ] } }),
            _ => json!({}),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let file = |name: &str| Some((std::path::PathBuf::from(name), Default::default()));
            // The last, a file it has already, isn't asked about.
            let files = [file("alpha.epub"), file("beta.epub"), file("notes.txt"), None];
            let named = palantarr_manager::identify_files("book", &files, |item: &IdentifyItem| {
                let sure = item.name.starts_with("beta");
                (item.name.ends_with(".epub") && item.media_type.as_deref() == Some("book")).then(|| Candidate {
                    media_type: "book".into(),
                    title: item.name.trim_end_matches(".epub").into(),
                    confidence: if sure { 80 } else { 20 },
                    ..Default::default()
                })
            })
            .await;
            let titles: Vec<Option<&str>> = named.iter().map(|c| c.as_ref().map(|c| c.title.as_str())).collect();
            // The assistant's answer outranks the name it was asked about.
            assert_eq!(titles, [Some("Alpha Book"), Some("beta"), None, None]);
            assert_eq!(named[1].as_ref().unwrap().external_ids.get("isbn").map(String::as_str), Some("9"));

            let asked = asked.lock().unwrap().clone();
            let of = |cap: &str| asked.iter().filter(|(c, _)| c == cap).map(|(_, p)| p.clone()).collect::<Vec<_>>();
            // Once each for all the files: hints about the manager's, the
            // assistant about the unsettled one.
            let hints = of("identify.hints");
            assert_eq!(hints.len(), 1, "{asked:?}");
            assert_eq!(hints[0]["items"].as_array().unwrap().len(), 2, "{hints:?}");
            let llm = of("llm");
            assert_eq!(llm.len(), 1, "{asked:?}");
            let prompt = llm[0]["prompt"].as_str().unwrap();
            assert!(prompt.contains("alpha.epub") && !prompt.contains("beta.epub"), "{prompt}");
        })
        .await;
}

#[tokio::test]
async fn an_import_reports_what_its_file_disagrees_with_and_what_it_reads_as() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Candidate, IdentifyItem};

    let server = FakeServer::start().await;
    server.answer_broker(|req| {
        let payload = match req.capability.as_str() {
            "identify.hints" => json!({ "items": [
                { "key": "0", "external_ids": { "isbn": "2" }, "detail": "listed as Gamma" }
            ] }),
            "llm" => json!({ "json": { "files": [
                { "file": "alpha.epub", "title": "Gamma", "confidence": 1.0 }
            ] } }),
            _ => json!({}),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let ids = std::collections::BTreeMap::from([("isbn".to_owned(), "1".to_owned())]);
            let files = [(std::path::PathBuf::from("alpha.epub"), ids)];
            let doubts = palantarr_manager::doubts(&book("Alpha", None), &files, |item: &IdentifyItem| {
                Some(Candidate {
                    media_type: "book".into(),
                    title: "Alpha".into(),
                    external_ids: item.external_ids.clone(),
                    confidence: 60,
                    ..Default::default()
                })
            })
            .await;
            assert_eq!(doubts.len(), 1);
            let said: Vec<_> =
                doubts[0].said.iter().map(|e| (e.signal.as_str(), e.detail.as_str(), e.agrees)).collect();
            assert!(said.contains(&("hint", "p: listed as Gamma: isbn 2, not 1", false)), "{said:?}");
            assert!(said.contains(&("reads_as", "it reads as Gamma", false)), "{said:?}");
        })
        .await;
}

/// A `book` candidate titled `title`, of `year`: a title an import is for.
fn book(title: &str, year: Option<i32>) -> palantarr_sdk::Candidate {
    palantarr_sdk::Candidate { media_type: "book".into(), title: title.into(), year, ..Default::default() }
}

#[tokio::test]
async fn an_import_reports_a_year_its_file_disagrees_with_without_refusing_it() {
    use palantarr_sdk::{Candidate, IdentifyItem};
    let server = FakeServer::start().await;
    server
        .within(async {
            let files = [(std::path::PathBuf::from("alpha.epub"), Default::default())];
            let d = palantarr_manager::doubts(&book("Alpha", Some(2001)), &files, |_: &IdentifyItem| {
                Some(Candidate { year: Some(2024), confidence: 80, ..book("Alpha", None) })
            })
            .await;
            let year = d[0].said.iter().find(|e| e.signal == "year").unwrap_or_else(|| panic!("{d:?}"));
            assert_eq!((year.detail.as_str(), year.agrees), ("it reads as 2024, not 2001", false));
            // Reported, not refused: as sure as it was, and not doubted.
            assert_eq!((d[0].sure, d[0].doubted()), (80, None));
            // Of the same year, or with none, nothing is said of it.
            let d = palantarr_manager::doubts(&book("Alpha", Some(2001)), &files, |_: &IdentifyItem| {
                Some(Candidate { confidence: 80, ..book("Alpha", None) })
            })
            .await;
            assert_eq!(d[0].said, []);
        })
        .await;
}

#[tokio::test]
async fn an_import_records_each_disagreement_in_its_history_entry() {
    use palantarr_sdk::Evidence;
    FakeServer::serving(async {
        let h = History::default();
        let linked = |to: &str| palantarr_manager::Placed {
            came_as: String::new(),
            path: to.into(),
            method: palantarr_file_ops::ImportMethod::Hardlink,
            size_bytes: None,
            recycled: None,
        };
        let against =
            |signal: &str, detail: &str| Evidence { signal: signal.into(), detail: detail.into(), agrees: false };
        let said = [against("runtime", "runs 3 min, not its 170"), against("year", "it reads as 2024, not 2001")];
        h.imported("Alpha", Some("1080p".into()), &linked("Alpha/alpha.mkv"), &said).await;
        h.imported("Beta", None, &linked("Beta/beta.mkv"), &[]).await;
        let all = h.list().await.unwrap();
        let (beta, alpha) = (&all[0], &all[1]);
        assert_eq!((alpha.event_type.as_str(), alpha.quality.as_deref()), ("imported", Some("1080p")));
        assert_eq!(alpha.disagrees, said);
        assert_eq!(
            alpha.details.as_deref(),
            Some(
                "Imported via Hardlink to Alpha/alpha.mkv; the file disagrees: runs 3 min, not its 170; \
                 it reads as 2024, not 2001"
            )
        );
        assert_eq!(
            (beta.details.as_deref(), beta.disagrees.len()),
            (Some("Imported via Hardlink to Beta/beta.mkv"), 0)
        );
    })
    .await;
}

#[test]
fn a_searchs_best_is_the_first_taken_and_nothing_found_while_an_indexer_failed_is_a_failure() {
    use palantarr_manager::releases::{self, Judged, ReleaseSearch};
    use palantarr_sdk::{Failure, Release, runtime::PluginError};
    let judged = |title: &str, rejected: Option<&str>| Judged {
        candidate: Release { title: title.into(), ..Default::default() },
        quality: "q".into(),
        score: 1,
        rejected: rejected.map(Into::into),
    };
    let failed = vec![Failure::new("idx-a", "timed out")];
    let found = |releases, failures| Ok(ReleaseSearch { releases, failures });
    let picked = |g: releases::Grab| g.picked.map(|j| j.candidate.title);

    let grab = releases::best(found(vec![judged("a", Some("blocklisted")), judged("b", None)], failed.clone()));
    assert_eq!((picked(grab.clone()).as_deref(), grab.failed), (Some("b"), None));
    assert!(releases::best(found(vec![judged("a", Some("no"))], vec![])) == releases::Grab::default());
    let unset = Failure::not_set_up("idx-b", "not configured: URL");
    let grab = releases::best(found(vec![judged("a", Some("no"))], vec![failed[0].clone(), unset.clone()]));
    assert_eq!(grab.failed.as_deref(), Some("Search failed: idx-a: timed out"));
    let none_set_up = ReleaseSearch { releases: vec![], failures: vec![unset] };
    assert!(none_set_up.unanswered().is_empty(), "nothing to search again for");
    assert_eq!(releases::best(Ok(none_set_up)).failed, None, "one not set up isn't a failure");
    let grab = releases::best(Err(PluginError::Upstream("broker down".into())));
    assert!(grab.failed.is_some_and(|why| why.starts_with("Search failed: ") && why.contains("broker down")));
}

#[test]
fn a_files_own_metadata_names_it_its_name_and_folders_agreeing_or_not() {
    use palantarr_manager::{Named, Weighed, path::Above};
    let named = |t: &str| Named { title: t.into(), ..Default::default() };
    let reads = |f: &str| Some(named(f));
    let item = palantarr_sdk::IdentifyItem { key: "1".into(), name: "x.cbz".into(), ..Default::default() };
    let above = [Above { name: "Saga".into(), up: 1 }];

    let mut w = Weighed::default();
    let embedded = Named { year: Some(2012), ..named("Saga") };
    let n = w.embedded("ComicInfo", embedded, named("Saga"), &above, reads);
    let c = w.candidate(&item, "comic", n, vec![], Default::default(), |_| None);
    let said: Vec<_> = c.evidence.iter().map(|e| (e.signal.as_str(), e.detail.as_str(), e.agrees)).collect();
    assert_eq!(
        said,
        [
            ("embedded", "its ComicInfo names Saga", true),
            ("name", "its name agrees", true),
            ("path", "Saga agrees, 1 up", true),
            ("embedded", "a year", true),
        ]
    );
    assert_eq!((c.title.as_str(), c.year, c.confidence), ("Saga", Some(2012), 95));

    // A name reading as another title disagrees; the embedded title stands.
    let mut w = Weighed::default();
    let n = w.embedded("ComicInfo", named("Saga"), named("Paper Girls"), &[], reads);
    assert_eq!(n.title, "Saga");
    let c = w.candidate(&item, "comic", n, vec![], Default::default(), |_| None);
    assert!(c.evidence.iter().any(|e| !e.agrees && e.detail == "its name says Paper Girls"), "{c:?}");
    assert_eq!(c.confidence, 35);
}

#[test]
fn a_folder_inside_the_file_names_it_before_the_folders_above() {
    use palantarr_manager::{Named, Weighed, path::Above};
    let named = |t: &str| Named { title: t.into(), ..Default::default() };
    let above = [Above { name: "All Top Comics 006".into(), up: 0 }, Above { name: "All Top Comics".into(), up: 1 }];
    let mut w = Weighed::default();
    let n = w.named(named("001"), &above, |f| Some(named(f.trim_end_matches(" 006")))).unwrap();
    assert_eq!(n.title, "All Top Comics");
    let said: Vec<_> = w.evidence.iter().map(|e| e.detail.as_str()).collect();
    assert_eq!(said, ["All Top Comics 006 names it, inside it", "All Top Comics agrees, 1 up"]);
}

/// A file's identity, as `identify` reads it: one item, a candidate for it,
/// and its file at `path`.
fn identifying(path: &std::path::Path) -> (serde_json::Value, palantarr_sdk::Candidate) {
    let item = palantarr_sdk::IdentifyItem {
        key: "1".into(),
        name: "Film.2001.mkv".into(),
        path: Some(path.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let c = palantarr_sdk::Candidate { media_type: "movie".into(), title: "Film".into(), ..Default::default() };
    (json!(palantarr_sdk::IdentifyRequest { items: vec![item] }), c)
}

/// What a file's headers say is read on a blocking thread, not the runtime's.
#[test]
fn a_files_headers_are_read_off_the_runtime() {
    let tmp = palantarr_sdk::testing::TempDir::new("manager-probe");
    let file = tmp.path().join("Film.2001.mkv");
    std::fs::write(&file, b"not a container").unwrap();
    let (payload, c) = identifying(&file);
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    rt.block_on(palantarr_manager::identify(payload, |_| Some(c.clone()))).unwrap();
    assert!(started.load(std::sync::atomic::Ordering::SeqCst) > 0);
}

/// An asset's bytes are read on a blocking thread, not the runtime's.
#[test]
fn an_assets_range_is_read_off_the_runtime() {
    let tmp = palantarr_sdk::testing::TempDir::new("manager-range");
    let file = tmp.path().join("clip.mp4");
    std::fs::write(&file, b"0123456789").unwrap();
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    let read =
        rt.block_on(palantarr_manager::assets::read_file_range(&file, Some("bytes=2-5"), "video/mp4", "clip.mp4"));
    assert_eq!(read.unwrap().bytes, b"2345");
    assert!(started.load(std::sync::atomic::Ordering::SeqCst) > 0);
}

/// A file's hash, sent with it to `identify.hints`, is read on a blocking
/// thread, not the runtime's: one has started by the time the hints are
/// asked (before its headers are read).
#[test]
fn a_files_hash_is_read_off_the_runtime() {
    use std::sync::atomic::Ordering::SeqCst;
    let tmp = palantarr_sdk::testing::TempDir::new("manager-hash");
    let file = tmp.path().join("Film.2001.mkv");
    std::fs::write(&file, b"not a container").unwrap();
    let (payload, c) = identifying(&file);
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    let (before, asked) = rt.block_on(async {
        let server = FakeServer::start().await;
        let asked = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (seen, counted) = (asked.clone(), started.clone());
        server.answer_broker(move |a| {
            if a.capability == "identify.hints" {
                *seen.lock().unwrap() = Some((counted.load(SeqCst), a.payload.clone()));
            }
            Ok(palantarr_sdk::BrokerResponse { answers: vec![], failures: vec![] })
        });
        let before = started.load(SeqCst);
        server.within(palantarr_manager::identify(payload, |_| Some(c.clone()))).await.unwrap();
        (before, asked.lock().unwrap().take())
    });
    let (then, hinted) = asked.expect("identify.hints asked");
    assert!(hinted["items"][0]["hashes"].as_object().is_some_and(|h| !h.is_empty()), "{hinted}");
    assert!(then > before, "{then} threads started by the hints, {before} before");
}

#[test]
fn a_scans_outcome_says_what_it_did_and_fails_with_what_failed() {
    use palantarr_manager::Scanned;
    let failures = vec!["a.mkv: permission denied".to_owned(), "b.mkv: invalid renameTemplate".to_owned()];
    let scan = Scanned {
        covers: Default::default(),
        files: (3, "video file(s)"),
        matched: Some((2, "episode match(es)")),
        imported: 1,
        held: 0,
        extras: 0,
        missing: 0,
        broken: &[],
        unread: 0,
        total: (4, "series"),
        identifying: &Default::default(),
        failures: &[],
        skipped: &[],
    };
    let done = scan.outcome();
    assert!(done.ok);
    assert_eq!(done.message, "Scanned 3 video file(s), 2 episode match(es), 1 import(s); 4 total series.");
    let failed = Scanned { matched: None, failures: &failures, ..scan }.outcome();
    assert!(!failed.ok);
    assert_eq!(
        failed.message,
        "Scanned 3 video file(s), 1 import(s); 4 total series. 2 failed: a.mkv: permission denied; \
         b.mkv: invalid renameTemplate."
    );
    let unread = Scanned { unread: 5, ..scan }.outcome();
    assert!(unread.ok, "what's left to read fails nothing");
    assert!(
        unread.message.ends_with("4 total series. 5 file(s) still to read, by the next scans."),
        "{}",
        unread.message
    );
    let extras = Scanned { extras: 2, ..scan }.outcome().message;
    assert!(extras.ends_with("4 total series. 2 extra(s) with their titles."), "{extras}");
    let broken = vec!["d.mkv: it's cut short".to_owned()];
    let cut = Scanned { broken: &broken, ..scan }.outcome();
    assert!(cut.ok, "a broken file fails nothing");
    assert!(cut.message.ends_with("4 total series. 1 file(s) can't be whole."), "{}", cut.message);
    assert_eq!(cut.details, ["Broken: d.mkv: it's cut short"]);
    let skipped = vec!["c.mkv: no series matches \"C\"".to_owned()];
    let passed_over = Scanned { skipped: &skipped, ..scan }.outcome();
    assert!(passed_over.ok, "a skip fails nothing");
    assert_eq!(
        passed_over.message,
        "Scanned 3 video file(s), 2 episode match(es), 1 import(s); 4 total series. 1 skipped: \
         c.mkv: no series matches \"C\"."
    );
}

#[test]
fn a_scans_message_names_a_few_of_what_it_skipped_and_its_details_all() {
    let many = |what: &str| (1..=40).map(|n| format!("{n}.mkv: {what}")).collect::<Vec<_>>();
    let (failures, skipped) = (many("unreadable"), many("no series matches it"));
    let summary = palantarr_manager::ScanSummary { failures, skipped, ..Default::default() };
    let words = palantarr_manager::Scanning { files: "video file(s)", matched: None, titles: "series" };
    let said = summary.outcome(&words);
    assert_eq!(
        said.message,
        "Scanned 0 video file(s), 0 import(s); 0 total series. 40 skipped: 1.mkv: no series matches it; 2.mkv: no \
         series matches it; 3.mkv: no series matches it; and 37 more. 40 failed: 1.mkv: unreadable; 2.mkv: \
         unreadable; 3.mkv: unreadable; and 37 more."
    );
    assert_eq!(said.details.len(), 80);
    assert_eq!(
        (&*said.details[0], &*said.details[79]),
        ("Failed: 1.mkv: unreadable", "Skipped: 40.mkv: no series matches it")
    );
}

#[tokio::test]
async fn a_scans_files_are_those_it_takes_and_a_folder_it_cant_read_is_a_failure() {
    use palantarr_manager::testing::Unreadable;
    let tmp = palantarr_sdk::testing::TempDir::new("scan-files");
    let root = tmp.path();
    for rel in ["a/x.mkv", "a/y.txt", "locked/z.mkv"] {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
    }
    let _locked = Unreadable::dir(&root.join("locked"));
    let mut failures = vec![];
    let video = |p: &std::path::Path| p.extension().is_some_and(|e| e == "mkv");
    assert_eq!(palantarr_manager::files_in(root, 3, video, &mut failures).await, [root.join("a/x.mkv")]);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].starts_with(&root.join("locked").display().to_string()), "{failures:?}");
}

#[test]
fn a_managers_jobs_outlast_the_servers_default_minute() {
    let jobs = palantarr_manager::jobs(
        ("Scan film library", "Scan it."),
        "Take the feed.",
        ("wanted-search", "Search wanted films", "Search them."),
    );
    let ids: Vec<_> = jobs.iter().map(|j| (j.id.as_str(), j.interval_secs)).collect();
    assert_eq!(
        ids,
        [("scan", Some(900)), ("rss-sync", Some(900)), ("wanted-search", Some(3600)), ("search-retry", Some(300))]
    );
    assert!(jobs.iter().all(|j| j.timeout_secs == Some(palantarr_manager::JOB_TIMEOUT_SECS)), "{jobs:?}");
    const { assert!(palantarr_manager::JOB_TIMEOUT_SECS > 60) };
}

#[tokio::test]
async fn a_managers_job_is_run_by_its_id_and_only_that_one() {
    use palantarr_sdk::{JobOutcome, runtime::PluginError};
    let run = |id: &'static str, rss: Result<palantarr_manager::RssSyncSummary, PluginError>| async move {
        let ran = |what: &str| std::future::ready(Ok(JobOutcome::ok(what.to_owned())));
        let search = ("wanted-search", ran("searched"));
        palantarr_manager::run_job(id, ran("scanned"), std::future::ready(rss), search, ran("retried")).await
    };
    let synced = palantarr_manager::RssSyncSummary { releases: 3, grabbed: 1, failures: vec![] };
    assert_eq!(run("scan", Ok(synced.clone())).await.unwrap().message, "scanned");
    assert_eq!(run("wanted-search", Ok(synced.clone())).await.unwrap().message, "searched");
    assert_eq!(run("search-retry", Ok(synced.clone())).await.unwrap().message, "retried");
    assert_eq!(run("rss-sync", Ok(synced)).await.unwrap().message, "3 release(s) in the feed, grabbed 1.");
    let failed = run("rss-sync", Err(PluginError::Upstream("no indexers".into()))).await;
    assert!(matches!(failed, Err(PluginError::Upstream(ref e)) if e == "no indexers"), "{failed:?}");
    let other = run("search-missing", Ok(Default::default())).await;
    assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
}

#[test]
fn an_nfo_lends_its_ids_only_to_the_title_it_names() {
    use palantarr_manager::{Named, Weighed};
    use palantarr_titles::ids::Nfo;
    let item = palantarr_sdk::IdentifyItem { key: "1".into(), name: "Heat.mkv".into(), ..Default::default() };
    let heat = || Named { title: "Heat".into(), ..Default::default() };
    let nfo = |titles: &[&str]| Nfo {
        titles: titles.iter().map(|t| (*t).into()).collect(),
        ids: [("tmdb".to_owned(), "949".to_owned())].into(),
    };
    let weighed = |nfo: Nfo| Weighed::default().candidate(&item, "movie", heat(), vec![], nfo, |_| None);

    // Naming the same title, it lends them.
    let c = weighed(nfo(&["Heat"]));
    assert_eq!(c.external_ids.get("tmdb").map(String::as_str), Some("949"));
    assert!(c.evidence.iter().any(|e| e.signal == "nfo" && e.agrees), "{c:?}");

    // Naming another, it disagrees and lends nothing.
    let c = weighed(nfo(&["Arrival"]));
    assert!(c.external_ids.is_empty(), "{c:?}");
    assert!(c.evidence.iter().any(|e| e.signal == "nfo" && !e.agrees && e.detail == "its .nfo names Arrival"), "{c:?}");

    // Naming none, nothing holds its ids to this file: none lent.
    let c = weighed(nfo(&[]));
    assert!(c.external_ids.is_empty(), "{c:?}");
    assert!(c.evidence.iter().all(|e| e.signal != "nfo"), "{c:?}");

    // Unless they agree with ids the file already has.
    let item = palantarr_sdk::IdentifyItem { external_ids: [("tmdb".to_owned(), "949".to_owned())].into(), ..item };
    let c = Weighed::default().candidate(&item, "movie", heat(), vec![], nfo(&[]), |_| None);
    assert!(c.evidence.iter().any(|e| e.signal == "nfo" && e.agrees), "{c:?}");
}

#[tokio::test]
async fn a_file_that_reads_as_its_title_surely_enough_is_not_doubted() {
    use palantarr_sdk::{Candidate, IdentifyItem};
    let server = FakeServer::start().await;
    server
        .within(async {
            let files = [(std::path::PathBuf::from("alpha.epub"), Default::default())];
            let as_sure = |sure: u8, title: &'static str| {
                move |_: &IdentifyItem| {
                    Some(Candidate {
                        media_type: "book".into(),
                        title: title.into(),
                        confidence: sure,
                        ..Default::default()
                    })
                }
            };
            let d = palantarr_manager::doubts(&book("Alpha", None), &files, as_sure(80, "Alpha")).await;
            assert_eq!((d[0].sure, d[0].doubted()), (80, None));
            let d = palantarr_manager::doubts(&book("Alpha", None), &files, as_sure(40, "Alpha")).await;
            assert_eq!(d[0].doubted().as_deref(), Some("not sure it's Alpha: 40"));
            // Read as another, the title asked for is no candidate: 0.
            let d = palantarr_manager::doubts(&book("Alpha", None), &files, as_sure(90, "Gamma")).await;
            assert_eq!(d[0].sure, 0);
            assert_eq!(d[0].doubted().as_deref(), Some("it reads as Gamma"));
            // Nothing read it: nothing doubts it either.
            let d = palantarr_manager::doubts(&book("Alpha", None), &files, |_: &IdentifyItem| None).await;
            assert_eq!(d[0].doubted(), None);
        })
        .await;
}

#[tokio::test]
async fn a_doubted_file_waits_for_a_person_where_someone_reviews_imports() {
    use palantarr_manager::Doubt;
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Candidate, DownloadReview};
    let server = FakeServer::start().await;
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<DownloadReview>::new()));
    let seen = asked.clone();
    let reviewing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let on = reviewing.clone();
    server.answer_broker(move |req| {
        assert_eq!(req.capability, "download.review");
        if !on.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(BrokerResponse::default());
        }
        seen.lock().unwrap().push(serde_json::from_value(req.payload.clone()).unwrap());
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "inbox".into(), payload: json!({ "held": true }) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let history = History::default();
            let alpha = || Candidate {
                media_type: "book".into(),
                title: "Alpha".into(),
                year: Some(2001),
                ..Default::default()
            };
            let gamma =
                Candidate { media_type: "book".into(), title: "Gamma".into(), confidence: 90, ..Default::default() };
            let doubt = Doubt {
                said: vec![palantarr_sdk::Evidence {
                    signal: "reads_as".into(),
                    detail: "it reads as Gamma".into(),
                    agrees: false,
                }],
                sure: 0,
                candidates: vec![gamma.clone()],
                ..Default::default()
            };
            let file = std::path::Path::new("alpha.epub");

            assert!(palantarr_manager::held("books", "Alpha", alpha(), file, &doubt, &history).await);
            let review = asked.lock().unwrap().remove(0);
            assert_eq!((review.importer.as_str(), review.path.as_str()), ("books", "alpha.epub"));
            assert_eq!(review.asks, "it reads as Gamma");
            // The title it was fetched for is among them, for a person to confirm.
            let titles: Vec<_> = review.candidates.iter().map(|c| (c.title.as_str(), c.year)).collect();
            assert_eq!(titles, [("Gamma", None), ("Alpha", Some(2001))]);
            let said = history.list().await.unwrap();
            assert_eq!((said[0].event_type.as_str(), said[0].title.as_str()), ("held", "Alpha"));
            assert_eq!(said[0].details.as_deref(), Some("Waiting for a person: it reads as Gamma"));

            // Sure enough, it isn't asked.
            let sure = Doubt {
                sure: 80,
                candidates: vec![Candidate { title: "Alpha".into(), confidence: 80, ..gamma }],
                ..Default::default()
            };
            assert!(!palantarr_manager::held("books", "Alpha", alpha(), file, &sure, &history).await);
            assert!(asked.lock().unwrap().is_empty());

            // With nobody to review it, it's imported as before.
            reviewing.store(false, std::sync::atomic::Ordering::SeqCst);
            assert!(!palantarr_manager::held("books", "Alpha", alpha(), file, &doubt, &history).await);
        })
        .await;
}

/// An import weighed: a doubted file waits for a person unless it may
/// not (a person's pick); else what it disagrees with is said.
#[tokio::test]
async fn an_import_doubted_waits_for_a_person_unless_one_picked_it() {
    use palantarr_manager::{Described, weigh_import};
    use palantarr_sdk::{Candidate, IdentifyItem};
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let history = History::default();
            let file = std::path::Path::new("alpha.epub");
            let alpha = Described {
                title: "Alpha".into(),
                year: Some(2001),
                external_ids: [("isbn".to_owned(), "1".to_owned())].into(),
                ..Default::default()
            }
            .candidate("book");
            assert_eq!(
                (alpha.media_type.as_str(), alpha.title.as_str(), alpha.year, alpha.external_ids.len()),
                ("book", "Alpha", Some(2001), 1)
            );
            let reads_as = |title: &'static str| {
                move |_: &IdentifyItem| {
                    Some(Candidate {
                        media_type: "book".into(),
                        title: title.into(),
                        confidence: 90,
                        ..Default::default()
                    })
                }
            };

            let held = weigh_import("books", "Alpha", alpha.clone(), file, true, &history, reads_as("Gamma")).await;
            assert_eq!(held, None);
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!((review.importer.as_str(), review.asks.as_str()), ("books", "it reads as Gamma"));

            let picked = weigh_import("books", "Alpha", alpha.clone(), file, false, &history, reads_as("Gamma")).await;
            let said = picked.unwrap().into_iter().map(|e| e.detail).collect::<Vec<_>>();
            assert_eq!(said, ["it reads as Gamma"]);
            let sure = weigh_import("books", "Alpha", alpha, file, true, &history, reads_as("Alpha")).await;
            assert_eq!(sure, Some(vec![]));
            assert!(reviewed.lock().unwrap().is_empty());
        })
        .await;
}

/// What an import's caller asks for never waits: it's imported.
#[test]
fn an_import_never_held_is_its_title_and_one_held_an_error() {
    assert_eq!(palantarr_manager::unheld(Some(7)).unwrap(), 7);
    assert!(palantarr_manager::unheld::<u8>(None).unwrap_err().to_string().contains("held for a person"));
}

#[test]
fn a_held_file_keeps_its_blocklist_and_the_release_it_came_from() {
    let mut grabs = palantarr_manager::Grabs::default();
    grabs.grabbed("Alpha.2001.1080p.WEB-DL.x264-GRP");
    grabs.arrived(None);
    grabs.block("Alpha.2001.720p.HDTV-BAD", "fake");
    grabs.grabbed("Alpha.2001.2160p.WEB-DL-GRP");

    let same = grabs.clone().held(true);
    assert!(same.grabbed.is_empty() && same.grabbed_from.is_empty(), "nothing's being fetched: {same:?}");
    assert_eq!(same.imported_name(), Some("Alpha.2001.1080p.WEB-DL.x264-GRP"));
    assert!(same.blocks("Alpha.2001.720p.HDTV-BAD"));

    let other = grabs.held(false);
    assert_eq!(other.imported_name(), None, "another file didn't come from that release");
    assert!(other.blocks("Alpha.2001.720p.HDTV-BAD"));
}

#[tokio::test]
async fn a_file_of_the_library_is_moved_where_its_template_says_not_copied() {
    use palantarr_file_ops::TemplateContext;
    use palantarr_sdk::testing::TempDir;

    let lib = TempDir::new("manager-place-within");
    let root = lib.path().join("Library");
    std::fs::create_dir_all(root.join("unsorted")).unwrap();
    let src = root.join("unsorted/alpha.mkv");
    std::fs::write(&src, b"alpha").unwrap();
    let ctx = TemplateContext::new().with("title", "Alpha").with("ext", "mkv");

    let placed = place(&root, "{title}/{title}.{ext}", &ctx, &src).await.unwrap();
    assert_eq!(placed.path, "Alpha/Alpha.mkv");
    assert_eq!(std::fs::read(root.join("Alpha/Alpha.mkv")).unwrap(), b"alpha");
    assert!(!src.exists(), "no second copy left in the library");

    // Already where its template says, it stays.
    let again = place(&root, "{title}/{title}.{ext}", &ctx, &root.join("Alpha/Alpha.mkv")).await;
    assert_eq!(again.unwrap().size_bytes, Some(5));
    assert_eq!(std::fs::read(root.join("Alpha/Alpha.mkv")).unwrap(), b"alpha");
}

#[tokio::test]
async fn a_scans_new_file_it_doubts_waits_for_a_person_once_until_it_changes() {
    use palantarr_manager::{History, Scan, scan_files};
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Candidate, DownloadReview, IdentifyItem, testing::TempDir};
    use std::sync::{Arc, Mutex, atomic::AtomicBool, atomic::Ordering};

    let server = FakeServer::start().await;
    let reviewed = Arc::new(Mutex::new(Vec::<DownloadReview>::new()));
    let seen = reviewed.clone();
    let reviewing = Arc::new(AtomicBool::new(true));
    let on = reviewing.clone();
    server.answer_broker(move |req| {
        if req.capability != "download.review" || !on.load(Ordering::SeqCst) {
            return Ok(BrokerResponse::default());
        }
        seen.lock().unwrap().push(serde_json::from_value(req.payload.clone()).unwrap());
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "inbox".into(), payload: json!({ "held": true }) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("manager-scan-held");
            let (alpha, beta) = (tmp.path().join("alpha.epub"), tmp.path().join("beta.epub"));
            std::fs::write(&alpha, b"alpha").unwrap();
            std::fs::write(&beta, b"beta").unwrap();
            let files = [Some((alpha.clone(), Default::default())), Some((beta.clone(), Default::default())), None];
            let named = Arc::new(Mutex::new(Vec::<String>::new()));
            // Alpha's name says too little; Beta's is sure.
            let name = |item: &IdentifyItem| {
                named.lock().unwrap().push(item.name.clone());
                let (title, confidence) = if item.name.starts_with("alpha") { ("Alpha", 40) } else { ("Beta", 80) };
                Some(Candidate { media_type: "book".into(), title: title.into(), confidence, ..Default::default() })
            };
            let history = History::default();
            let scan = || async {
                scan_files("books", "book", &files, &history, name, &mut Default::default(), &mut vec![]).await
            };

            let found = scan().await.unwrap();
            assert_eq!(found[0], Scan::Held);
            assert!(matches!(&found[1], Scan::New(Some(c)) if c.title == "Beta"), "{found:?}");
            assert_eq!(found[2], Scan::Kept);
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!((review.importer.as_str(), review.path.as_str()), ("books", alpha.to_str().unwrap()));
            assert_eq!(review.asks, "not sure it's Alpha: 40");
            assert_eq!(history.list().await.unwrap()[0].event_type, "held");

            // Still waiting, unchanged: neither identified nor asked again.
            named.lock().unwrap().clear();
            assert_eq!(scan().await.unwrap()[0], Scan::Held);
            assert!(reviewed.lock().unwrap().is_empty());
            assert_eq!(*named.lock().unwrap(), ["beta.epub"]);

            // Changed, it's asked again.
            std::fs::write(&alpha, b"alpha, longer").unwrap();
            assert_eq!(scan().await.unwrap()[0], Scan::Held);
            assert_eq!(reviewed.lock().unwrap().len(), 1);

            // With nobody to ask, it's new like any other.
            reviewing.store(false, Ordering::SeqCst);
            std::fs::write(&alpha, b"alpha, again").unwrap();
            assert!(matches!(&scan().await.unwrap()[0], Scan::New(Some(c)) if c.title == "Alpha"));
        })
        .await;
}

#[tokio::test]
async fn what_a_scan_asked_a_person_is_taken_back_once_whoever_has_it_answers() {
    use palantarr_manager::{Collection, History, Waiting, scan_files, take_back, wait_for_person};
    use palantarr_sdk::{DownloadReview, testing::TempDir};
    use std::{collections::HashSet, sync::atomic::AtomicBool, sync::atomic::Ordering};

    let server = FakeServer::start().await;
    let (reviewed, down) =
        (palantarr_manager::testing::Reviewed::default(), std::sync::Arc::new(AtomicBool::new(false)));
    let (seen, is_down) = (reviewed.clone(), down.clone());
    server.answer_broker(move |req| {
        let answer = palantarr_manager::testing::review(req, &seen).unwrap_or_default();
        if is_down.load(Ordering::SeqCst) { Err("it isn't answering".into()) } else { Ok(answer) }
    });
    server
        .within(async {
            let tmp = TempDir::new("manager-taken-back");
            let (alpha, beta) = (tmp.path().join("alpha.epub"), tmp.path().join("beta.epub"));
            let history = History::default();
            for file in [&alpha, &beta] {
                std::fs::write(file, b"a book").unwrap();
                assert!(wait_for_person("books", "A Book", file, vec![], "not sure", &history).await.unwrap());
            }
            reviewed.lock().unwrap().clear();
            let waiting = async || {
                let kept = Collection::<Waiting>::default().list().await.unwrap();
                kept.into_iter().map(|w| w.path).collect::<HashSet<_>>()
            };
            // A scan finds `alpha` to be nothing to ask about, `beta` still is.
            let scan = async || {
                let mut failures = vec![];
                take_back("books", &HashSet::from([alpha.clone()]), &mut failures).await.unwrap();
                let files = [Some((beta.clone(), Default::default()))];
                let asking = &mut Default::default();
                scan_files("books", "book", &files, &history, |_| None, asking, &mut vec![]).await.unwrap();
                failures
            };
            let path = |file: &std::path::Path| file.to_string_lossy().into_owned();

            down.store(true, Ordering::SeqCst);
            let failures = scan().await;
            assert!(failures.len() == 1 && failures[0].contains("alpha.epub"), "{failures:?}");
            assert_eq!(waiting().await, HashSet::from([path(&alpha), path(&beta)]), "to be told of yet");

            down.store(false, Ordering::SeqCst);
            assert_eq!(scan().await, Vec::<String>::new());
            assert_eq!(waiting().await, HashSet::from([path(&beta)]));
            let taken_back =
                DownloadReview { importer: "books".into(), path: path(&alpha), withdrawn: true, ..Default::default() };
            assert_eq!(*reviewed.lock().unwrap(), [taken_back.clone(), taken_back]);
            assert!(alpha.is_file(), "the file is left where it is");
        })
        .await;
}

/// A scan's `count` new files, each named a book, scanned with the broker
/// answering `identify.hints` by `hints` (the items asked): how many
/// items each call asked about, and the scan's failures.
async fn scanned_with_hints(
    count: usize,
    hints: impl Fn(usize) -> Result<palantarr_sdk::BrokerResponse, String> + Send + Sync + 'static,
) -> (Vec<usize>, Vec<String>) {
    use palantarr_sdk::{BrokerResponse, Candidate, IdentifyItem};
    use std::sync::{Arc, Mutex};

    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(Vec::<usize>::new()));
    let seen = asked.clone();
    server.answer_broker(move |req| {
        if req.capability != "identify.hints" {
            return Ok(BrokerResponse::default());
        }
        let items = req.payload["items"].as_array().unwrap().len();
        seen.lock().unwrap().push(items);
        hints(items)
    });
    let failures = server
        .within(async {
            let files: Vec<_> = (0..count)
                .map(|n| Some((std::path::PathBuf::from(format!("b{n}.epub")), Default::default())))
                .collect();
            let name = |item: &IdentifyItem| {
                Some(Candidate {
                    media_type: "book".into(),
                    title: item.name.clone(),
                    confidence: 90,
                    ..Default::default()
                })
            };
            let mut failures = vec![];
            let asking = &mut palantarr_manager::Asking::scan(&History::default());
            palantarr_manager::scan_files("books", "book", &files, &History::default(), name, asking, &mut failures)
                .await
                .unwrap();
            failures
        })
        .await;
    let asked = asked.lock().unwrap().clone();
    (asked, failures)
}

#[tokio::test]
async fn a_scan_asks_for_hints_in_batches_and_counts_what_failed() {
    use palantarr_manager::HINTS_PER_CALL;
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure};

    let (asked, failures) = scanned_with_hints(HINTS_PER_CALL + 1, |_| {
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "odd".into(), payload: json!("not hints") }],
            failures: vec![Failure::new("slow", "timed out")],
        })
    })
    .await;
    assert_eq!(asked, [HINTS_PER_CALL, 1]);
    // Each once, however many batches said it.
    assert_eq!(failures.len(), 2, "{failures:?}");
    assert!(failures.contains(&"slow: timed out".to_owned()), "{failures:?}");
    assert!(failures.iter().any(|f| f.starts_with("odd: unreadable hints")), "{failures:?}");
}

#[tokio::test]
async fn a_scan_stops_asking_for_hints_when_nobody_gives_them() {
    use palantarr_manager::HINTS_PER_CALL;

    // Nobody offers them: asked once, nothing failed.
    let (asked, failures) =
        scanned_with_hints(HINTS_PER_CALL * 2, |_| Ok(palantarr_sdk::BrokerResponse::default())).await;
    assert_eq!(asked, [HINTS_PER_CALL]);
    assert!(failures.is_empty(), "{failures:?}");

    // The server failing: asked once, and a failure.
    let (asked, failures) = scanned_with_hints(HINTS_PER_CALL * 2, |_| Err("down".into())).await;
    assert_eq!(asked, [HINTS_PER_CALL]);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].starts_with("identify.hints: "), "{failures:?}");
}

#[test]
fn a_scan_says_how_many_files_wait_for_a_person_and_for_the_catalogue() {
    use palantarr_manager::Identifying;
    let none = Identifying::default();
    let scanned = |held, identifying| palantarr_manager::Scanned {
        covers: Default::default(),
        files: (3, "file(s)"),
        matched: None,
        imported: 0,
        held,
        extras: 0,
        missing: 0,
        broken: &[],
        unread: 0,
        total: (2, "title(s)"),
        identifying,
        failures: &[],
        skipped: &[],
    };
    assert_eq!(scanned(0, &none).outcome().message, "Scanned 3 file(s), 0 import(s); 2 total title(s).");
    assert_eq!(
        scanned(1, &none).outcome().message,
        "Scanned 3 file(s), 0 import(s); 2 total title(s). 1 waiting for a person."
    );
    // All identified: nothing more said.
    let all = Identifying { asked: 3, identified: 3, ..Default::default() };
    assert_eq!(scanned(0, &all).outcome().message, "Scanned 3 file(s), 0 import(s); 2 total title(s).");
    let asked_one_of_three = Identifying { asked: 3, identified: 1, ..Default::default() };
    let limited =
        Identifying { waiting: 2, waiting_on: Some("the catalogue (cat: HTTP 429)".into()), ..asked_one_of_three };
    let said = scanned(0, &limited).outcome();
    assert!(said.ok, "waiting fails nothing");
    assert_eq!(
        said.message,
        "Scanned 3 file(s), 0 import(s); 2 total title(s). Identified 1 of 3 file(s); 2 waiting on the catalogue \
         (cat: HTTP 429)."
    );
}

#[tokio::test]
async fn each_media_types_feed_is_read_back_to_its_own_last_release() {
    let server = FakeServer::start().await;
    server.answer_broker(|_| {
        Ok(serde_json::from_value(json!({
            "answers": [{ "plugin": "up", "payload": { "results": [{ "title": "Alpha.2001-GRP", "guid": "a" }] } }],
        }))
        .unwrap())
    });
    let host = server.host();
    let count = |media_type: &'static str| {
        palantarr_manager::rss_sync(&host, media_type, vec![()], |_, feed| async move { Ok(feed.len()) })
    };
    server
        .within(async {
            // One indexer, two media types: each feed's first read is new.
            assert_eq!(count("film").await.unwrap().releases, 1);
            assert_eq!(count("file").await.unwrap().releases, 1);
            // Read again, each is back to its own last release.
            assert_eq!(count("film").await.unwrap().releases, 0);
        })
        .await;
}

#[tokio::test]
async fn a_download_with_a_folder_it_cant_read_is_an_error_not_what_it_could_read() {
    use palantarr_manager::testing::Unreadable;
    let tmp = palantarr_sdk::testing::TempDir::new("downloaded-unreadable");
    let root = tmp.path();
    for rel in ["a/x.mkv", "locked/z.mkv"] {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
    }
    let video = |p: &std::path::Path| p.extension().is_some_and(|e| e == "mkv");
    assert_eq!(palantarr_manager::downloaded(root, video).await.unwrap().len(), 2);
    let _locked = Unreadable::dir(&root.join("locked"));
    let err = palantarr_manager::downloaded(root, video).await.unwrap_err().to_string();
    assert!(err.contains(&root.join("locked").display().to_string()), "{err}");
    assert!(palantarr_manager::downloaded_one(root, video).await.is_err());
}

#[tokio::test]
async fn a_download_is_its_title_and_not_the_extras_beside_it() {
    use palantarr_manager::{Downloads, downloaded, downloaded_one};
    use palantarr_titles::disc::is_library_video;
    let tmp = palantarr_sdk::testing::TempDir::new("downloaded-extras");
    let write = |rel: &str, bytes: usize| {
        let p = tmp.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![0; bytes]).unwrap();
        p
    };
    let release = tmp.path().join("A.Film.1999.1080p-GRP");
    let film = write("A.Film.1999.1080p-GRP/af.mkv", 10);
    write("A.Film.1999.1080p-GRP/Sample/af-1080p.mkv", 20);
    write("A.Film.1999.1080p-GRP/Featurettes/Making Of.mkv", 30);
    write("A.Film.1999.1080p-GRP/A.Film-trailer.mkv", 40);
    assert_eq!(downloaded_one(&release, is_library_video).await.unwrap(), Some(film.clone()));

    // What's called one, and is all there is, is what was downloaded.
    let named = write("Sample.2005.1080p-GRP/Sample/sample.mkv", 10);
    let alone = tmp.path().join("Sample.2005.1080p-GRP");
    assert_eq!(downloaded(&alone, is_library_video).await.unwrap(), std::slice::from_ref(&named));
    let trailer = write("B Film-trailer.mkv", 10);
    // Other files are no video's extras.
    let book = write("Extras/Bonus/book.epub", 10);
    let any = |p: &std::path::Path| is_library_video(p) || p.extension().is_some_and(|e| e == "epub");
    let root = tmp.path().to_string_lossy().into_owned();
    let waiting = Downloads::under(&root, any, &mut vec![]).await;
    assert_eq!(waiting.files(), [film, trailer.clone(), book.clone(), named.clone()]);

    let titled = write("B Film.mkv", 10);
    let waiting = Downloads::under(&root, any, &mut vec![]).await;
    assert!(waiting.files().contains(&titled) && !waiting.files().contains(&trailer), "{waiting:?}");
}

/// A real file the probe keeps for tests, copied to `dir` as `name`.
fn probed_file(dir: &std::path::Path, fixture: &str, name: &str) -> std::path::PathBuf {
    let from = palantarr_probe::testing::real(fixture);
    let to = dir.join(name);
    std::fs::copy(from, &to).unwrap();
    to
}

/// The languages a file's name tags are held to its audio's: all heard,
/// the name is the file's own; one not heard, it may be another's. A name
/// tagging none, or audio saying none, says nothing.
#[tokio::test]
async fn the_languages_a_files_name_tags_are_held_to_its_audio() {
    let tmp = palantarr_sdk::testing::TempDir::new("manager-languages");
    // English and German audio.
    let cases = [
        (
            "two-audio.mkv",
            "Film.2001.German.DL.1080p.mkv",
            Some((true, "its audio is English, German, as its name says")),
        ),
        ("two-audio.mkv", "Film.2001.MULTi.1080p.mkv", Some((true, "its audio is English, German, as its name says"))),
        (
            "two-audio.mkv",
            "Film.2001.FRENCH.1080p.mkv",
            Some((false, "its name says French; its audio is English, German")),
        ),
        ("hevc.m2ts", "Film.2001.MULTi.1080p.m2ts", Some((false, "its name says Multi; its audio is German"))),
        ("two-audio.mkv", "Film.2001.1080p.mkv", None),
        ("xvid.avi", "Film.2001.German.avi", None),
    ];
    for (fixture, name, want) in cases {
        let file = probed_file(tmp.path(), fixture, name);
        let (mut payload, c) = identifying(&file);
        payload["items"][0]["name"] = json!(name);
        let answer = palantarr_manager::identify(payload, |_| Some(c.clone())).await.unwrap();
        let said: Vec<_> = answer.items[0].candidates[0]
            .evidence
            .iter()
            .filter(|e| e.signal == "language")
            .map(|e| (e.agrees, e.detail.as_str()))
            .collect();
        assert_eq!(said, want.into_iter().collect::<Vec<_>>(), "{name}");
    }
}

/// A file's quality: its headers' video codec and resolution over what
/// its name says, the name's alone where they aren't read.
#[tokio::test]
async fn a_files_quality_is_its_headers_over_its_name() {
    use palantarr_titles::quality::parse_quality;
    let tmp = palantarr_sdk::testing::TempDir::new("manager-quality");
    // 1920x1080 H.264, named 720p x265.
    let ts = probed_file(tmp.path(), "h264.ts", "Film.2001.720p.WEB-DL.x265.ts");
    let q = palantarr_manager::file_quality(&ts, parse_quality("Film.2001.720p.WEB-DL.x265.ts")).await;
    assert_eq!((q.label(), q.codec.as_deref()), ("WEB-DL 1080p".to_owned(), Some("H264")));
    // Named nothing: the headers' alone.
    let avi = probed_file(tmp.path(), "xvid.avi", "Film.2001.avi");
    let q = palantarr_manager::file_quality(&avi, parse_quality("Film.2001.avi")).await;
    assert_eq!((q.label(), q.codec.as_deref()), ("480p".to_owned(), Some("XviD")));
    // Not read: the name's.
    let unread = tmp.path().join("Film.2001.1080p.BluRay.x264.wmv");
    std::fs::write(&unread, b"not a container this reads").unwrap();
    let named = parse_quality("Film.2001.1080p.BluRay.x264.wmv");
    assert_eq!(palantarr_manager::file_quality(&unread, named.clone()).await, named);
}

/// A scan's walk, a download's listing and a removal's recycling read the
/// disk on blocking threads, not the runtime's: each starts one.
#[test]
fn walks_listings_and_recycling_run_off_the_runtime() {
    use std::sync::atomic::Ordering::SeqCst;
    let tmp = palantarr_sdk::testing::TempDir::new("manager-off-runtime");
    let (lib, bin) = (tmp.path().join("lib"), tmp.path().join("bin"));
    std::fs::create_dir_all(lib.join("Alpha")).unwrap();
    std::fs::write(lib.join("Alpha/a.mkv"), b"a").unwrap();
    let video = |p: &std::path::Path| p.extension().is_some_and(|e| e == "mkv");
    let started_by = |work: &dyn Fn(&tokio::runtime::Runtime)| {
        let (rt, started) = palantarr_manager::testing::counting_blocking();
        work(&rt);
        started.load(SeqCst)
    };
    let walked = started_by(&|rt| {
        let found = rt.block_on(palantarr_manager::files_in(&lib, 3, video, &mut vec![]));
        assert_eq!(found, [lib.join("Alpha/a.mkv")]);
    });
    assert!(walked > 0, "a scan's walk");
    let listed = started_by(&|rt| {
        assert_eq!(rt.block_on(palantarr_manager::downloaded_one(&lib, video)).unwrap(), Some(lib.join("Alpha/a.mkv")));
    });
    assert!(listed > 0, "a download's listing");
    let (root, recycle_dir) = (lib.to_str().unwrap(), bin.to_str().unwrap());
    let recycled = started_by(&|rt| {
        let moved =
            rt.block_on(palantarr_manager::testing::recycle(root, recycle_dir, &["Alpha/a.mkv".into()])).unwrap();
        assert_eq!(moved.len(), 1, "{moved:?}");
    });
    assert!(recycled > 0, "a removal's recycling");
}

/// A kept title the catalogue gave no ids for is asked about again by its
/// file on later scans, a bounded few: once the catalogue names it, it's
/// given the ids; a title with ids, or a file read as another title, isn't.
/// (A scan that couldn't ask the catalogue spends no try: `first_scan.rs`.)
#[tokio::test]
async fn a_kept_file_without_ids_is_identified_again_on_a_bounded_few_scans() {
    use palantarr_manager::{IDENTIFY_TRIES, Named, identified_again};
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, Candidate, IdentifyItem};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let server = FakeServer::start().await;
    let (up, searched) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (answering, counted) = (up.clone(), searched.clone());
    server.answer_broker(move |req| {
        if req.capability != "catalogue.search" {
            return Ok(BrokerResponse::default());
        }
        counted.fetch_add(1, Ordering::SeqCst);
        if !answering.load(Ordering::SeqCst) {
            return Ok(BrokerResponse::default());
        }
        let found = json!({ "items": [
            { "id": "7", "media_type": "book", "title": req.payload["query"], "external_ids": { "isbn": "7" } }
        ] });
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload: found }], failures: vec![] })
    });
    let named = |title: &str, ids: &[(&str, &str)]| Named {
        title: title.into(),
        external_ids: ids.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        ..Default::default()
    };
    let kept = [
        ("alpha.epub".into(), named("Alpha", &[])),
        ("beta.epub".into(), named("Beta", &[("isbn", "1")])),
        ("gamma.epub".into(), named("Gamma", &[])),
    ];
    // Gamma's file reads as Delta.
    let name = |item: &IdentifyItem| {
        let title = if item.name.starts_with("gamma") { "Delta" } else { item.name.trim_end_matches(".epub") };
        Some(Candidate { media_type: "book".into(), title: title.to_uppercase(), confidence: 90, ..Default::default() })
    };
    server
        .within(async {
            let again = || async { identified_again("book", &kept, name, &mut Default::default()).await };
            for _ in 0..IDENTIFY_TRIES - 1 {
                assert_eq!(again().await.unwrap(), [None, None, None]);
            }
            assert_eq!(searched.load(Ordering::SeqCst), 2 * (IDENTIFY_TRIES as usize - 1), "Alpha's and Gamma's");

            up.store(true, Ordering::SeqCst);
            let found = again().await.unwrap();
            let ids = found[0].as_ref().map(|c| c.external_ids.clone()).unwrap_or_default();
            assert_eq!(ids.get("isbn").map(String::as_str), Some("7"), "{found:?}");
            assert_eq!(found[1..], [None, None], "Beta has ids; Gamma's file reads as Delta");

            // Every try spent: not asked again.
            let spent = searched.load(Ordering::SeqCst);
            assert_eq!(again().await.unwrap(), [None, None, None]);
            assert_eq!(searched.load(Ordering::SeqCst), spent);
        })
        .await;
}

#[tokio::test]
async fn releases_of_one_title_failing_at_once_are_each_blocklisted() {
    use palantarr_sdk::{Download, events};
    let gone = |name: &str| {
        Download {
            id: format!("http-{name}"),
            title: name.into(),
            media_type: Some("film".into()),
            item_id: Some("alpha".into()),
            error: Some("the source doesn't answer".into()),
            ..Default::default()
        }
        .event(events::DOWNLOAD_FAILED)
        .stamped(name.into(), "a-client")
    };
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        for name in ["one", "two", "three"] {
            grabs.grabbed(name);
        }
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();
        let (one, two, three) = (gone("one"), gone("two"), gone("three"));
        let heard = tokio::join!(
            titles.went_wrong(&history, &one),
            titles.went_wrong(&history, &two),
            titles.went_wrong(&history, &three)
        );
        assert!(heard.0.is_ok() && heard.1.is_ok() && heard.2.is_ok());
        let alpha = titles.get("alpha").await.unwrap().unwrap();
        let blocked = ["one", "two", "three"].map(|r| alpha.grabs.blocks(r));
        assert_eq!(blocked, [true; 3], "{:?}", alpha.grabs.blocklist);
    })
    .await;
}

#[tokio::test]
async fn a_release_whose_source_was_away_is_blocked_for_a_while_longer_each_time() {
    use palantarr_sdk::{Download, events};
    let failed = |id: &str, source_away: bool| {
        Download {
            id: id.into(),
            title: "Alpha.1903".into(),
            media_type: Some("film".into()),
            item_id: Some("alpha".into()),
            error: Some("no answer".into()),
            source_away,
            ..Default::default()
        }
        .event(events::DOWNLOAD_FAILED)
        .stamped(id.into(), "a-client")
    };
    FakeServer::serving(async {
        let (titles, history) = (palantarr_manager::Collection::<Fetching>::default(), History::default());
        let mut grabs = palantarr_manager::Grabs::default();
        grabs.grabbed("Alpha.1903");
        titles.put(&Fetching { id: "alpha".into(), fetching: true, grabs, ..Default::default() }).await.unwrap();
        for (id, minutes) in [("1", 5), ("2", 10), ("3", 20)] {
            let alpha = titles.went_wrong(&history, &failed(id, true)).await.unwrap().unwrap();
            assert!(!alpha.fetching && alpha.grabs.blocks("Alpha.1903"), "not at once: another may be had");
            let wait = alpha.grabs.next_unblocked().unwrap() - chrono::Utc::now();
            assert_eq!((wait.num_seconds() + 30) / 60, minutes);
        }
        let said = history.list().await.unwrap()[0].details.clone().unwrap();
        assert!(said.starts_with("Alpha.1903: no answer; not tried again until 2"), "{said}");

        let mut alpha = titles.get("alpha").await.unwrap().unwrap();
        alpha.grabs.blocklist[0].until = Some(chrono::Utc::now());
        assert!(!alpha.grabs.blocks("Alpha.1903"), "its while is up");
        assert_eq!(alpha.grabs.next_unblocked(), None);

        // Then it fails for itself: never again, whatever is said after.
        for (id, away) in [("4", false), ("5", true)] {
            let alpha = titles.went_wrong(&history, &failed(id, away)).await.unwrap().unwrap();
            assert!(alpha.grabs.blocks("Alpha.1903") && alpha.grabs.next_unblocked().is_none());
        }
    })
    .await;
}
