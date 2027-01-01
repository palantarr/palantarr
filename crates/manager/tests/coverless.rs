//! Covers asked for after a scan: whose are, how many at once, what's
//! remembered of it and what stops one said.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use palantarr_manager::art::Wanted;
use palantarr_manager::coverless::{self, Answer, Coverless, Covers, PER_SCAN, TRIES};
use palantarr_manager::file_tags::keep_library;
use palantarr_manager::testing::covers::{FROM_FILES, Lookups, from_files};
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{ArtworkRole, BrokerAnswer, BrokerResponse};
use serde_json::json;

fn poster() -> Wanted {
    Wanted { role: ArtworkRole::Cover, name: "poster".into(), there: vec!["poster".into()] }
}

/// Title `n` in a folder of its own under `lib`, its file there.
fn title(lib: &Path, n: usize) -> Coverless {
    let dir = format!("Title {n}");
    std::fs::create_dir_all(lib.join(&dir)).unwrap();
    let file = format!("{dir}/{dir}.mkv");
    std::fs::write(lib.join(&file), format!("{n}")).unwrap();
    Coverless {
        id: n.to_string(),
        title: dir.clone(),
        external_ids: BTreeMap::new(),
        file,
        dir,
        wanted: poster(),
        art: None,
    }
}

/// Every answer to `lacking`, asked about as a scan does, and what's left.
async fn asked(lib: &Path, lacking: &[Coverless]) -> (Vec<Answer>, Covers) {
    let root = lib.to_string_lossy();
    let mut asking = coverless::ask("a-manager", "a-type", &root, lacking.to_vec()).await.unwrap();
    let mut answers = vec![];
    while let Some(answer) = asking.next().await {
        answers.push(answer.unwrap());
    }
    (answers, asking.covers())
}

async fn kept(lib: &Path, titles: &[Coverless]) {
    keep_library(lib, titles.iter().map(|t| t.file.clone()).collect()).await.unwrap();
}

async fn server(has: bool) -> (FakeServer, Lookups) {
    from_files(Arc::new(Mutex::new(has))).await
}

#[tokio::test]
async fn a_scan_asks_about_so_many_and_the_next_about_the_rest() {
    let tmp = TempDir::new("coverless-many");
    let (server, lookups) = server(false).await;
    let titles: Vec<_> = (0..PER_SCAN + 2).map(|n| title(tmp.path(), n)).collect();
    server
        .within(async {
            // No file of theirs is kept yet: nowhere to remember it.
            assert_eq!(asked(tmp.path(), &titles).await, (vec![], Covers::default()));
            kept(tmp.path(), &titles).await;
            let (answers, covers) = asked(tmp.path(), &titles).await;
            assert_eq!((answers.len(), covers), (PER_SCAN, Covers { found: 0, waiting: 2 }));
            assert_eq!(covers.said().unwrap(), "2 title(s) still to find a cover for, by the next scans.");
            assert_eq!(asked(tmp.path(), &titles).await.0.len(), 2);
            assert_eq!(asked(tmp.path(), &titles).await, (vec![], Covers::default()));
            assert_eq!(lookups.lock().unwrap().len(), PER_SCAN + 2);
        })
        .await;
}

#[tokio::test]
async fn a_title_is_asked_about_again_by_new_ids_or_of_a_new_source() {
    let tmp = TempDir::new("coverless-again");
    let (server, lookups) = server(false).await;
    let mut one = title(tmp.path(), 1);
    server
        .within(async {
            kept(tmp.path(), std::slice::from_ref(&one)).await;
            let count = async |t: &Coverless| asked(tmp.path(), std::slice::from_ref(t)).await.0.len();
            assert_eq!((count(&one).await, count(&one).await), (1, 0));
            one.external_ids.insert("ref".into(), "a".into());
            assert_eq!((count(&one).await, count(&one).await), (1, 0), "it was identified");
            server.answer_providers(|_, _| vec![FROM_FILES.into(), "another".into()]);
            assert_eq!((count(&one).await, count(&one).await), (1, 0), "there's another source");
            server.answer_providers(|_, _| vec!["another".into()]);
            assert_eq!(count(&one).await, 0, "one fewer has nothing new to say");
            assert_eq!(lookups.lock().unwrap().len(), 3);
        })
        .await;
}

#[tokio::test]
async fn nobody_is_asked_where_theres_no_source_or_none_approved() {
    let tmp = TempDir::new("coverless-none");
    let server = FakeServer::start().await;
    let one = title(tmp.path(), 1);
    server
        .within(async {
            kept(tmp.path(), std::slice::from_ref(&one)).await;
            assert_eq!(asked(tmp.path(), std::slice::from_ref(&one)).await, (vec![], Covers::default()));
            // Nothing's remembered of it: a source that comes is asked.
            server.answer_providers(|_, _| vec![FROM_FILES.into()]);
            assert_eq!(asked(tmp.path(), &[one]).await.0.len(), 1);
        })
        .await;
}

#[tokio::test]
async fn a_folder_that_cant_be_written_in_is_said_and_no_source_troubled() {
    let tmp = TempDir::new("coverless-unwritable");
    let (server, lookups) = server(true).await;
    // Its folder can't hold a file: it is one.
    let one = Coverless { dir: "Title 1/Title 1.mkv".into(), ..title(tmp.path(), 1) };
    server
        .within(async {
            kept(tmp.path(), std::slice::from_ref(&one)).await;
            for _ in 0..2 {
                let (answers, _) = asked(tmp.path(), std::slice::from_ref(&one)).await;
                let [Answer { art: None, problems, .. }] = &answers[..] else { panic!("{answers:?}") };
                assert!(problems[0].starts_with("No cover can be kept beside it: "), "{problems:?}");
            }
            assert!(lookups.lock().unwrap().is_empty());
            // Nor do they keep others waiting, however many.
            let many = (2..PER_SCAN + 2)
                .map(|n| Coverless { dir: format!("Title {n}/Title {n}.mkv"), ..title(tmp.path(), n) });
            let mut titles: Vec<_> = many.collect();
            kept(tmp.path(), &titles).await;
            asked(tmp.path(), &titles).await;
            titles.push(title(tmp.path(), 99));
            kept(tmp.path(), &titles).await;
            assert_eq!(asked(tmp.path(), &titles).await.1.found, 1);
            // Once it can be written in, it's asked for.
            let mended = Coverless { dir: "Title 2".into(), ..titles[0].clone() };
            assert_eq!(asked(tmp.path(), &[mended]).await.1.found, 1);
        })
        .await;
}

#[tokio::test]
async fn a_cover_its_source_couldnt_make_is_said_and_asked_for_a_few_times_only() {
    let tmp = TempDir::new("coverless-failed");
    let (server, _) = server(true).await;
    let one = title(tmp.path(), 1);
    // A source answering a reference it then has no image for.
    server.answer_broker(|_| {
        let payload = json!([{ "roles": { "cover": "plugin-image:nothing" }, "from_file": true }]);
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: FROM_FILES.into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            kept(tmp.path(), std::slice::from_ref(&one)).await;
            for _ in 0..TRIES {
                let (answers, covers) = asked(tmp.path(), std::slice::from_ref(&one)).await;
                assert!(answers[0].problems[0].contains(FROM_FILES), "{answers:?}");
                assert_eq!(covers.found, 0);
            }
            assert!(asked(tmp.path(), &[one]).await.0.is_empty());
        })
        .await;
}

#[tokio::test]
async fn sources_that_cant_be_asked_are_an_error_and_nothing_is_remembered() {
    let tmp = TempDir::new("coverless-down");
    let (server, _) = server(true).await;
    let one = title(tmp.path(), 1);
    server.answer_broker(|_| Err("the server's down".into()));
    server
        .within(async {
            kept(tmp.path(), std::slice::from_ref(&one)).await;
            let root = tmp.path().to_string_lossy().into_owned();
            for _ in 0..2 {
                let mut asking = coverless::ask("a-manager", "a-type", &root, vec![one.clone()]).await.unwrap();
                assert!(asking.next().await.unwrap().is_err());
                assert_eq!(asking.covers().waiting, 1);
            }
        })
        .await;
}

/// A source that has made-for-it art of a title but fails for that one now
/// doesn't leave it a frame for good.
#[tokio::test]
async fn a_failed_source_isnt_taken_for_one_with_no_art() {
    for item_only in [true, false] {
        let tmp = TempDir::new("coverless-item-failed");
        let (server, _) = server(true).await;
        server.answer_broker(move |_| {
            let frame = json!([{ "roles": { "cover": "plugin-image:still" }, "from_file": true }]);
            let mut said = json!({ "answers": [{ "plugin": FROM_FILES, "payload": frame }], "failures": [] });
            match item_only {
                true => said["answers"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "plugin": "catalogue", "payload": [{ "error": "busy" }] })),
                false => said["failures"] = json!([{ "plugin": "catalogue", "error": "busy" }]),
            }
            Ok(serde_json::from_value(said).unwrap())
        });
        let mut one = title(tmp.path(), 1);
        one.external_ids.insert("ref".into(), "a".into());
        server
            .within(async {
                kept(tmp.path(), std::slice::from_ref(&one)).await;
                for _ in 1..TRIES {
                    assert_eq!(asked(tmp.path(), std::slice::from_ref(&one)).await.1.found, 0, "{item_only}");
                }
                let (answers, covers) = asked(tmp.path(), std::slice::from_ref(&one)).await;
                assert_eq!((answers[0].art.is_some(), covers.found), (true, 1), "better than nothing, at last");
            })
            .await;
    }
}
