//! A download after its import: one not seeded is taken off its client
//! then; one seeding stays until its client says it's done, then goes. The
//! library's link stays either way.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use palantarr_manager::{History, after_import};
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{BrokerAnswer, BrokerRequest, BrokerResponse, Download, DownloadQueue, DownloadRemoveRequest};
use serde_json::json;

/// A download client, `a-client`: its downloads (and where each is), and
/// the removals it was asked for. Each removal asking for its files
/// deletes them.
#[derive(Clone, Default)]
struct Client {
    downloads: Arc<Mutex<Vec<(Download, PathBuf)>>>,
    removed: Arc<Mutex<Vec<DownloadRemoveRequest>>>,
    down: Arc<Mutex<bool>>,
}

impl Client {
    fn has(&self, id: &str, path: &std::path::Path, seeding: bool) -> Download {
        let d = Download {
            id: id.into(),
            title: format!("Orbit.Line.2031.{id}"),
            status: "completed".into(),
            path: Some(path.to_string_lossy().into_owned()),
            seeding,
            ..Default::default()
        };
        self.downloads.lock().unwrap().push((d.clone(), path.to_owned()));
        d
    }

    fn seeds(&self, id: &str, seeding: bool) {
        for (d, _) in self.downloads.lock().unwrap().iter_mut().filter(|(d, _)| d.id == id) {
            d.seeding = seeding;
        }
    }

    fn removed(&self) -> Vec<DownloadRemoveRequest> {
        self.removed.lock().unwrap().clone()
    }

    fn answer(&self, asked: &BrokerRequest) -> Result<BrokerResponse, String> {
        assert_eq!(asked.plugin.as_deref(), Some("a-client"), "{} asked of its client", asked.capability);
        assert_eq!(asked.media_type.as_deref(), Some("film"));
        if *self.down.lock().unwrap() {
            return Ok(BrokerResponse { answers: vec![], failures: vec![] });
        }
        let payload = match asked.capability.as_str() {
            "queue" => {
                let items = self.downloads.lock().unwrap().iter().map(|(d, _)| d.clone()).collect();
                json!(DownloadQueue { items })
            }
            "download.remove" => {
                let req: DownloadRemoveRequest = serde_json::from_value(asked.payload.clone()).unwrap();
                let mut downloads = self.downloads.lock().unwrap();
                if let Some(at) = downloads.iter().position(|(d, _)| d.id == req.id) {
                    let (_, path) = downloads.remove(at);
                    if req.delete_files {
                        std::fs::remove_file(path).unwrap();
                    }
                }
                self.removed.lock().unwrap().push(req);
                json!({ "ok": true })
            }
            other => panic!("{other} isn't the client's"),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "a-client".into(), payload }], failures: vec![] })
    }
}

/// A server whose broker is `client`, a downloads folder and a library,
/// and a download `name` in the downloads folder linked into the library.
struct Stack {
    server: FakeServer,
    client: Client,
    _dirs: TempDir,
    downloads: PathBuf,
    library: PathBuf,
}

impl Stack {
    async fn start() -> Self {
        let server = FakeServer::start().await;
        let client = Client::default();
        let answering = client.clone();
        server.answer_broker(move |asked| answering.answer(asked));
        let dirs = TempDir::new("after-import");
        let (downloads, library) = (dirs.path().join("downloads"), dirs.path().join("library"));
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&library).unwrap();
        Stack { server, client, _dirs: dirs, downloads, library }
    }

    /// A download's file, and its library link.
    fn imported(&self, name: &str) -> (PathBuf, PathBuf) {
        let (file, linked) = (self.downloads.join(name), self.library.join(name));
        std::fs::write(&file, b"orbit line").unwrap();
        std::fs::hard_link(&file, &linked).unwrap();
        (file, linked)
    }

    fn library_root(&self) -> String {
        self.library.to_string_lossy().into_owned()
    }
}

#[tokio::test]
async fn a_download_not_seeded_is_taken_off_its_client_with_its_files_once_imported() {
    let s = Stack::start().await;
    let (file, linked) = s.imported("orbit.mkv");
    let d = s.client.has("h1", &file, false);
    s.server
        .within(after_import::settle(&History::default(), "film", "a-client", &d, &s.library_root()))
        .await
        .unwrap();

    assert_eq!(s.client.removed(), [DownloadRemoveRequest { id: "h1".into(), delete_files: true }]);
    assert!(!file.exists(), "its second name, in the downloads folder, is gone");
    assert_eq!(std::fs::read(&linked).unwrap(), b"orbit line", "the library's link stays");
}

#[tokio::test]
async fn a_seeding_download_stays_until_its_client_says_its_done_then_goes() {
    let s = Stack::start().await;
    let (file, linked) = s.imported("orbit.mkv");
    let d = s.client.has("h1", &file, true);
    let history = History::default();
    s.server.within(after_import::settle(&history, "film", "a-client", &d, &s.library_root())).await.unwrap();
    assert!(s.client.removed().is_empty(), "kept while it seeds");

    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 0);
    assert!(s.client.removed().is_empty() && file.exists(), "still seeding, still kept");

    s.client.seeds("h1", false);
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 1);
    assert_eq!(s.client.removed(), [DownloadRemoveRequest { id: "h1".into(), delete_files: true }]);
    assert!(!file.exists());
    assert_eq!(std::fs::read(&linked).unwrap(), b"orbit line", "the library's link stays");

    // Removed, it's forgotten: nothing is asked of it again.
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 0);
    assert_eq!(s.client.removed().len(), 1);
}

#[tokio::test]
async fn a_download_already_in_the_library_is_taken_off_its_client_keeping_its_files() {
    let s = Stack::start().await;
    let file = s.library.join("orbit.mkv");
    std::fs::write(&file, b"orbit line").unwrap();
    let d = s.client.has("h1", &file, false);
    s.server
        .within(after_import::settle(&History::default(), "film", "a-client", &d, &s.library_root()))
        .await
        .unwrap();

    assert_eq!(s.client.removed(), [DownloadRemoveRequest { id: "h1".into(), delete_files: false }]);
    assert!(file.exists(), "a library file is never the client's to delete");
}

#[tokio::test]
async fn a_seeding_download_its_client_cant_be_asked_about_is_kept_and_one_gone_from_it_forgotten() {
    let s = Stack::start().await;
    let history = History::default();
    let (one, _) = s.imported("one.mkv");
    let (two, _) = s.imported("two.mkv");
    let first = s.client.has("h1", &one, true);
    let second = s.client.has("h2", &two, true);
    for d in [&first, &second] {
        s.server.within(after_import::settle(&history, "film", "a-client", d, &s.library_root())).await.unwrap();
    }

    // The client answering nothing: both kept.
    *s.client.down.lock().unwrap() = true;
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 0);
    *s.client.down.lock().unwrap() = false;

    // The client took the first off itself: it's forgotten, never asked to go.
    s.client.downloads.lock().unwrap().retain(|(d, _)| d.id != "h1");
    s.client.seeds("h2", false);
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 1);
    assert_eq!(s.client.removed(), [DownloadRemoveRequest { id: "h2".into(), delete_files: true }]);
    s.client.downloads.lock().unwrap().clear();
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 0);
    assert_eq!(s.client.removed().len(), 1);
}

#[tokio::test]
async fn a_removal_that_fails_is_said_in_its_history_and_tried_again() {
    let s = Stack::start().await;
    let history = History::default();
    let (file, _) = s.imported("orbit.mkv");
    let d = s.client.has("h1", &file, true);
    s.server.within(after_import::settle(&history, "film", "a-client", &d, &s.library_root())).await.unwrap();
    s.client.seeds("h1", false);
    s.server.answer_broker(|asked| match asked.capability.as_str() {
        "queue" => {
            let d =
                Download { id: "h1".into(), title: "Orbit".into(), status: "completed".into(), ..Default::default() };
            let payload = json!(DownloadQueue { items: vec![d] });
            Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "a-client".into(), payload }], failures: vec![] })
        }
        _ => Ok(BrokerResponse {
            answers: vec![],
            failures: vec![palantarr_sdk::Failure::new("a-client", "torrent locked")],
        }),
    });
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 0);
    let said = s.server.within(history.list()).await.unwrap();
    assert!(said.iter().any(|e| e.details.as_deref().is_some_and(|d| d.contains("torrent locked"))), "{said:?}");

    let answering = s.client.clone();
    s.server.answer_broker(move |asked| answering.answer(asked));
    assert_eq!(s.server.within(after_import::sweep(&history, "film")).await.unwrap(), 1, "tried again");
}
