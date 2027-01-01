//! The plugin's manifest, what it reads and doesn't, and its answer to
//! `file.tags` over HTTP.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::path::Path;

use palantarr_plugin_palantarr_fingerprinter::{FILES_MAX, Fingerprinter, ID, tag_file};
use palantarr_sdk::http::Method;
use palantarr_sdk::testing::{FakeServer, TempDir, sound_manifest};
use palantarr_sdk::{FileTags, FileTagsRequest, TaggedFile, UntaggedFile, service::FILE_TAGS};
use serde_json::{Value, json};

const NES: &[u8] = b"NES\x1a and the rest";

fn tag_in(root: &Path, path: &Path) -> TaggedFile {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let path = Some(path.to_string_lossy().into_owned());
    tag_file(root, &UntaggedFile { key: "k".into(), name, path, known: vec![] })
}

#[test]
fn its_manifest_is_sound_and_offers_file_tags_for_any_media_type() {
    let m = sound_manifest(&Fingerprinter, ID);
    let offer = m.offers.iter().find(|o| o.capability == FILE_TAGS).unwrap();
    assert!(offer.media_types.is_empty() && m.media_types.is_empty() && m.media_volume);
}

#[test]
fn a_file_outside_the_media_folder_is_told_by_its_name_alone() {
    let dir = TempDir::new("fingerprint-root");
    let root = dir.path().join("media");
    std::fs::create_dir_all(&root).unwrap();
    for (at, read) in [("media/game.bin", true), ("secret.bin", false)] {
        std::fs::write(dir.path().join(at), NES).unwrap();
        let got = tag_in(&root, &dir.path().join(at));
        assert_eq!((got.sure("platform"), got.unread.is_none()), (read.then_some("nes"), read), "{at}: {got:?}");
    }
    let up = tag_in(&root, &root.join("../secret.bin"));
    assert!(up.unread.is_some_and(|w| w.contains("outside")));
}

#[test]
fn one_that_isnt_there_or_isnt_a_file_is_answered_saying_why() {
    let dir = TempDir::new("fingerprint-gone");
    std::fs::create_dir(dir.path().join("folder.gba")).unwrap();
    for name in ["gone.gba", "folder.gba"] {
        let got = tag_in(dir.path(), &dir.path().join(name));
        assert!(got.unread.is_some(), "{name}");
        assert_eq!(got.sure("platform"), Some("gba"), "{name}: by its name");
    }
    let bare = tag_file(dir.path(), &UntaggedFile { key: "k".into(), name: "a.epub".into(), ..Default::default() });
    assert_eq!((bare.sure("format"), bare.unread.is_some()), (Some("epub"), true));
}

#[tokio::test]
async fn every_file_is_answered_once_and_too_many_are_refused() {
    let dir = TempDir::new("fingerprint-many");
    std::fs::write(dir.path().join("game.bin"), NES).unwrap();
    let file = |key: String, name: &str| {
        let path = Some(dir.path().join(name).to_string_lossy().into_owned());
        UntaggedFile { key, name: name.into(), path, known: vec![] }
    };
    let root = dir.path().to_path_buf();
    let files = vec![file("a".into(), "game.bin"), file("b".into(), "gone.pdf")];
    let answer = Fingerprinter.tagged(root.clone(), FileTagsRequest { files }).await.unwrap();
    let said: Vec<_> = answer.files.iter().map(|f| (f.key.as_str(), f.sure("format"))).collect();
    assert_eq!(said, [("a", Some("nes")), ("b", Some("pdf"))]);
    let files = (0..=FILES_MAX).map(|n| file(n.to_string(), "game.bin")).collect();
    assert!(Fingerprinter.tagged(root, FileTagsRequest { files }).await.is_err());
}

#[tokio::test]
async fn it_answers_over_http_and_refuses_what_isnt_asked_right() {
    let server = FakeServer::start().await;
    let serving = server.serve(Fingerprinter).await;
    let path = format!("/v1/capabilities/{FILE_TAGS}");
    let ask = async |payload: Value| serving.call(Method::Post, &path, None, Some(&payload)).await;
    let ok = ask(json!({ "files": [{ "key": "a", "name": "a.epub" }] })).await;
    assert_eq!(ok.status(), 200);
    let answer: FileTags = ok.json().unwrap();
    assert_eq!(answer.files[0].sure("format"), Some("epub"));
    assert_eq!(ask(json!({ "files": "no" })).await.status(), 422);
}
