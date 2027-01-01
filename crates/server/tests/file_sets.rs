//! A program made of files, through a real server without a launcher: an
//! admin approves it once, each file is fetched as the plugin first asks,
//! checked before it's read, and kept for that plugin alone.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use palantarr_sdk::{
    FileSet, Manifest, SetFile, SetFileState,
    runtime::{self, Host, HostError},
    testing::{TempDir, cut_off},
    under_way::CUT_OFF,
};
use palantarr_server::{api, file_sets::FileSets, registry::Registry};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

const CORE: &[u8] = b"a core's bytes, as its digest says";

fn file(path: &str, at: &str, bytes: &[u8]) -> SetFile {
    let sha256 = hex::encode(Sha256::digest(bytes));
    SetFile { path: path.into(), url: format!("https://files.example/{at}"), sha256, size: bytes.len() as u64 }
}

fn plugin(id: &str, files: Vec<SetFile>) -> Manifest {
    let file_sets = vec![FileSet::new("cores", "Runs games", files)];
    Manifest { id: id.into(), name: "Player".into(), version: "1".into(), file_sets, ..Default::default() }
}

/// Where files are fetched from: `core` as it is, `slow` a moment later,
/// `gone` not at all; and how often it was asked.
async fn files() -> (String, Arc<AtomicUsize>) {
    use axum::{http::StatusCode, routing::get};
    let asked = Arc::new(AtomicUsize::new(0));
    let (core, slow) = (asked.clone(), asked.clone());
    let app = axum::Router::new()
        .route(
            "/core",
            get(move || {
                core.fetch_add(1, Ordering::SeqCst);
                async { CORE }
            }),
        )
        .route(
            "/slow",
            get(move || {
                slow.fetch_add(1, Ordering::SeqCst);
                async {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    CORE
                }
            }),
        )
        .route("/gone", get(|| async { StatusCode::NOT_FOUND }));
    (common::spawn(app).await, asked)
}

async fn serving(files: FileSets) -> common::Server {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    common::Server::serve(state.with_file_sets(files).with_login_secret(common::LOGIN_SECRET)).await
}

/// A plugin whose manifest a new version of it changes.
#[derive(Clone)]
struct Versions(Arc<std::sync::Mutex<Manifest>>);

#[async_trait::async_trait]
impl runtime::Plugin for Versions {
    fn manifest(&self) -> Manifest {
        self.0.lock().unwrap().clone()
    }
}

/// `plugin`'s own way to `server`.
async fn registered(server: &common::Server, plugin: Manifest) -> Host {
    running(server, common::Fixed(plugin)).await
}

async fn running(server: &common::Server, plugin: impl runtime::Plugin) -> Host {
    let url = common::spawn(runtime::router(Arc::new(plugin))).await;
    let host = Host::new(&server.plugins, &url, None);
    host.register().await.unwrap();
    host
}

/// What the admin is shown.
async fn grants(server: &common::Server) -> Value {
    let answer = reqwest::get(format!("{}/api/v1/broker/grants", server.ui)).await.unwrap();
    answer.json::<Value>().await.unwrap()["grants"].take()
}

async fn decide(server: &common::Server, plugin: &str, approved: Option<bool>) -> reqwest::Response {
    let url = format!("{}/api/v1/broker/grants/{plugin}/fetches.cores", server.ui);
    reqwest::Client::new().put(url).json(&json!({ "approved": approved })).send().await.unwrap()
}

/// `path` once it's no longer being fetched.
async fn settled(host: &Host, path: &str) -> SetFileState {
    let state = async || host.set_file_state("cores", path).await.unwrap();
    let state = palantarr_sdk::testing::eventually(state, |state| !state.fetching).await;
    assert!(!state.fetching, "{path} is still being fetched");
    state
}

/// How many files are kept in `dir`.
fn kept(dir: &std::path::Path) -> usize {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|e| if e.path().is_dir() { kept(&e.path()) } else { 1 }).sum()
}

fn denied(refused: HostError) -> String {
    match refused {
        HostError::PermissionDenied { permission, message } if permission == "fetches.cores" => message,
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn a_set_is_approved_with_no_launcher_and_fetched_as_it_is_asked_for() {
    let ((from, asked), dir) = (files().await, TempDir::new("file-sets"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host =
        registered(&server, plugin("player", vec![file("a/b.data", "core", CORE), file("c", "slow", CORE)])).await;
    let why = denied(host.fetch_set_file("cores", "a/b.data").await.unwrap_err());
    assert!(why.contains("isn't approved yet"), "{why}");

    // What the admin is shown: how much, and from where.
    let shown = &grants(&server).await[0];
    assert_eq!(shown["files"], json!({ "count": 2, "size": 2 * CORE.len(), "from": ["files.example"] }));
    assert_eq!(decide(&server, "player", Some(true)).await.status(), 200);
    assert_eq!((asked.load(Ordering::SeqCst), kept(dir.path())), (0, 0), "approving fetches nothing");

    let before = host.set_file_state("cores", "a/b.data").await.unwrap();
    assert_eq!(before, SetFileState { size: CORE.len() as u64, ..Default::default() }, "nor does asking");
    assert_eq!(host.set_file("cores", "a/b.data").await.unwrap(), None);
    host.fetch_set_file("cores", "a/b.data").await.unwrap();
    assert!(settled(&host, "a/b.data").await.held);
    assert_eq!(host.set_file("cores", "a/b.data").await.unwrap().unwrap(), CORE);
    // Held: asked for again, it isn't fetched again.
    assert!(host.fetch_set_file("cores", "a/b.data").await.unwrap().held);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_file_two_ask_for_at_once_is_fetched_once() {
    let ((from, asked), dir) = (files().await, TempDir::new("file-sets-once"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&server, plugin("player", vec![file("c", "slow", CORE)])).await;
    decide(&server, "player", Some(true)).await;
    let (one, two) = tokio::join!(host.fetch_set_file("cores", "c"), host.fetch_set_file("cores", "c"));
    assert!(one.unwrap().fetching && two.unwrap().fetching);
    assert!(settled(&host, "c").await.held);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_fetch_stopped_part_way_says_so_and_is_begun_again_as_it_is_asked_for() {
    let ((from, asked), dir) = (files().await, TempDir::new("file-sets-cut-off"));
    let sets = FileSets::fetched_from(dir.path(), &from);
    let player = || plugin("player", vec![file("c", "slow", CORE)]);
    let (theirs, begun) = (sets.clone(), asked.clone());
    cut_off(async move {
        let server = serving(theirs).await;
        let host = registered(&server, player()).await;
        decide(&server, "player", Some(true)).await;
        assert!(host.fetch_set_file("cores", "c").await.unwrap().fetching);
        while begun.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;

    let server = serving(sets).await;
    let host = registered(&server, player()).await;
    decide(&server, "player", Some(true)).await;
    let state = host.set_file_state("cores", "c").await.unwrap();
    assert_eq!((state.fetching, state.failed.as_deref()), (false, Some(CUT_OFF)));
    host.fetch_set_file("cores", "c").await.unwrap();
    assert!(settled(&host, "c").await.held);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_file_that_is_not_the_one_declared_is_never_kept_and_says_why() {
    let ((from, _), dir) = (files().await, TempDir::new("file-sets-other"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let other = file("other", "core", &[0; CORE.len()]);
    let short = SetFile { size: 3, ..file("short", "core", CORE) };
    let host = registered(&server, plugin("player", vec![other, short, file("gone", "gone", CORE)])).await;
    decide(&server, "player", Some(true)).await;
    for (path, expected) in [("other", "its SHA-256 is"), ("short", "more than the 3 bytes"), ("gone", "404")] {
        host.fetch_set_file("cores", path).await.unwrap();
        let state = settled(&host, path).await;
        assert!(!state.held && state.failed.as_deref().is_some_and(|why| why.contains(expected)), "{path}: {state:?}");
        assert_eq!(host.set_file("cores", path).await.unwrap(), None);
        // Asked for again, it's tried again.
        assert!(host.fetch_set_file("cores", path).await.unwrap().failed.is_none(), "{path}");
        settled(&host, path).await;
    }
    assert_eq!(kept(dir.path()), 0);
}

#[tokio::test]
async fn a_file_is_fetched_from_the_public_internet_only() {
    let dir = TempDir::new("file-sets-local");
    let server = serving(FileSets::keeping_in(dir.path())).await;
    let local = SetFile { url: "https://127.0.0.1:9/core".into(), ..file("a", "core", CORE) };
    let host = registered(&server, plugin("player", vec![local])).await;
    decide(&server, "player", Some(true)).await;
    host.fetch_set_file("cores", "a").await.unwrap();
    let why = settled(&host, "a").await.failed.unwrap();
    assert!(why.contains("isn't on the public internet"), "{why}");
}

#[tokio::test]
async fn a_set_changed_or_revoked_is_refused_and_what_it_no_longer_names_goes() {
    let ((from, _), dir) = (files().await, TempDir::new("file-sets-changed"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let versions = Versions(Arc::new(std::sync::Mutex::new(plugin("player", vec![file("a", "core", CORE)]))));
    let host = running(&server, versions.clone()).await;
    decide(&server, "player", Some(true)).await;
    host.fetch_set_file("cores", "a").await.unwrap();
    assert!(settled(&host, "a").await.held);

    *versions.0.lock().unwrap() = plugin("player", vec![file("b", "core", b"another version")]);
    host.register().await.unwrap();
    let why = denied(host.set_file("cores", "b").await.unwrap_err());
    assert!(why.contains("changed since it was approved"), "{why}");
    let shown = &grants(&server).await[0];
    assert_eq!((&shown["effective_allowed"], &shown["files"]["changed"]), (&json!(false), &json!(true)));
    assert_eq!(kept(dir.path()), 1);
    decide(&server, "player", Some(true)).await;
    assert_eq!(kept(dir.path()), 0, "the file the new set doesn't name");
    assert_eq!(host.set_file("cores", "b").await.unwrap(), None, "approved again");

    decide(&server, "player", Some(false)).await;
    let why = denied(host.fetch_set_file("cores", "b").await.unwrap_err());
    assert!(why.contains("revoked"), "{why}");
}

#[tokio::test]
async fn revoking_removes_what_was_kept() {
    let ((from, _), dir) = (files().await, TempDir::new("file-sets-revoked"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&server, plugin("player", vec![file("a", "core", CORE)])).await;
    decide(&server, "player", Some(true)).await;
    host.fetch_set_file("cores", "a").await.unwrap();
    assert!(settled(&host, "a").await.held);
    decide(&server, "player", None).await;
    assert_eq!(kept(dir.path()), 0);
}

#[tokio::test]
async fn revoked_as_it_is_fetched_a_file_is_not_kept() {
    let ((from, asked), dir) = (files().await, TempDir::new("file-sets-midway"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&server, plugin("player", vec![file("c", "slow", CORE)])).await;
    decide(&server, "player", Some(true)).await;
    host.fetch_set_file("cores", "c").await.unwrap();
    while asked.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    decide(&server, "player", Some(false)).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(kept(dir.path()), 0);
    // Approved again, it's as if never asked for.
    decide(&server, "player", Some(true)).await;
    let state = host.set_file_state("cores", "c").await.unwrap();
    assert_eq!(state, SetFileState { size: CORE.len() as u64, ..Default::default() });
}

#[tokio::test]
async fn a_plugin_reads_its_own_files_and_only_those_it_declares() {
    let ((from, _), dir) = (files().await, TempDir::new("file-sets-own"));
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&server, plugin("player", vec![file("a", "core", CORE)])).await;
    let other = registered(&server, plugin("other", vec![file("mine", "core", CORE)])).await;
    decide(&server, "player", Some(true)).await;
    decide(&server, "other", Some(true)).await;
    host.fetch_set_file("cores", "a").await.unwrap();
    assert!(settled(&host, "a").await.held);
    for path in ["a", "../player/a", "A", "."] {
        let why = other.fetch_set_file("cores", path).await.unwrap_err().to_string();
        assert!(why.contains("404"), "{path}: {why}");
    }
    assert!(!other.set_file_state("cores", "mine").await.unwrap().held, "the same bytes, kept for another");
}

#[tokio::test]
async fn a_kept_file_changed_on_disk_is_found_out_after_a_restart() {
    let ((from, _), dir) = (files().await, TempDir::new("file-sets-restart"));
    let declared = || plugin("player", vec![file("a", "core", CORE)]);
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&server, declared()).await;
    decide(&server, "player", Some(true)).await;
    host.fetch_set_file("cores", "a").await.unwrap();
    assert!(settled(&host, "a").await.held);

    let again = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&again, declared()).await;
    let at = dir.path().join("player").join("cores").join(file("a", "core", CORE).sha256);
    std::fs::write(&at, [0; CORE.len()]).unwrap();
    // A new store, so approved again: the file kept by its name.
    decide(&again, "player", Some(true)).await;
    assert_eq!(host.set_file("cores", "a").await.unwrap(), None, "not what its digest says");
    host.fetch_set_file("cores", "a").await.unwrap();
    assert!(settled(&host, "a").await.held);
}

/// A file that nothing can read, though it could be removed, until this is
/// dropped.
struct Unread {
    #[cfg(windows)]
    _held: std::fs::File,
    #[cfg(unix)]
    at: std::path::PathBuf,
}

impl Unread {
    #[cfg(windows)]
    fn new(at: &std::path::Path) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_DELETE: u32 = 4;
        Unread { _held: std::fs::File::options().read(true).share_mode(FILE_SHARE_DELETE).open(at).unwrap() }
    }

    #[cfg(unix)]
    fn new(at: &std::path::Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o000)).unwrap();
        Unread { at: at.to_owned() }
    }
}

#[cfg(unix)]
impl Drop for Unread {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        // Gone, the assertion after says so.
        let _ = std::fs::set_permissions(&self.at, std::fs::Permissions::from_mode(0o600));
    }
}

#[tokio::test]
async fn a_kept_file_that_cant_be_read_for_now_is_never_removed() {
    let ((from, _), dir) = (files().await, TempDir::new("file-sets-unread"));
    let declared = || plugin("player", vec![file("a", "core", CORE)]);
    let server = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&server, declared()).await;
    decide(&server, "player", Some(true)).await;
    host.fetch_set_file("cores", "a").await.unwrap();
    assert!(settled(&host, "a").await.held);

    let again = serving(FileSets::fetched_from(dir.path(), &from)).await;
    let host = registered(&again, declared()).await;
    decide(&again, "player", Some(true)).await;
    let at = dir.path().join("player").join("cores").join(file("a", "core", CORE).sha256);
    let held = Unread::new(&at);
    if std::fs::File::open(&at).is_ok() {
        return; // As root on Unix, everything can be read.
    }
    let state = host.set_file_state("cores", "a").await.unwrap();
    assert!(!state.held && state.failed.as_deref().is_some_and(|why| why.contains("can't be read")), "{state:?}");
    drop(held);
    assert!(at.exists(), "a good file, held by another program for a moment");
    assert!(host.set_file_state("cores", "a").await.unwrap().held, "nor fetched again");
}

#[tokio::test]
async fn what_a_stopped_server_left_half_fetched_goes_as_it_starts() {
    let dir = TempDir::new("file-sets-half");
    let folder = dir.path().join("player").join("cores");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(".x.part"), b"half").unwrap();
    std::fs::write(folder.join("whole"), CORE).unwrap();
    let _files = FileSets::keeping_in(dir.path());
    assert_eq!(kept(dir.path()), 1);
}

#[tokio::test]
async fn a_server_with_no_data_folder_says_so() {
    let server = serving(FileSets::default()).await;
    registered(&server, plugin("player", vec![file("a", "core", CORE)])).await;
    let r = decide(&server, "player", Some(true)).await;
    assert_eq!(r.status(), 422);
    assert!(r.text().await.unwrap().contains("PALANTARR_DATA_DIR"));
}
