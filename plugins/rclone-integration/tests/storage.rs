//! Storage of users' own through rclone, a made-up one: what goes there and
//! comes back, and what's said when it doesn't. rclone itself, against real
//! servers, is the live tests'. On Linux alone, which is what it runs on.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)] // Test code: a panic is the failure report.

mod common;

use common::{PASSWORD, There, bytes, link};
use palantarr_sdk::{
    FailureKind,
    runtime::{AssetStream, Plugin, PluginError},
};
use serde_json::json;

async fn whole(mut read: AssetStream) -> Result<Vec<u8>, String> {
    let mut all = vec![];
    while let Some(chunk) = read.chunks.recv().await {
        all.extend(chunk?);
    }
    Ok(all)
}

/// Opens `values` as a share of files: its id, and who reaches it.
async fn opened(there: &There, values: &serde_json::Value) -> Result<String, PluginError> {
    there.within(there.storage().open(link("smb", values))).await.map(|o| o.id)
}

/// Why it isn't opened, as its user reads it, and that nothing of it stays.
async fn unopened(there: &There, kind: &str, values: &serde_json::Value) -> PluginError {
    let why = there.within(there.storage().open(link(kind, values))).await.unwrap_err();
    assert!(there.kept.lock().unwrap().remotes.is_empty(), "{why}");
    assert!(!why.to_string().contains(PASSWORD), "{why}");
    why
}

#[tokio::test]
async fn files_go_there_are_listed_and_come_back() {
    let there = There::ready().await;
    there.kept.lock().unwrap().files.insert("files/notes.txt".into(), b"not a copy".to_vec());
    let id = &opened(&there, &json!({})).await.unwrap();
    let s = there.storage();
    assert!(s.files(id, None, None).await.unwrap().files.is_empty(), "no folder yet");
    s.put(id, "c1/saves/a b.srm", bytes(4, &["SR", "AM"], None)).await.unwrap();
    s.put(id, "c1/all.json", bytes(2, &["{}"], None)).await.unwrap();
    assert_eq!(there.names(), ["files/mine/c1/all.json", "files/mine/c1/saves/a b.srm", "files/notes.txt"]);

    let names = async |under, depth| {
        let all = s.files(id, under, depth).await.unwrap().files;
        all.into_iter().map(|f| (f.path, f.size)).collect::<Vec<_>>()
    };
    let (all, save) = (("c1/all.json".to_owned(), 2), ("c1/saves/a b.srm".to_owned(), 4));
    assert_eq!(names(None, None).await, [all.clone(), save.clone()]);
    assert_eq!(names(None, Some(2)).await, std::slice::from_ref(&all), "no deeper than asked");
    assert_eq!(names(Some("c1"), Some(3)).await, [all, save.clone()], "from the top, wherever it's looked from");
    assert_eq!(names(Some("c1/saves"), None).await, [save]);
    assert_eq!(names(Some("c1"), Some(1)).await, []);

    let read = s.get(id, "c1/saves/a b.srm").await.unwrap();
    assert_eq!(read.total_size, Some(4));
    assert_eq!(whole(read).await.unwrap(), b"SRAM");
    let gone = s.get(id, "c1/none").await.err().unwrap();
    assert!(matches!(&gone, PluginError::BadRequest(why) if why.contains("c1/none isn't there")), "{gone}");
}

#[tokio::test]
async fn a_folder_or_a_file_is_removed_and_one_that_isnt_there_already_was() {
    let there = There::ready().await;
    let id = &opened(&there, &json!({})).await.unwrap();
    let s = there.storage();
    for path in ["c1/a", "c1/b/c", "c2/a", "c10/a"] {
        s.put(id, path, bytes(1, &["x"], None)).await.unwrap();
    }
    s.remove(id, "c1").await.unwrap();
    s.remove(id, "c2/a").await.unwrap();
    s.remove(id, "c2/a").await.unwrap();
    assert_eq!(there.names(), ["files/mine/c10/a"]);
    // Gone between being looked for and removed; and its folder with it.
    let fails = |what, why| there.kept.lock().unwrap().fails.insert(what, why);
    fails("operations/deletefile", (404, "object not found"));
    s.remove(id, "c10/a").await.unwrap();
    fails("operations/stat", (404, "directory not found"));
    s.remove(id, "c10/a").await.unwrap();
    // One that wouldn't go is said.
    fails("operations/stat", (500, "i/o timeout"));
    assert!(s.remove(id, "c10/a").await.unwrap_err().to_string().contains("i/o timeout"));
    there.kept.lock().unwrap().fails.clear();
    fails("operations/purge", (500, "403 Forbidden"));
    assert_eq!(s.remove(id, "c10").await.unwrap_err().why().kind, FailureKind::Refused);
}

#[tokio::test]
async fn rclone_is_told_nothing_another_program_could_read() {
    let there = There::ready().await;
    let id = opened(&there, &json!({})).await.unwrap();
    let (password, _, options) = there.said();
    assert!(options.contains(&"--config=".to_owned()), "nothing kept on disk: {options:?}");
    assert!(options.iter().any(|o| o.starts_with("--http-proxy=http://127.0.0.1:")), "{options:?}");
    assert!(!options.iter().any(|o| o.contains(&password) || o.contains(PASSWORD)), "{options:?}");
    let made = &there.asked("config/create")[0];
    assert_eq!((&made["parameters"]["host"], &made["opt"]["obscure"]), (&json!(common::NEAR), &json!(true)));

    let closed = there.storage().close(&id).await.unwrap();
    assert!(closed.changed.is_empty());
    assert!(there.kept.lock().unwrap().remotes.is_empty(), "its sign-in is forgotten");
    for shut in [there.storage().files(&id, None, None).await.map(drop), there.storage().close(&id).await.map(drop)] {
        assert!(shut.unwrap_err().to_string().contains("isn't open"));
    }
}

#[tokio::test]
async fn an_encrypted_copy_shows_no_name_and_is_read_by_its_password() {
    let there = There::ready().await;
    let id = &opened(&there, &json!({ "encryptWith": "another-8Z" })).await.unwrap();
    let s = there.storage();
    s.put(id, "c1/Micro City.srm", bytes(4, &["SRAM"], None)).await.unwrap();
    let names = there.names();
    assert!(names.len() == 1 && names[0].starts_with("files/mine/") && !names[0].contains("Micro"), "{names:?}");
    assert_eq!(s.files(id, None, None).await.unwrap().files[0].path, "c1/Micro City.srm");
    assert_eq!(whole(s.get(id, "c1/Micro City.srm").await.unwrap()).await.unwrap(), b"SRAM");
    s.close(id).await.unwrap();
    assert!(there.kept.lock().unwrap().remotes.is_empty(), "neither the storage nor what encrypts it is left");
}

#[tokio::test]
async fn a_wrong_password_is_refused_without_being_told_back() {
    let there = There::ready().await;
    let why = unopened(&there, "smb", &json!({ "password": "wrong-pass-1X" })).await;
    assert_eq!(why.why().kind, FailureKind::Refused, "{why}");
    assert!(why.to_string().contains("refused the sign-in") && !why.to_string().contains("wrong-pass"), "{why}");
}

#[tokio::test]
async fn a_file_cut_off_half_way_is_never_taken_for_whole() {
    let there = There::ready().await;
    let id = &opened(&there, &json!({})).await.unwrap();
    let s = there.storage();
    for cut in [bytes(4, &["SR"], None), bytes(4, &["SR"], Some("the archive can't be read"))] {
        assert!(s.put(id, "c1/a", cut).await.unwrap_err().to_string().contains("unexpected EOF"));
    }
    assert!(there.names().is_empty());

    s.put(id, "c1/a", bytes(4, &["SRAM"], None)).await.unwrap();
    there.kept.lock().unwrap().cut = true;
    let read = s.get(id, "c1/a").await.unwrap();
    assert_eq!(read.total_size, Some(4));
    assert!(whole(read).await.is_err(), "said as it's read, not left short");
}

#[tokio::test]
async fn what_the_storage_wont_do_is_said_with_what_to_do() {
    let there = There::ready().await;
    let id = &opened(&there, &json!({})).await.unwrap();
    let s = there.storage();
    let fails = |what, why| there.kept.lock().unwrap().fails.insert(what, why);
    fails("operations/copyurl", (500, "507 Insufficient Storage"));
    let full = s.put(id, "c1/a", bytes(1, &["x"], None)).await.unwrap_err();
    assert!(full.to_string().contains("make room there"), "{full}");
    fails("operations/list", (500, "error in ListJSON: 401 Unauthorized"));
    assert_eq!(s.files(id, None, None).await.unwrap_err().why().kind, FailureKind::Refused);
    fails("read", (500, "dial tcp: connection refused"));
    assert_eq!(s.get(id, "c1/a").await.err().unwrap().why().kind, FailureKind::Unanswered);
}

#[tokio::test]
async fn rclone_that_ended_is_started_again() {
    let there = There::ready().await;
    let first = opened(&there, &json!({})).await.unwrap();
    let (password, ..) = there.said();
    there.ends().await;
    // Its end is seen as soon as it's asked after; until it has ended, it may answer.
    let shut =
        async || there.storage().files(&first, None, None).await.err().map(|e| e.to_string()).unwrap_or_default();
    let said = palantarr_sdk::testing::eventually(shut, |said| said.contains("isn't open")).await;
    assert!(said.contains("isn't open: open it again"), "{said}");
    let again = opened(&there, &json!({})).await.unwrap();
    there.storage().put(&again, "a", bytes(1, &["x"], None)).await.unwrap();
    assert_ne!(there.said().0, password, "with a password of its own");
}

#[tokio::test]
async fn the_key_a_host_shows_is_kept_and_its_connection_is_judged() {
    let there = There::ready().await;
    let id = there.within(there.storage().open(link("sftp", &json!({})))).await.unwrap().id;
    let options = there.asked("config/create")[0]["parameters"].clone();
    assert!(options["http_proxy"].as_str().unwrap().starts_with("http://127.0.0.1:"), "{options}");
    let closed = there.storage().close(&id).await.unwrap();
    assert_eq!(closed.changed["hostKey"], "ssh-ed25519 AAAAshown");
}

#[tokio::test]
async fn a_host_of_ones_own_network_is_linked_only_where_an_admin_named_it() {
    let there = There::ready().await;
    let why = unopened(&there, "smb", &json!({ "host": "192.168.1.6" })).await;
    assert!(why.to_string().contains("an admin says which of those"), "{why}");
    // This machine never is.
    unopened(&there, "smb", &json!({ "host": "127.0.0.1" })).await;
    let id = opened(&there, &json!({ "host": "[fd00::5]" })).await.unwrap();
    assert_eq!(there.asked("config/create").last().unwrap()["parameters"]["host"], "[fd00::5]");
    there.storage().close(&id).await.unwrap();
}

#[tokio::test]
async fn a_user_is_told_what_rclone_waits_for() {
    let there = There::start().await;
    there.offered(b"");
    let waits = async || there.within(there.storage().kinds()).await.unwrap().not_ready;
    there.server.refuse_file_sets(true);
    assert!(waits().await.unwrap().contains("An admin hasn't approved rclone yet"));
    assert!(unopened(&there, "smb", &json!({})).await.to_string().contains("hasn't approved"));
    assert!(!there.within(there.plugin.check("rclone")).await.unwrap().ok);
    there.server.refuse_file_sets(false);
    assert!(waits().await.unwrap().contains("rclone is being fetched"));

    // One opened meanwhile waits for it.
    let asked = json!({});
    let open = opened(&there, &asked);
    let arrives = async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        there.fetched(&there.script());
    };
    tokio::join!(open, arrives).0.unwrap();
    assert_eq!(waits().await, None);
    assert!(there.within(there.plugin.check("rclone")).await.unwrap().ok);
    assert!(there.within(there.plugin.check("else")).await.is_err());
}

#[tokio::test]
async fn a_release_that_cant_be_run_says_why() {
    let there = There::start().await;
    let why = async || unopened(&there, "smb", &json!({})).await.to_string();
    there.offered(b"not a zip");
    there.arrives(None);
    assert!(why().await.contains("rclone can't be unpacked"));
    there.fetched("neither a program nor a script");
    assert!(why().await.contains("rclone can't be started"));
    there.fetched("#!/bin/sh\necho 'unknown flag' >&2\nexit 1\n");
    assert!(why().await.contains("rclone stopped as it started"));
    // And once it's right, it is.
    there.fetched(&there.script());
    opened(&there, &json!({})).await.unwrap();
}
