#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};

use palantarr_manager::testing::{broker_answering, indexer_and_client, release};
use palantarr_manager::{Described, GradedManager, Imports, Keeper, Manager, Scans};
use palantarr_plugin_palantarr_comics::{ComicRecord, Comics, ComicsConfig, identify::identify_with};
use palantarr_probe::testing::{In, zip};
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, Download, FillContext, FillData, IdentifyCase, IdentifyItem, ItemRef, RequestStatus,
    events, runtime::Plugin,
};
use serde::Deserialize;
use serde_json::json;

/// An identify case, and what its file holds: the names of its entries,
/// and its ComicInfo's elements.
#[derive(Deserialize)]
struct Case {
    #[serde(flatten)]
    case: IdentifyCase,
    #[serde(default)]
    archive: Option<Holds>,
}

#[derive(Deserialize)]
struct Holds {
    entries: Vec<String>,
    #[serde(default)]
    comic_info: BTreeMap<String, String>,
}

/// A comic's archive: a page for each of `entries`, and a ComicInfo.xml
/// saying `info`, if it says anything.
fn cbz(entries: &[&str], info: &[(&str, &str)]) -> Vec<u8> {
    let xml = comic_info(info);
    let mut files: Vec<In> = entries.iter().map(|e| In(e, b"page", false)).collect();
    if !info.is_empty() {
        files.push(In("ComicInfo.xml", xml.as_bytes(), true));
    }
    zip(&files)
}

fn comic_info(info: &[(&str, &str)]) -> String {
    let elements: String = info.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
    format!(r#"<?xml version="1.0"?><ComicInfo>{elements}</ComicInfo>"#)
}

fn saga_14() -> ComicRecord {
    ComicRecord {
        id: "saga-14-2012".into(),
        about: Described {
            title: "Saga #14".into(),
            year: Some(2012),
            external_ids: [("comicvine".to_owned(), "49901".to_owned())].into(),
            ..Default::default()
        },
        series: "Saga".into(),
        number: Some("14".into()),
        status: "owned".into(),
        ..Default::default()
    }
}

/// Each case: what's known of a file and what it holds, and what Comics
/// must say it is.
#[test]
fn identify_corpus_names_comics_and_only_comics() {
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("identify_corpus.json")).expect("valid identify corpus json");
    let library = [saga_14()];
    let roots = ComicsConfig::default().roots();
    let mut wrong = vec![];
    for Case { case, archive } in &cases {
        let archive = archive.as_ref().map(|h| {
            let entries: Vec<&str> = h.entries.iter().map(String::as_str).collect();
            let info: Vec<(&str, &str)> = h.comic_info.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let bytes = cbz(&entries, &info);
            let len = bytes.len() as u64;
            palantarr_probe::archive_reader(&mut Cursor::new(bytes), len).unwrap().expect("an archive")
        });
        let answer = palantarr_sdk::IdentifiedItem {
            key: case.facts.key.clone(),
            candidates: identify_with(&case.facts, archive.as_ref(), &library, &roots).into_iter().collect(),
        };
        if let Err(e) = case.check(&answer) {
            wrong.push(format!("{e}\n  answered {:?}", answer.candidates));
        }
    }
    assert!(wrong.is_empty(), "{} of {} cases wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[tokio::test]
async fn identify_answers_from_the_file_it_reads() {
    FakeServer::serving(async {
        let tmp = TempDir::new("identify");
        let file = tmp.path().join("a3f9c1e07b2d4e6f8a9b.cbz");
        std::fs::write(&file, cbz(&["p01.jpg", "p02.jpg"], &[("Series", "Paper Girls"), ("Number", "30")])).unwrap();
        let facts = IdentifyItem {
            key: "1".into(),
            name: "a3f9c1e07b2d4e6f8a9b.cbz".into(),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let answer = Comics::default().handle_capability("identify", json!({ "items": [facts] })).await.unwrap();
        let best = &answer["items"][0]["candidates"][0];
        assert_eq!((best["title"].as_str(), &best["parts"]), (Some("Paper Girls"), &json!(["30"])));
    })
    .await;
}

/// A file's archive is read on a blocking thread, not the runtime's: here
/// one that isn't a comic, so nothing else is read of it.
#[test]
fn identify_reads_the_archive_off_the_runtime() {
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    rt.block_on(FakeServer::serving(async {
        let tmp = TempDir::new("identify-blocking");
        let file = tmp.path().join("notes.txt");
        std::fs::write(&file, b"not an archive").unwrap();
        let facts = IdentifyItem {
            key: "1".into(),
            name: "notes.txt".into(),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let answer = Comics::default().handle_capability("identify", json!({ "items": [facts] })).await.unwrap();
        assert!(answer["items"][0]["candidates"].as_array().is_none_or(Vec::is_empty), "{answer}");
    }));
    assert!(started.load(std::sync::atomic::Ordering::SeqCst) > 0);
}

fn config(tmp: &TempDir) -> ComicsConfig {
    let folder = |name: &str| {
        let dir = tmp.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    };
    ComicsConfig {
        library_root: folder("library"),
        downloads_root: folder("downloads"),
        recycle_dir: folder("recycle"),
        ..ComicsConfig::default()
    }
}

#[tokio::test]
async fn a_scan_keeps_each_comic_file_as_it_says_it_is_and_knows_one_moved() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("scan");
        let cfg = config(&tmp);
        let lib = Path::new(&cfg.library_root);
        std::fs::create_dir_all(lib.join("Saga")).unwrap();
        let saga = [
            ("Series", "Saga"),
            ("Number", "013"),
            ("Year", "2013"),
            ("Publisher", "Example Comics"),
            ("Web", "https://comicvine.gamespot.com/saga/4050-49901/"),
        ];
        std::fs::write(lib.join("Saga/Saga 013 (2013).cbz"), cbz(&["01.jpg", "02.jpg", "03.jpg"], &saga)).unwrap();
        // Named for nothing: its pages' folder names it.
        std::fs::write(
            lib.join("5d41402abc4b2a76b9719d91.cbz"),
            cbz(&["All Top Comics 006/01.jpg", "All Top Comics 006/02.jpg"], &[]),
        )
        .unwrap();
        std::fs::write(lib.join("notes.txt"), b"not a comic").unwrap();

        let plugin = Comics::default();
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.scanned_files, summary.matched, summary.total), (2, 2, 2));
        let mut comics = plugin.comics.list().await.unwrap();
        comics.sort_by(|a, b| a.about.title.cmp(&b.about.title));
        let seen: Vec<_> = comics.iter().map(|c| (c.about.title.as_str(), c.pages, c.status.as_str())).collect();
        assert_eq!(seen, [("All Top Comics #6", Some(2), "owned"), ("Saga #13", Some(3), "owned")]);
        let saga = &comics[1];
        assert_eq!((saga.about.year, saga.publisher.as_deref()), (Some(2013), Some("Example Comics")));
        assert_eq!(saga.about.external_ids.get("comicvine").map(String::as_str), Some("49901"));

        // As they were: neither is written again.
        let written = palantarr_manager::testing::versions::<ComicRecord>().await;
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(palantarr_manager::testing::versions::<ComicRecord>().await, written);

        // Moved: the same comic, by its hash.
        std::fs::create_dir_all(lib.join("Elsewhere")).unwrap();
        std::fs::rename(lib.join("Saga/Saga 013 (2013).cbz"), lib.join("Elsewhere/s13.cbz")).unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        let moved = plugin.comics.get(&saga.id).await.unwrap().expect("still kept");
        assert_eq!(moved.file_path.as_deref(), Some("Elsewhere/s13.cbz"));
        assert_eq!(plugin.comics.list().await.unwrap().len(), 2);

        // A second copy of it (other bytes): kept where it was, the copy
        // said, every scan the same.
        let copy = cbz(&["01.jpg", "02.jpg", "03.jpg", "04.jpg"], &[("Series", "Saga"), ("Number", "013")]);
        std::fs::write(lib.join("Saga/Saga 013 (2013) (c2c).cbz"), copy).unwrap();
        for _ in 0..2 {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            let kept = plugin.comics.get(&saga.id).await.unwrap().expect("still kept");
            assert_eq!(kept.file_path.as_deref(), Some("Elsewhere/s13.cbz"));
            assert_eq!(
                summary.skipped,
                ["Saga/Saga 013 (2013) (c2c).cbz: another copy of Saga #13, kept as Elsewhere/s13.cbz"]
            );
        }
        let written = palantarr_manager::testing::versions::<ComicRecord>().await;
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(palantarr_manager::testing::versions::<ComicRecord>().await, written);
    })
    .await;
}

/// What an age limit goes by: the rating its file has, whenever it's given
/// one, changed or taken off, and one read before ratings were.
#[tokio::test]
async fn a_comics_age_rating_is_its_files_as_of_the_last_scan() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("age-rating");
        let cfg = config(&tmp);
        let file = Path::new(&cfg.library_root).join("Night Harbour 001 (2013).cbz");
        let rated = |rating: Option<&str>, pages: &[&str]| {
            let mut info = vec![
                ("Series", "Night Harbour"),
                ("Number", "1"),
                ("Web", "https://comicvine.gamespot.com/night-harbour/4050-49901/"),
            ];
            info.extend(rating.map(|r| ("AgeRating", r)));
            std::fs::write(&file, cbz(pages, &info)).unwrap();
        };
        let plugin = Comics::default();
        let shown = || async {
            plugin.scan_library_with(&cfg).await.unwrap();
            let items = plugin.library(palantarr_sdk::LibraryQuery::default()).await.unwrap();
            assert_eq!(items.len(), 1);
            items[0].content_rating.clone().map(|r| (r.label.unwrap(), r.min_age))
        };

        rated(Some("Adults Only 18+"), &["1.jpg"]);
        assert_eq!(shown().await, Some(("Adults Only 18+".into(), Some(18))));
        rated(Some("Teen"), &["1.jpg", "2.jpg"]);
        assert_eq!(shown().await, Some(("Teen".into(), Some(13))));
        // A word that says no age is no rating, never a guess at one.
        rated(Some("Rating Pending"), &["1.jpg", "2.jpg", "3.jpg"]);
        assert_eq!(shown().await, None);
        rated(Some("Mature 17+"), &["1.jpg"]);
        assert_eq!(shown().await, Some(("Mature 17+".into(), Some(17))));

        // Kept by one that didn't read ratings, its file as it was.
        let mut kept = plugin.comics.list().await.unwrap().remove(0);
        kept.age_rating = None;
        plugin.comics.put(&kept).await.unwrap();
        assert_eq!(shown().await, Some(("Mature 17+".into(), Some(17))));

        rated(None, &["1.jpg", "2.jpg"]);
        assert_eq!(shown().await, None);
        let written = palantarr_manager::testing::versions::<ComicRecord>().await;
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(palantarr_manager::testing::versions::<ComicRecord>().await, written);
    })
    .await;
}

#[tokio::test]
async fn a_comic_whose_file_says_no_age_keeps_its_catalogues() {
    palantarr_manager::testing::with_quality(async {
        let plugin = Comics::default();
        let catalogues = palantarr_sdk::ContentRating::of(Some("Erotica".into()), Some(18));
        for (file_says, age) in [(None, 18), (Some(""), 18), (Some("Rating Pending"), 18), (Some("Teen"), 13)] {
            let kept = ComicRecord {
                id: "night-harbour-1".into(),
                about: Described {
                    title: "Night Harbour #1".into(),
                    content_rating: catalogues.clone(),
                    ..Default::default()
                },
                age_rating: file_says.map(str::to_owned),
                ..Default::default()
            };
            plugin.comics.put(&kept).await.unwrap();
            let items = plugin.library(palantarr_sdk::LibraryQuery::default()).await.unwrap();
            assert_eq!(items[0].content_rating.as_ref().and_then(|r| r.min_age), Some(age), "{file_says:?}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_wanted_comic_is_imported_filed_by_its_series_and_recycled_when_removed() {
    let (server, _) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("lifecycle");
            let cfg = config(&tmp);
            let plugin = Comics::default();
            let wanted = ComicRecord {
                id: "saga-13-2013".into(),
                about: Described { title: "Saga #13".into(), year: Some(2013), ..Default::default() },
                series: "Saga".into(),
                number: Some("13".into()),
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.comics.put(&wanted).await.unwrap();

            let src = Path::new(&cfg.downloads_root).join("Saga 013 (2013) (Digital).cbz");
            let info = [("Series", "Saga"), ("Number", "13"), ("AgeRating", "Teen")];
            std::fs::write(&src, cbz(&["01.jpg", "02.jpg"], &info)).unwrap();
            let imported = plugin.import_file_with(&cfg, &src, wanted).await.unwrap();
            // Owned, its cutoff aside: the stand-in quality plugin knows only films.
            assert!(imported.is_owned(), "{}", imported.status);
            assert_eq!(imported.pages, Some(2));
            assert_eq!(imported.age_rating.as_deref(), Some("Teen"));
            let rel = imported.file_path.clone().expect("filed");
            assert_eq!(rel, "Saga/Saga #13 (2013).cbz");
            assert!(Path::new(&cfg.library_root).join(&rel).is_file());
            // Announced by the media root's names: its sidecar is written beside it.
            palantarr_manager::testing::assert_arrivals_in_media_root(&server, Path::new(&cfg.library_root));

            match plugin.fill("comics-summary", FillContext::default()).await.unwrap() {
                FillData::Stat { value, .. } => assert_eq!(value, "1"),
                other => panic!("unexpected fill: {other:?}"),
            }
            let history = plugin.handle_capability("history", json!({ "event_type": "imported" })).await.unwrap();
            assert_eq!(history["items"].as_array().unwrap().len(), 1);

            let removed = plugin.remove_with(&cfg, "saga-13-2013", true).await.unwrap();
            assert!(removed.deleted_files);
            assert!(!Path::new(&cfg.library_root).join(&rel).exists());
            assert!(Path::new(&removed.recycled[0]).is_file(), "{:?}", removed.recycled);
            assert!(plugin.comics.list().await.unwrap().is_empty());
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_named_only_by_its_release_is_filed_as_that_issue() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("release-named");
        let cfg = config(&tmp);
        let release = "Saga 013 (2013) (Digital)";
        let folder = Path::new(&cfg.downloads_root).join(release);
        std::fs::create_dir_all(&folder).unwrap();
        // Its file named for nothing.
        std::fs::write(folder.join("7c4a8d09ca3762af61e59520.cbz"), cbz(&["01.jpg"], &[])).unwrap();
        let plugin = Comics::default();

        let done = Download {
            id: "abc".into(),
            title: release.into(),
            status: "completed".into(),
            progress: 100.0,
            media_type: Some("comic".into()),
            path: Some(folder.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
        plugin.on_event_with(&cfg, &event).await.unwrap();

        let comics = plugin.comics.list().await.unwrap();
        let seen: Vec<_> = comics.iter().map(|c| (c.about.title.as_str(), c.about.year)).collect();
        assert_eq!(seen, [("Saga #13", Some(2013))]);
        assert_eq!(comics[0].file_path.as_deref(), Some("Saga/Saga #13 (2013).cbz"));
    })
    .await;
}

#[tokio::test]
async fn a_download_import_asks_the_catalogue_and_hints_once() {
    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        seen.lock().unwrap().push(req.capability.clone());
        Ok(BrokerResponse::default())
    });
    server
        .within(async {
            let tmp = TempDir::new("asked-once");
            let cfg = config(&tmp);
            let src = Path::new(&cfg.downloads_root).join("Saga 013 (2013).cbz");
            std::fs::write(&src, cbz(&["01.jpg"], &[("Series", "Saga"), ("Number", "13")])).unwrap();
            let d = Download {
                id: "1".into(),
                title: "Saga 013".into(),
                status: "completed".into(),
                media_type: Some("comic".into()),
                path: Some(src.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let filed = Comics::default().import_finished(&cfg, &d).await.unwrap().unwrap();
            assert_eq!(filed.about.title, "Saga #13");
        })
        .await;
    let mut asked = asked.lock().unwrap().clone();
    let all = asked.len();
    asked.sort();
    asked.dedup();
    assert_eq!(all, asked.len(), "each asked once: {asked:?}");
    assert!(asked.iter().any(|c| c == "identify.hints"), "{asked:?}");
}

#[tokio::test]
async fn a_file_handed_over_as_identified_is_filed_as_that_issue_not_by_its_name() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("identified");
        let cfg = config(&tmp);
        let inbox = tmp.path().join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        let file = inbox.join("Sága 13 scan.cbz");
        std::fs::write(&file, cbz(&["01.jpg"], &[])).unwrap();
        let picked = palantarr_sdk::Candidate {
            media_type: "comic".into(),
            title: "Saga".into(),
            year: Some(2013),
            parts: vec!["13".into()],
            confidence: 30,
            ..Default::default()
        };
        let handed = Download {
            id: "inbox".into(),
            title: "Sága 13 scan.cbz".into(),
            status: "completed".into(),
            path: Some(file.to_string_lossy().into_owned()),
            identified: Some(picked),
            ..Default::default()
        };
        let filed = Comics::default().import_finished(&cfg, &handed).await.unwrap().unwrap();
        assert_eq!((filed.about.title.as_str(), filed.about.year), ("Saga #13", Some(2013)));
        assert_eq!(filed.file_path.as_deref(), Some("Saga/Saga #13 (2013).cbz"));
    })
    .await;
}

#[tokio::test]
async fn a_requested_comic_is_searched_for_by_its_series_and_issue_and_the_right_one_grabbed() {
    let server = FakeServer::start().await;
    let found = json!([release("Saga 012 (2013) (Digital)"), release("Saga 013 (2013) (Digital)")]);
    let (asked, submitted) = indexer_and_client(&server, found, |req| {
        let lookup = json!({ "item": { "id": "77", "media_type": "comic", "title": "Saga #13", "year": 2013 } });
        (req.capability == "catalogue.lookup").then_some(lookup)
    });
    server
        .within(async {
            let plugin = Comics::default();
            let outcome = plugin.request(ItemRef::new("comic", "77")).await.unwrap();
            assert_eq!(outcome.status, RequestStatus::Downloading, "{outcome:?}");
            assert_eq!(*asked.lock().unwrap(), ["Saga 013"]);
            assert_eq!(*submitted.lock().unwrap(), ["Saga 013 (2013) (Digital)"]);
            let kept = plugin.comics.list().await.unwrap();
            let seen: Vec<_> = kept.iter().map(|c| (c.id.as_str(), c.series.as_str(), c.number.as_deref())).collect();
            assert_eq!(seen, [("saga-13-2013", "Saga", Some("13"))]);
            assert_eq!(kept[0].asked_as, ["77"]);
        })
        .await;
}

#[tokio::test]
async fn a_request_an_indexer_timed_out_on_is_searched_again_when_its_back_off_ends() {
    use palantarr_manager::Collection;
    use palantarr_manager::indexers::Standing;
    use palantarr_manager::retry::Retry;
    use palantarr_manager::testing::{Kept, quality};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let server = FakeServer::start().await;
    let (down, searches, submitted) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicUsize::new(0)), Kept::default());
    let (is_down, searched, names) = (down.clone(), searches.clone(), submitted.clone());
    server.answer_broker(move |req| {
        if let Some(q) = quality(req) {
            return Ok(q);
        }
        let answer = |payload| BrokerAnswer { plugin: "archive".into(), payload };
        Ok(match req.capability.as_str() {
            "catalogue.lookup" => BrokerResponse {
                answers: vec![answer(
                    json!({ "item": { "id": "77", "media_type": "comic", "title": "Saga #13", "year": 2013 } }),
                )],
                failures: vec![],
            },
            "indexer.search" if is_down.load(Ordering::SeqCst) => {
                searched.fetch_add(1, Ordering::SeqCst);
                serde_json::from_value(
                    json!({ "failures": [{ "plugin": "archive", "error": "the call's deadline passed" }] }),
                )
                .unwrap()
            }
            "indexer.search" => {
                searched.fetch_add(1, Ordering::SeqCst);
                let results = json!({ "results": [release("Saga 013 (2013) (Digital)")] });
                BrokerResponse { answers: vec![answer(results)], failures: vec![] }
            }
            "download.submit" => {
                names.lock().unwrap().push(req.payload["name"].as_str().unwrap_or_default().to_owned());
                BrokerResponse { answers: vec![answer(json!({ "id": "taken" }))], failures: vec![] }
            }
            _ => BrokerResponse::default(),
        })
    });
    server
        .within(async {
            let plugin = Comics::default();
            let outcome = plugin.request(ItemRef::new("comic", "77")).await.unwrap();
            assert_eq!(outcome.status, RequestStatus::Approved, "{outcome:?}");
            let (retries, standings) = (Collection::<Retry>::default(), Collection::<Standing>::default());
            let held_until = standings.get("archive").await.unwrap().unwrap().held_until;
            let kept = retries.get("saga-13-2013").await.unwrap().unwrap();
            assert_eq!((kept.tries, kept.at), (1, held_until), "when the indexer is asked again");

            let early = plugin.run_job("search-retry").await.unwrap();
            assert_eq!(early.message, "Searched 0 wanted/cutoff-unmet comic(s), grabbed 0, skipped 0.");
            assert_eq!(searches.load(Ordering::SeqCst), 1, "not before its back-off ends");

            // Its back-off ends, and the indexer answers.
            let past = Some(chrono::Utc::now() - chrono::Duration::seconds(1));
            standings
                .put(&Standing { held_until: past, ..standings.get("archive").await.unwrap().unwrap() })
                .await
                .unwrap();
            retries.put(&Retry { at: past, ..kept }).await.unwrap();
            down.store(false, Ordering::SeqCst);
            let again = plugin.run_job("search-retry").await.unwrap();
            assert_eq!(again.message, "Searched 1 wanted/cutoff-unmet comic(s), grabbed 1, skipped 0.");
            assert_eq!(*submitted.lock().unwrap(), ["Saga 013 (2013) (Digital)"]);
            assert_eq!(retries.get("saga-13-2013").await.unwrap(), None, "found: nothing left to try");
        })
        .await;
}

#[tokio::test]
async fn the_feed_grabs_the_releases_wanted_comics_take_and_nothing_else() {
    let server = FakeServer::start().await;
    let feed = json!([
        release("Saga 012 (2013) (Digital)"),
        release("Saga 013 (2013) (Digital)"),
        release("Paper Girls 001 (2015) (Digital)"),
    ]);
    let (asked, submitted) = indexer_and_client(&server, feed, |_| None);
    server
        .within(async {
            let plugin = Comics::default();
            for (id, number, status) in [("a", "13", "wanted"), ("b", "1", "owned")] {
                let series = if id == "a" { "Saga" } else { "Paper Girls" };
                let comic = ComicRecord {
                    id: id.into(),
                    about: Described { title: format!("{series} #{number}"), ..Default::default() },
                    series: series.into(),
                    number: Some(number.into()),
                    status: status.into(),
                    monitored: true,
                    ..Default::default()
                };
                plugin.comics.put(&comic).await.unwrap();
            }
            let synced = plugin.rss_sync().await.unwrap();
            assert_eq!((synced.releases, synced.grabbed), (3, 1));
            assert_eq!(*submitted.lock().unwrap(), ["Saga 013 (2013) (Digital)"]);
            assert_eq!(*asked.lock().unwrap(), [""], "one feed, no terms");
            assert_eq!(plugin.comics.get("a").await.unwrap().unwrap().status, "downloading");
        })
        .await;
}

#[tokio::test]
async fn another_managers_comics_import_with_a_dry_run_and_again_unchanged() {
    palantarr_manager::testing::with_quality(async {
        let export = json!({ "titles": [
            { "title": "Saga", "year": 2013, "monitored": false, "external_ids": { "comicvine": "49901" },
              "fields": { "series": "Saga", "number": "013", "publisher": ["Example Comics"] },
              "file": { "path": "Saga/Saga 013 (2013).cbz", "size_bytes": 1024 } },
            { "title": "Paper Girls #1", "year": 2015, "monitored": true }
        ] });
        let answer = json!({ "answers": [{ "plugin": "comics-manager", "payload": export }], "failures": [] });
        let host = broker_answering(Some(answer)).await;
        let plugin = Comics::default();
        let dry = palantarr_sdk::LibraryImportRequest { dry_run: true, ..Default::default() };

        let preview = plugin.import_on(&host, &ComicsConfig::default(), &dry).await.expect("dry run");
        assert_eq!((preview.from.as_str(), preview.total, preview.created), ("comics-manager", 2, 2));
        assert!(plugin.comics.list().await.unwrap().is_empty(), "a dry run writes nothing");

        let apply = palantarr_sdk::LibraryImportRequest { dry_run: false, ..dry };
        let applied = plugin.import_on(&host, &ComicsConfig::default(), &apply).await.expect("import");
        assert_eq!((applied.created, applied.updated), (2, 0));
        let mut comics = plugin.comics.list().await.unwrap();
        comics.sort_by(|a, b| a.about.title.cmp(&b.about.title));
        let seen: Vec<_> = comics.iter().map(|c| (c.about.title.as_str(), c.status.as_str())).collect();
        assert_eq!(seen, [("Paper Girls #1", "wanted"), ("Saga #13", "owned")]);
        assert_eq!(comics[1].publisher.as_deref(), Some("Example Comics"));
        assert_eq!(comics[1].file_path.as_deref(), Some("Saga/Saga 013 (2013).cbz"));

        let rerun = plugin.import_on(&host, &ComicsConfig::default(), &apply).await.expect("rerun");
        assert_eq!((rerun.created, rerun.updated, rerun.unchanged), (0, 0, 2));
    })
    .await;
}

#[test]
fn a_scan_job_says_what_the_scan_did_and_fails_with_what_failed() {
    use palantarr_plugin_palantarr_comics::ScanSummary;
    let done = ScanSummary { scanned_files: 3, matched: 2, imported_downloads: 1, total: 2, ..Default::default() };
    let job = done.outcome(&Comics::SCANNING);
    assert!(job.ok, "{job:?}");
    assert_eq!(job.message, "Scanned 3 comic file(s), 2 identified as new, 1 import(s); 2 total comic(s).");
    let failed = ScanSummary { failures: vec!["x: permission denied".into()], ..done }.outcome(&Comics::SCANNING);
    assert!(!failed.ok && failed.message.ends_with("1 failed: x: permission denied."), "{failed:?}");
}

#[tokio::test]
async fn a_download_that_reads_as_another_comic_waits_for_a_person_until_they_pick() {
    let server = FakeServer::start().await;
    let reviewed = Arc::new(Mutex::new(Vec::<palantarr_sdk::DownloadReview>::new()));
    let seen = reviewed.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "download.review" => {
                seen.lock().unwrap().push(serde_json::from_value(asked.payload.clone()).unwrap());
                json!({ "held": true })
            }
            _ => json!({}),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "inbox".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let tmp = TempDir::new("comic-held");
            let cfg = config(&tmp);
            let plugin = Comics::default();
            let wanted = ComicRecord {
                id: "saga-13-2013".into(),
                about: Described { title: "Saga #13".into(), year: Some(2013), ..Default::default() },
                series: "Saga".into(),
                number: Some("13".into()),
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.comics.put(&wanted).await.unwrap();
            let src = Path::new(&cfg.downloads_root).join("Paper Girls 013 (2017).cbz");
            std::fs::write(&src, cbz(&["01.jpg"], &[("Series", "Paper Girls"), ("Number", "13")])).unwrap();
            let d = Download {
                id: "1".into(),
                title: "Paper Girls 013".into(),
                status: "completed".into(),
                media_type: Some("comic".into()),
                item_id: Some("saga-13-2013".into()),
                path: Some(src.to_string_lossy().into_owned()),
                ..Default::default()
            };

            assert!(plugin.import_finished(&cfg, &d).await.unwrap().is_none());
            assert!(src.exists());
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!(review.importer, "palantarr-comics");
            assert!(review.asks.contains("reads as Paper Girls"), "{review:?}");
            let saga = review.candidates.into_iter().find(|c| c.title == "Saga").expect("the comic asked for");
            assert_eq!(saga.parts, ["13"]);

            let picked = Download { identified: Some(saga), item_id: None, ..d };
            let comic = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!((comic.id.as_str(), comic.about.title.as_str()), ("saga-13-2013", "Saga #13"));
            assert!(comic.file_path.is_some());
        })
        .await;
}

#[tokio::test]
async fn a_reported_comic_never_gets_the_same_release_again() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        Ok(BrokerResponse { answers: vec![], failures: vec![] })
    });
    let plugin = Comics::default();
    server
        .within(async {
            let mut grabs = palantarr_manager::Grabs::default();
            grabs.grabbed("Saga.014.2012.Digital-GRP");
            grabs.arrived(None);
            plugin.comics.put(&ComicRecord { monitored: true, grabs, ..saga_14() }).await.unwrap();
            let report = json!({ "media_type": "comic", "item_id": "saga-14-2012", "message": "pages missing" });
            let handled = plugin.handle_capability("problem.report", report).await.unwrap();
            assert_eq!(handled["handled"], true, "{handled}");
            assert_eq!(handled["action"], "search_triggered", "{handled}");
            let kept = plugin.comics.get("saga-14-2012").await.unwrap().unwrap();
            assert!(kept.grabs.blocks("Saga.014.2012.Digital-GRP"), "{:?}", kept.grabs);

            let elsewhere = json!({ "media_type": "comic", "item_id": "unkept", "message": "pages missing" });
            let handled = plugin.handle_capability("problem.report", elsewhere).await.unwrap();
            assert_eq!(handled["handled"], false, "{handled}");
        })
        .await;
}

#[tokio::test]
async fn its_jobs_are_run_by_id_and_one_it_doesnt_schedule_is_unsupported() {
    use palantarr_sdk::runtime::{Plugin as _, PluginError};
    FakeServer::serving(async {
        let plugin = Comics::default();
        let other = plugin.run_job("search-missing").await;
        assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
        // Nothing wanted: the feed isn't read, and nothing is searched for.
        let synced = plugin.run_job("rss-sync").await.unwrap();
        assert_eq!((synced.ok, synced.message.as_str()), (true, "0 release(s) in the feed, grabbed 0."));
        let searched = plugin.run_job("wanted-search").await.unwrap();
        assert_eq!(searched.message, "Searched 0 wanted/cutoff-unmet comic(s), grabbed 0, skipped 0.");
        let retried = plugin.run_job("search-retry").await.unwrap();
        assert_eq!(retried.message, "Searched 0 wanted/cutoff-unmet comic(s), grabbed 0, skipped 0.", "none due");
        let scanned = plugin.run_job("scan").await.unwrap();
        assert!(scanned.message.starts_with("Scanned 0 "), "{scanned:?}");
    })
    .await;
}

#[tokio::test]
async fn the_comics_dataset_is_a_row_per_comic_with_what_is_known_of_it() {
    use palantarr_sdk::runtime::{Plugin as _, PluginError};
    FakeServer::serving(async {
        let plugin = Comics::default();
        let full =
            ComicRecord { publisher: Some("Image".into()), pages: Some(32), size_bytes: Some(1024), ..saga_14() };
        let bare = ComicRecord {
            id: "little-nemo".into(),
            about: Described { title: "Little Nemo".into(), ..Default::default() },
            series: "Little Nemo".into(),
            status: "wanted".into(),
            ..Default::default()
        };
        plugin.comics.put(&full).await.unwrap();
        plugin.comics.put(&bare).await.unwrap();

        let mut rows = plugin.dataset("comics").await.unwrap().rows;
        rows.sort_by_key(|r| r["id"].as_str().unwrap_or_default().to_owned());
        assert_eq!(
            serde_json::to_value(&rows).unwrap(),
            json!([
                { "id": "little-nemo", "title": "Little Nemo", "series": "Little Nemo", "status": "wanted" },
                { "id": "saga-14-2012", "title": "Saga #14", "series": "Saga", "status": "owned", "number": "14",
                  "publisher": "Image", "year": 2012, "pages": 32, "size_bytes": 1024 }
            ])
        );
        let other = plugin.dataset("series").await;
        assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
    })
    .await;
}

// --- Art ---

/// A JPEG's first bytes, and a few more: a comic's cover.
const COVER: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, b'c', b'o', b'v', b'e', b'r'];
/// A PNG's: someone's own series cover.
const THEIRS: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, b'!'];

#[tokio::test]
async fn an_imported_issues_cover_is_its_own_and_its_series_cover_jpg_once() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("art-import");
        let cfg = config(&tmp);
        let plugin = Comics::default();
        let wanted = |n: &str| ComicRecord {
            id: format!("saga-{n}"),
            about: Described { title: format!("Saga #{n}"), year: Some(2013), ..Default::default() },
            series: "Saga".into(),
            number: Some(n.into()),
            status: "wanted".into(),
            monitored: true,
            ..Default::default()
        };
        let issue = |name: &str, first: &[u8]| {
            let src = Path::new(&cfg.downloads_root).join(name);
            std::fs::write(&src, zip(&[In("01.jpg", first, true), In("02.jpg", b"page", false)])).unwrap();
            src
        };

        let src = issue("Saga 013 (2013).cbz", COVER);
        let imported = plugin.import_file_with(&cfg, &src, wanted("13")).await.unwrap();
        let rel = imported.file_path.clone().unwrap();
        assert_eq!(imported.about.art.as_deref(), Some(rel.as_str()), "its own cover, from its archive");
        let item = palantarr_manager::Title::to_item(&imported);
        assert_eq!(item.image, Some(format!("plugin-image:art/{rel}")));
        let img = palantarr_manager::art::served(&cfg.library_root, &format!("art/{rel}")).await.unwrap().unwrap();
        assert_eq!(img.body, COVER);
        let lib = Path::new(&cfg.library_root);
        assert_eq!(std::fs::read(lib.join("Saga/cover.jpg")).unwrap(), COVER, "its series' cover, for media servers");

        // The next issue's cover isn't the series': it has one.
        let src = issue("Saga 014 (2013).cbz", b"\xFF\xD8\xFF\xE0 fourteen");
        plugin.import_file_with(&cfg, &src, wanted("14")).await.unwrap();
        assert_eq!(std::fs::read(lib.join("Saga/cover.jpg")).unwrap(), COVER);
    })
    .await;
}

#[tokio::test]
async fn a_series_cover_of_someones_own_is_kept_and_is_the_cover_of_an_issue_without_one() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("art-scan");
        let cfg = config(&tmp);
        let lib = Path::new(&cfg.library_root);
        std::fs::create_dir_all(lib.join("Pioneer Tales")).unwrap();
        std::fs::write(lib.join("Pioneer Tales/Cover.PNG"), THEIRS).unwrap();
        // An archive without a readable cover image falls back to its series' cover.
        let cbz = palantarr_probe::testing::zip(&[In("ComicInfo.xml", b"<ComicInfo/>", false)]);
        std::fs::write(lib.join("Pioneer Tales/Pioneer Tales 003 (1987).cbz"), cbz).unwrap();
        let plugin = Comics::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let comics = plugin.comics.list().await.unwrap();
        assert_eq!(comics[0].about.art.as_deref(), Some("Pioneer Tales/Cover.PNG"));
        assert_eq!(std::fs::read(lib.join("Pioneer Tales/Cover.PNG")).unwrap(), THEIRS);
    })
    .await;
}

#[tokio::test]
async fn a_kept_comic_without_art_gets_its_cover_on_the_next_scan_and_one_with_art_is_left_as_it_is() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("art-backfill");
        let cfg = config(&tmp);
        let lib = Path::new(&cfg.library_root);
        std::fs::create_dir_all(lib.join("Saga")).unwrap();
        let info = |n: &str| comic_info(&[("Series", "Saga"), ("Number", n), ("Year", "2013")]);
        let (cbr_info, cbz_info) = (info("013"), info("014"));
        let cbr = palantarr_probe::testing::rar5(&[
            In("01.jpg", COVER, false),
            In("02.jpg", b"page", false),
            In("ComicInfo.xml", cbr_info.as_bytes(), false),
        ]);
        std::fs::write(lib.join("Saga/Saga 013 (2013).cbr"), cbr).unwrap();
        let cbz = zip(&[In("01.jpg", COVER, true), In("ComicInfo.xml", cbz_info.as_bytes(), true)]);
        std::fs::write(lib.join("Saga/Saga 014 (2013).cbz"), cbz).unwrap();

        let plugin = Comics::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let by_file = |comics: &[ComicRecord], ext: &str| {
            comics.iter().find(|c| c.file_path.as_deref().is_some_and(|p| p.ends_with(ext))).cloned().unwrap()
        };
        let comics = plugin.comics.list().await.unwrap();
        let (cbr, cbz) = (by_file(&comics, ".cbr"), by_file(&comics, ".cbz"));
        assert_eq!(cbr.about.art, cbr.file_path, "a new CBR's own cover, from its RAR");
        assert_eq!(cbz.about.art, cbz.file_path);
        assert!(!lib.join("Saga/cover.jpg").exists(), "a scan's new comic writes no series cover");

        // Kept before its cover could be read: none.
        plugin
            .comics
            .put(&ComicRecord { about: Described { art: None, ..cbr.about.clone() }, ..cbr.clone() })
            .await
            .unwrap();
        let before = palantarr_manager::testing::versions::<ComicRecord>().await;
        plugin.scan_library_with(&cfg).await.unwrap();
        let after = palantarr_manager::testing::versions::<ComicRecord>().await;
        let backfilled = plugin.comics.get(&cbr.id).await.unwrap().unwrap();
        assert_eq!(backfilled.about.art, cbr.file_path, "its cover, backfilled");
        assert_ne!(after[&cbr.id], before[&cbr.id]);
        assert_eq!(after[&cbz.id], before[&cbz.id], "a comic with its art isn't written again");
        assert_eq!(plugin.comics.get(&cbz.id).await.unwrap().unwrap(), cbz);
        assert_eq!(std::fs::read(lib.join("Saga/cover.jpg")).unwrap(), COVER, "and its series' cover");

        // Once it has it, nothing is written again.
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(palantarr_manager::testing::versions::<ComicRecord>().await, after);
    })
    .await;
}

/// A comic the library holds under a scan's record, the catalogue knowing
/// nothing of it, asked for by its name, is that comic: answered as owned,
/// still holding its file, nothing fetched again.
#[tokio::test]
async fn a_comic_owned_asked_for_by_its_name_is_not_fetched_again() {
    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(vec![]));
    let seen = asked.clone();
    server.answer_broker(move |req| {
        seen.lock().unwrap().push(req.capability.clone());
        Ok(palantarr_manager::testing::quality(req).unwrap_or_default())
    });
    server
        .within(async {
            let tmp = TempDir::new("owned-by-name");
            let cfg = config(&tmp);
            let lib = Path::new(&cfg.library_root);
            std::fs::create_dir_all(lib.join("Pirates Comics")).unwrap();
            std::fs::write(lib.join("Pirates Comics/Pirates Comics #2.cbz"), cbz(&["01.jpg"], &[])).unwrap();
            let plugin = Comics::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let scanned = plugin.comics.list().await.unwrap();
            assert_eq!(scanned.len(), 1, "{scanned:#?}");

            let item = ItemRef::new("comic", "Pirates Comics #2");
            let outcome = plugin.request(item.clone()).await.unwrap();
            assert_eq!(outcome.status, RequestStatus::Available, "{outcome:?}");

            let kept = plugin.comics.list().await.unwrap();
            assert_eq!(kept.len(), 1, "{kept:#?}");
            let one = &kept[0];
            assert_eq!((one.id.as_str(), one.status.as_str()), (scanned[0].id.as_str(), "owned"));
            assert_eq!(one.file_path, scanned[0].file_path);
            assert_eq!(one.asked_as, ["Pirates Comics #2"]);
            let asked = asked.lock().unwrap().clone();
            assert!(!asked.iter().any(|c| c.starts_with("indexer") || c.starts_with("download")), "{asked:?}");
            let status = plugin.request_status(vec![item]).await.unwrap();
            assert_eq!(status[0].status, RequestStatus::Available, "{status:?}");
        })
        .await;
}
