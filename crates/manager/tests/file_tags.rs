//! A library's files tagged, kept, asked about again and corrected, by a
//! stand-in for the plugin that says what they are.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{Arc, Mutex};

use palantarr_manager::Collection;
use palantarr_manager::file_tags::{
    Corrected, FILES_PER_CALL, FileRecord, content_types, correct, files_answer, formats, library_tags, overlay,
    tag_library, tagged,
};
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{BrokerAnswer, BrokerResponse, Item, ItemFile};
use palantarr_sdk::{FileTag, FileTags, FileTagsRequest, TaggedFile, service::FILE_TAGS};

type Calls = Arc<Mutex<Vec<Vec<String>>>>;

/// Has `server` say each file is `tag`; the paths asked about, by call.
fn saying(server: &FakeServer, tag: &'static str, unread: Option<&'static str>) -> Calls {
    let calls = Calls::default();
    let heard = calls.clone();
    server.answer_broker(move |asked| {
        assert_eq!(asked.capability, FILE_TAGS);
        let asked: FileTagsRequest = serde_json::from_value(asked.payload.clone()).unwrap();
        heard.lock().unwrap().push(asked.files.iter().map(|f| f.key.clone()).collect());
        let said = |f: palantarr_sdk::UntaggedFile| TaggedFile {
            key: f.key,
            tags: vec![FileTag { tag: tag.into(), confidence: 60, why: "the stand-in".into() }],
            unread: unread.map(str::to_owned),
        };
        let payload = serde_json::to_value(FileTags { files: asked.files.into_iter().map(said).collect() }).unwrap();
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "says".into(), payload }], failures: vec![] })
    });
    calls
}

struct Library(TempDir);

impl Library {
    fn of(files: &[(&str, &str)]) -> Self {
        let lib = Library(TempDir::new("tagging"));
        for (name, holds) in files {
            lib.put(name, holds);
        }
        lib
    }

    fn put(&self, name: &str, holds: &str) {
        let at = self.0.path().join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, holds).unwrap();
    }

    /// Scans `files`: what failed.
    async fn scan(&self, files: &[&str]) -> Vec<String> {
        let mut failures = vec![];
        let files = files.iter().map(|f| ((*f).to_owned(), vec![])).collect();
        tag_library(self.0.path(), files, &mut failures).await.unwrap();
        failures
    }

    async fn correct(&self, path: &str, tags: &[&str]) -> Result<Vec<String>, String> {
        let tags = tags.iter().map(|t| (*t).to_owned()).collect();
        let asked = Corrected { id: "t".into(), path: path.into(), tags };
        correct(self.0.path(), &asked).await.map_err(|e| e.to_string())
    }
}

async fn tags_of(path: &str) -> Vec<String> {
    library_tags().await.unwrap().remove(path).map(|r| r.tags).unwrap_or_default()
}

#[tokio::test]
async fn a_file_is_asked_about_once_until_it_changes_and_forgotten_when_it_goes() {
    let server = FakeServer::start().await;
    let calls = saying(&server, "shape:round", None);
    let task = async {
        let lib = Library::of(&[("a/1.bin", "one"), ("a/2.bin", "two")]);
        assert!(lib.scan(&["a/1.bin", "a/2.bin"]).await.is_empty());
        lib.scan(&["a/1.bin", "a/2.bin"]).await;
        assert_eq!(calls.lock().unwrap().as_slice(), [["a/1.bin", "a/2.bin"]], "once");
        assert_eq!(tags_of("a/1.bin").await, ["shape:round"]);
        lib.put("a/2.bin", "another");
        lib.scan(&["a/1.bin", "a/2.bin"]).await;
        assert_eq!(calls.lock().unwrap().last().unwrap().as_slice(), ["a/2.bin"], "changed");
        lib.scan(&["a/2.bin"]).await;
        assert_eq!(library_tags().await.unwrap().len(), 1, "gone");
    };
    server.within(task).await;
}

#[tokio::test]
async fn where_its_kept_is_evidence_and_asked_about_again_when_it_changes() {
    let server = FakeServer::start().await;
    let calls = saying(&server, "shape:round", None);
    let task = async {
        let lib = Library::of(&[("a/1.bin", "one")]);
        for known in ["shelf:1", "shelf:1", "shelf:2"] {
            let files = vec![("a/1.bin".to_owned(), vec![known.to_owned()])];
            tag_library(lib.0.path(), files, &mut vec![]).await.unwrap();
        }
    };
    server.within(task).await;
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn many_files_are_asked_about_a_batch_at_a_time() {
    let server = FakeServer::start().await;
    let calls = saying(&server, "shape:round", None);
    let names: Vec<String> = (0..=FILES_PER_CALL).map(|n| format!("{n}.bin")).collect();
    let task = async {
        let lib = Library::of(&names.iter().map(|n| (n.as_str(), n.as_str())).collect::<Vec<_>>());
        lib.scan(&names.iter().map(String::as_str).collect::<Vec<_>>()).await;
    };
    server.within(task).await;
    let calls: Vec<usize> = calls.lock().unwrap().iter().map(Vec::len).collect();
    assert_eq!(calls, [FILES_PER_CALL, 1]);
}

#[tokio::test]
async fn with_none_to_ask_a_scan_goes_on_and_the_next_asks_again() {
    let server = FakeServer::start().await;
    server.answer_broker(|_| Ok(BrokerResponse::default()));
    let task = async {
        let lib = Library::of(&[("1.bin", "one")]);
        assert!(lib.scan(&["1.bin"]).await.is_empty(), "none installed is no failure");
        server.answer_broker(|_| Err("down".into()));
        assert_eq!(lib.scan(&["1.bin"]).await.len(), 1, "one that fails is");
        saying(&server, "shape:round", None);
        lib.scan(&["1.bin"]).await;
        assert_eq!(tags_of("1.bin").await, ["shape:round"]);
        // What it said stands while it's away.
        server.answer_broker(|_| Err("down".into()));
        lib.scan(&["1.bin"]).await;
        assert_eq!(tags_of("1.bin").await, ["shape:round"]);
        // Not once the file is another.
        lib.put("1.bin", "changed");
        lib.scan(&["1.bin"]).await;
        assert!(tags_of("1.bin").await.is_empty());
    };
    server.within(task).await;
}

#[tokio::test]
async fn a_file_whose_bytes_werent_read_is_asked_about_again() {
    let server = FakeServer::start().await;
    let calls = saying(&server, "shape:round", Some("locked"));
    let task = async {
        let lib = Library::of(&[("1.bin", "one")]);
        lib.scan(&["1.bin"]).await;
        lib.scan(&["1.bin"]).await;
        assert_eq!(files_answer(&["1.bin".into()]).await.unwrap()["files"][0]["unread"], "locked");
    };
    server.within(task).await;
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_correction_stands_before_any_answer_through_scans_moves_and_another_plugin() {
    let server = FakeServer::start().await;
    saying(&server, "shape:round", None);
    let task = async {
        let lib = Library::of(&[("1.bin", "one"), ("copy.bin", "one"), ("other.bin", "other")]);
        let all = ["1.bin", "copy.bin", "other.bin"];
        lib.scan(&all).await;
        assert_eq!(lib.correct("1.bin", &["shape:square", "size:big"]).await.unwrap(), ["shape:square", "size:big"]);
        assert_eq!(tags_of("copy.bin").await, ["shape:square", "size:big"], "the same bytes");
        assert_eq!(tags_of("other.bin").await, ["shape:round"]);
        let said = files_answer(&["1.bin".into()]).await.unwrap();
        assert_eq!(said["files"][0]["detected"][0]["tag"], "shape:round", "{said}");
        // Moved, forgotten, touched, and asked of another.
        saying(&server, "shape:oval", None);
        std::fs::rename(lib.0.path().join("1.bin"), lib.0.path().join("moved.bin")).unwrap();
        lib.scan(&["other.bin"]).await;
        lib.scan(&["moved.bin", "other.bin"]).await;
        assert_eq!(tags_of("moved.bin").await, ["shape:square", "size:big"]);
        assert_eq!(tagged(&lib.0.path().join("copy.bin")).await.unwrap().said("shape"), Some(("square", true)));
        let paths = [lib.0.path().join("copy.bin"), lib.0.path().join("other.bin")];
        assert_eq!(formats(&paths).await, [Some("bin".into()), Some("bin".into())], "no format said: by name");
        // Taken back.
        assert_eq!(lib.correct("moved.bin", &[]).await.unwrap(), ["shape:oval"]);
        lib.scan(&["moved.bin"]).await;
        assert_eq!(tags_of("moved.bin").await, ["shape:oval"]);
    };
    server.within(task).await;
}

#[tokio::test]
async fn a_correction_needs_no_plugin_and_no_scan_and_must_be_tags() {
    let server = FakeServer::start().await;
    server.answer_broker(|_| Ok(BrokerResponse::default()));
    let task = async {
        let lib = Library::of(&[("1.bin", "one")]);
        assert_eq!(lib.correct("1.bin", &["shape:square"]).await.unwrap(), ["shape:square"]);
        lib.scan(&["1.bin"]).await;
        assert_eq!(tags_of("1.bin").await, ["shape:square"]);
        for wrong in [&["square"][..], &["shape:"], &["shape:a", "shape:b"]] {
            assert!(lib.correct("1.bin", wrong).await.is_err(), "{wrong:?}");
        }
        assert!(lib.correct("gone.bin", &["shape:square"]).await.is_err());
        assert_eq!(tags_of("1.bin").await, ["shape:square"]);
    };
    server.within(task).await;
}

#[tokio::test]
async fn an_item_opens_as_its_files_are_not_as_theyre_named() {
    let item = |name: &str, types: &[&str]| Item {
        id: name.into(),
        files: vec![ItemFile { name: name.into(), ..Default::default() }],
        asset_types: types.iter().map(|t| (*t).to_owned()).collect(),
        ..Default::default()
    };
    let server = FakeServer::start().await;
    let task = async {
        let lib = Library::of(&[("film.mkv", "x"), ("game.bin", "y"), ("same.mp4", "z")]);
        saying(&server, "format:mp4", None);
        lib.scan(&["film.mkv", "same.mp4"]).await;
        let paths = [lib.0.path().join("film.mkv"), lib.0.path().join("same.mp4")];
        assert_eq!(formats(&paths).await, [Some("mp4".into()), Some("mp4".into())], "as said, not as named");
        saying(&server, "shape:round", None);
        tag_library(
            lib.0.path(),
            ["film.mkv", "same.mp4", "game.bin"].map(|f| (f.to_owned(), vec![])).into(),
            &mut vec![],
        )
        .await
        .unwrap();
        let mkv = palantarr_manager::assets::content_type_for_path("film.mkv").0;
        let mut items = [item("film.mkv", &[mkv]), item("game.bin", &[]), item("same.mp4", &["video/mp4"])];
        overlay(&mut items).await.unwrap();
        let types: Vec<_> = items.iter().map(|i| i.asset_types.clone()).collect();
        assert_eq!(types, [vec!["video/mp4".to_owned()], vec!["shape:round".into()], vec!["video/mp4".into()]]);
        let files = ["film.mkv", "same.mp4", "game.bin"];
        let told = content_types(files.into_iter()).await.unwrap();
        assert_eq!(told, [("film.mkv".to_owned(), "video/mp4".to_owned())].into(), "only what a name gets wrong");
        let mut one = [item("game.bin", &[])];
        overlay(&mut one).await.unwrap();
        assert_eq!(one[0].asset_types, ["shape:round"], "asked for alone");
        let stored = Collection::<FileRecord>::default().list().await.unwrap();
        assert!(stored.iter().find(|r| r.path == "same.mp4").unwrap().opens_as.is_empty());
    };
    server.within(task).await;
}
