#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Videos through a fake server: what its brokered calls answer, and what
//! a failed one says.

use palantarr_plugin_palantarr_videos::{DOWNLOADING, Videos, VideosConfig, WANTED};
use palantarr_sdk::runtime::Plugin;
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{BrokerAnswer, BrokerResponse, Failure, ItemRef, RequestStatus, service};
use serde_json::json;

fn config(lib: &std::path::Path) -> VideosConfig {
    VideosConfig { library_root: lib.to_string_lossy().into_owned(), ..Default::default() }
}

fn asked(url: &str) -> ItemRef {
    ItemRef { media_type: "video".into(), item_id: url.into(), ..Default::default() }
}

#[tokio::test]
async fn a_failed_download_submit_is_said_and_the_video_stays_wanted() {
    let tmp = TempDir::new("videos-submit-failed");
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        if asked.capability == service::LOOKUP {
            return Ok(BrokerResponse::default());
        }
        assert_eq!(asked.capability, service::DOWNLOAD_SUBMIT);
        Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("a-downloader", "disk full")] })
    });
    let cfg = config(tmp.path());
    server
        .within(async {
            let outcome = Videos.request_with(&cfg, &asked("https://example.com/w/1")).await.unwrap();
            assert_eq!(outcome.status, RequestStatus::Requested);
            let said = outcome.message.unwrap();
            assert!(said.contains("a-downloader: disk full"), "{said}");
            let kept = Videos.all().await.unwrap();
            assert_eq!(kept.len(), 1);
            assert_eq!((kept[0].status.as_str(), kept[0].download_id.as_deref()), (WANTED, None));
        })
        .await;
}

#[tokio::test]
async fn a_taken_download_is_kept_with_its_id() {
    let tmp = TempDir::new("videos-submit-taken");
    let server = FakeServer::start().await;
    server.answer_broker(|_| {
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "a-downloader".into(), payload: json!({ "id": "dl-7" }) }],
            failures: vec![],
        })
    });
    let cfg = config(tmp.path());
    server
        .within(async {
            let outcome = Videos.request_with(&cfg, &asked("https://example.com/w/2")).await.unwrap();
            assert!(outcome.message.unwrap().contains("dl-7"));
            let kept = Videos.all().await.unwrap();
            assert_eq!((kept[0].status.as_str(), kept[0].download_id.as_deref()), (DOWNLOADING, Some("dl-7")));
        })
        .await;
}

#[tokio::test]
async fn a_failed_queue_fails_the_scan_and_says_why() {
    let tmp = TempDir::new("videos-queue-failed");
    let server = FakeServer::start().await;
    server.answer_broker(|asked| match asked.capability.as_str() {
        service::QUEUE => Err("the server is down".into()),
        _ => Ok(BrokerResponse::default()),
    });
    let cfg = config(tmp.path());
    server
        .within(async {
            let outcome = Videos.scan_with(&cfg).await.unwrap();
            assert!(!outcome.ok, "{}", outcome.message);
            assert!(outcome.message.contains("the server is down"), "{}", outcome.message);
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_tagged_with_a_wanted_video_is_imported_whatever_its_id_or_name() {
    let tmp = TempDir::new("videos-tagged");
    let file = tmp.path().join("downloads").join("clip.mp4");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"not really a video").unwrap();
    let tagged = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let (seen, path) = (tagged.clone(), file.to_string_lossy().into_owned());
    let server = FakeServer::start().await;
    server.answer_broker(move |asked| {
        let payload = match asked.capability.as_str() {
            service::DOWNLOAD_SUBMIT => {
                *seen.lock().unwrap() = asked.payload["item_id"].as_str().map(str::to_owned);
                json!({ "id": "dl-1" })
            }
            // Another id than the submit's: a downloader may say another.
            service::QUEUE => json!({ "items": [{
                "id": "dl-other", "title": "clip", "status": "completed", "path": path,
                "item_id": seen.lock().unwrap().clone(),
            }] }),
            _ => return Ok(BrokerResponse::default()),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "a-downloader".into(), payload }], failures: vec![] })
    });
    let cfg = config(&tmp.path().join("library"));
    server
        .within(async {
            Videos.request_with(&cfg, &asked("https://example.com/w/3")).await.unwrap();
            let id = Videos.all().await.unwrap()[0].id.clone();
            assert_eq!(tagged.lock().unwrap().as_deref(), Some(id.as_str()), "the download names its video");

            let scanned = Videos.scan_with(&cfg).await.unwrap();
            assert!(scanned.ok, "{}", scanned.message);
            let kept = Videos.all().await.unwrap();
            assert_eq!(kept.len(), 1);
            assert!(kept[0].is_owned(), "{:?}", kept[0]);
        })
        .await;
}

#[tokio::test]
async fn a_client_whose_queue_couldnt_be_read_beside_one_that_answered_is_a_warning_not_a_failure() {
    use palantarr_sdk::runtime::Plugin;
    let tmp = TempDir::new("videos-queue-partly");
    let server = FakeServer::start().await;
    server.answer_broker(|asked| match asked.capability.as_str() {
        service::QUEUE => Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "a-downloader".into(), payload: json!({ "items": [] }) }],
            failures: vec![Failure::new("another-downloader", "not set up")],
        }),
        _ => Ok(BrokerResponse::default()),
    });
    let cfg = config(tmp.path());
    let logs = palantarr_sdk::testing::Logs::capture();
    let completed: palantarr_sdk::PluginEvent = serde_json::from_value(json!({
        "id": "e1", "kind": "download.completed", "plugin": "a-downloader", "at": "2026-01-01T00:00:00Z",
    }))
    .unwrap();
    server
        .within(async {
            let scanned = Videos.scan_with(&cfg).await.unwrap();
            assert!(scanned.ok, "{}", scanned.message);
            Videos.on_event(completed).await.unwrap();
        })
        .await;
    let said = logs.text();
    assert!(said.lines().any(|l| l.contains("WARN") && l.contains("another-downloader: not set up")), "{said}");
}

#[tokio::test]
async fn each_step_of_a_request_is_logged_by_what_it_asks_for() {
    let tmp = TempDir::new("videos-steps");
    let server = FakeServer::start().await;
    server.answer_broker(|asked| match asked.payload["url"].as_str() {
        Some("https://example.com/w/taken.mp4") => Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "a-downloader".into(), payload: json!({ "id": "dl-9" }) }],
            failures: vec![],
        }),
        Some("https://example.com/w/full.mp4") => {
            Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("a-downloader", "disk full")] })
        }
        _ => Ok(BrokerResponse::default()),
    });
    let cfg = config(tmp.path());
    let logs = palantarr_sdk::testing::Logs::capture();
    server
        .within(async {
            for url in
                ["https://example.com/w/taken.mp4", "https://example.com/w/full.mp4", "https://example.com/w/none.mp4"]
            {
                Videos.request_with(&cfg, &asked(url)).await.unwrap();
            }
        })
        .await;

    let said = logs.text();
    let line = |has: &[&str]| {
        assert!(said.lines().any(|l| has.iter().all(|h| l.contains(h))), "no line with {has:?} in:\n{said}");
    };
    line(&["request=https://example.com/w/taken.mp4", "kept as wanted"]);
    line(&[
        "request=https://example.com/w/taken.mp4",
        "handing https://example.com/w/taken.mp4 to a downloader (https)",
    ]);
    line(&["request=https://example.com/w/taken.mp4", "a downloader took it as dl-9", "ms="]);
    line(&["WARN", "request=https://example.com/w/full.mp4", "a-downloader: disk full", "ms="]);
    line(&["request=https://example.com/w/none.mp4", "no downloader takes https: it stays wanted", "ms="]);
}

#[tokio::test]
async fn a_video_that_cant_be_whole_is_marked_and_left() {
    let tmp = TempDir::new("videos-broken");
    let (server, cfg) = (FakeServer::start().await, config(tmp.path()));
    let mdat = [&b"\0\0\0\x10ftypisom\0\0\0\0"[..], b"\0\0\0\x0cmdat1234"].concat();
    let moov = b"\0\0\0\x08moov";
    std::fs::write(tmp.path().join("Kite Day.mp4"), &mdat).unwrap();
    std::fs::write(tmp.path().join("Ferry Day.mp4"), [&mdat[..], moov].concat()).unwrap();
    let marks = async || {
        let kept = Videos.library(Default::default()).await.unwrap();
        let mut marks: Vec<_> =
            kept.into_iter().map(|i| (i.title, i.available, i.fields.get("broken").cloned())).collect();
        marks.sort_by(|a, b| a.0.cmp(&b.0));
        marks
    };
    server
        .within(async {
            for _ in 0..2 {
                let said = Videos.scan_with(&cfg).await.unwrap();
                assert!(said.ok && said.message.ends_with("wanted. 1 file(s) can't be whole."), "{said:?}");
                assert!(said.details[0].starts_with("Broken: Kite Day.mp4: "), "{said:?}");
                let broken = Some(json!(["No index"]));
                assert_eq!(marks().await, [("Ferry Day".into(), true, None), ("Kite Day".into(), true, broken)]);
                assert!(!Videos.check("whole-files").await.unwrap().ok);
            }
            std::fs::write(tmp.path().join("Kite Day.mp4"), [&mdat[..], moov].concat()).unwrap();
            Videos.scan_with(&cfg).await.unwrap();
            assert!(marks().await.iter().all(|(.., broken)| broken.is_none()));
            assert!(Videos.check("whole-files").await.unwrap().ok);
        })
        .await;
}
