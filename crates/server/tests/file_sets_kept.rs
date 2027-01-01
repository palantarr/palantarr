//! The files of a plugin's program on a device keeping a copy of a server:
//! had from that server, as approved there, and kept with each item its
//! viewers open with them. Two real servers.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{extract::Path as UrlPath, routing::get as on_get};
use common::followed::{Film, Followed, Vault, device, get, keep, kept, until};
use palantarr_sdk::{
    FileSet, Manifest, NeededFile, SetFile, ViewedItem, Viewer, ViewerNeeds, ViewerOpen, ViewerVerb,
    runtime::{Host, Plugin, PluginError, router},
    testing::TempDir,
};
use palantarr_server::{api::AppState, file_sets::FileSets};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

const CORE: &[u8] = b"what plays it, as its digest says";
const NEWER: &[u8] = b"what plays it in the plugin's next version";

/// A viewer of films that needs `core` of the plugin's `parts`, whatever
/// it says it needs (`names`).
#[derive(Clone)]
struct Player {
    names: Arc<Mutex<Vec<&'static str>>>,
    bytes: Arc<Mutex<&'static [u8]>>,
}

impl Player {
    fn new() -> Player {
        Player { names: Arc::new(Mutex::new(vec!["core"])), bytes: Arc::new(Mutex::new(CORE)) }
    }
}

#[async_trait::async_trait]
impl Plugin for Player {
    fn manifest(&self) -> Manifest {
        let file = |path: &str, bytes: &[u8]| SetFile {
            path: path.into(),
            url: format!("https://files.example/{path}/{}", bytes.len()),
            sha256: hex::encode(Sha256::digest(bytes)),
            size: bytes.len() as u64,
        };
        let core = *self.bytes.lock().unwrap();
        let screen = Viewer {
            open: ViewerOpen::Component { module: "screen.js".into(), element: "a-screen".into() },
            ..Viewer::link("screen", "Screen", ViewerVerb::Play, ["video/x-matroska"])
        };
        Manifest {
            viewers: vec![screen],
            file_sets: vec![FileSet::new("parts", "Plays films", [file("core", core), file("other", b"other")])],
            on_devices: palantarr_sdk::OnDevices::Always,
            ..Manifest::new("player", "Player", core.len().to_string())
        }
    }

    async fn viewer_needs(&self, viewer: &str, item: ViewedItem) -> Result<ViewerNeeds, PluginError> {
        assert_eq!((viewer, item.files.len()), ("screen", 1));
        let names = self.names.lock().unwrap();
        let named = |path: &&str| NeededFile { set: "parts".into(), path: (*path).into() };
        Ok(ViewerNeeds { files: names.iter().map(named).collect() })
    }
}

/// Where the files are on the internet, and how often it was asked.
async fn internet() -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let core = on_get(move |UrlPath(size): UrlPath<usize>| {
        counted.fetch_add(1, Ordering::SeqCst);
        async move { if size == NEWER.len() { NEWER } else { CORE } }
    });
    (common::spawn(axum::Router::new().route("/core/{size}", core)).await, asked)
}

struct Two {
    there: Followed,
    /// The player there.
    theirs: Player,
    their_host: Host,
    device: String,
    state: AppState,
    player: Player,
    /// The player's own way to the device's server.
    host: Host,
    asked: Arc<AtomicUsize>,
    dir: TempDir,
}

/// A server with films and the player, its files approved or not, and a
/// device with the player too, which couldn't reach the internet.
async fn two(name: &str, approved: bool, here: Player) -> Two {
    let dir = TempDir::new(name);
    let (from, asked) = internet().await;
    let films = vec![Film::new("1", "One"), Film::new("2", "Two")];
    let files = FileSets::fetched_from(dir.path().join("there"), &from);
    let there = Followed::with_files(Vault::of(films), files).await;
    let theirs = Player::new();
    let their_host = serving(&theirs, &there.server.plugins).await;
    if approved {
        approve(&there.ui, true).await;
    }
    let nowhere = FileSets::fetched_from(dir.path().join("here"), "http://127.0.0.1:9");
    let (device, plugins, state) = device_with(&there.ui, &dir.path().join("copy"), nowhere).await;
    let host = serving(&here, &plugins).await;
    Two { there, theirs, their_host, device, state, player: here, host, asked, dir }
}

/// Serves `player`, registered with the server whose plugins' address is
/// `at`: its own way to it, which registers it again as it changes.
async fn serving(player: &Player, at: &str) -> Host {
    let url = common::spawn(router(Arc::new(player.clone()))).await;
    let host = Host::new(at, &url, None);
    host.register().await.unwrap();
    host
}

async fn device_with(server: &str, dir: &Path, files: FileSets) -> (String, String, AppState) {
    let (_, state) = device(server, dir).await;
    let state = state.with_file_sets(files);
    let serving = common::Server::serve(state.clone()).await;
    (serving.ui, serving.plugins, state)
}

async fn approve(server: &str, approved: bool) {
    let url = format!("{server}/api/v1/broker/grants/player/fetches.parts");
    let r = reqwest::Client::new().put(url).json(&json!({ "approved": approved })).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
}

impl Two {
    async fn has(&self, path: &str) -> bool {
        self.host.set_file_state("parts", path).await.is_ok_and(|s| s.held)
    }

    async fn line(&self, id: &str) -> Value {
        kept(&self.device, id).await.unwrap()
    }

    async fn remove(&self, id: &str) {
        let url = format!("{}/api/v1/kept/vault/film/{id}", self.device);
        assert_eq!(reqwest::Client::new().delete(url).send().await.unwrap().status(), 204);
    }

    async fn pass(&self) {
        assert_eq!(palantarr_server::follow::pass(&self.state).await.error, None);
        self.state.follows.as_ref().unwrap().offline().unwrap().tended().await;
    }
}

#[tokio::test]
async fn an_item_is_kept_with_what_opens_it_and_opens_with_the_server_away() {
    let mut t = two("needs-kept", true, Player::new()).await;
    let line = keep(&t.device, "1").await;
    assert!(line["needs_server"].is_null(), "{line}");
    assert_eq!(t.asked.load(Ordering::SeqCst), 1, "the server fetched it, the device had it from there");

    t.there.stop().await;
    assert!(t.has("core").await);
    assert_eq!(t.host.set_file("parts", "core").await.unwrap().as_deref(), Some(CORE));
    assert!(!t.has("other").await, "only what it needs");
}

#[tokio::test]
async fn what_two_items_need_is_kept_once_until_neither_is() {
    let t = two("needs-shared", true, Player::new()).await;
    let one = keep(&t.device, "1").await["size_bytes"].as_u64().unwrap();
    let two = keep(&t.device, "2").await["size_bytes"].as_u64().unwrap();
    assert_eq!(t.asked.load(Ordering::SeqCst), 1);
    let total = get(&format!("{}/api/v1/kept", t.device)).await["total_bytes"].as_u64().unwrap();
    assert_eq!(total, one + two + CORE.len() as u64, "counted once");

    t.remove("1").await;
    assert!(t.has("core").await, "the other still needs it");
    t.remove("2").await;
    until("it goes with the last", async || (!t.has("core").await).then_some(())).await;
}

#[tokio::test]
async fn not_approved_there_the_item_is_kept_and_says_it_needs_the_server_until_it_is() {
    let t = two("needs-unapproved", false, Player::new()).await;
    let line = keep(&t.device, "1").await;
    let why = line["needs_server"].as_str().unwrap();
    assert!(why.contains("Player") && why.contains("isn't approved"), "{why}");
    assert_eq!(t.asked.load(Ordering::SeqCst), 0, "nothing is fetched that isn't approved");

    approve(&t.there.ui, true).await;
    t.pass().await;
    assert!(t.line("1").await["needs_server"].is_null(), "{}", t.line("1").await);
    assert!(t.has("core").await);
}

#[tokio::test]
async fn a_file_that_is_another_there_or_that_no_one_declares_is_not_kept() {
    let other = Player::new();
    *other.bytes.lock().unwrap() = b"another version's bytes, of its own";
    let t = two("needs-other", true, other).await;
    let line = keep(&t.device, "1").await;
    assert!(line["needs_server"].as_str().unwrap().contains("another version"), "{line}");
    assert!(!t.has("core").await);

    *t.player.names.lock().unwrap() = vec!["../secret"];
    let line = keep(&t.device, "2").await;
    assert!(line["needs_server"].as_str().unwrap().contains("declares no file"), "{line}");
}

#[tokio::test]
async fn a_file_first_played_on_a_device_comes_from_its_server_too() {
    let t = two("needs-played", true, Player::new()).await;
    t.host.fetch_set_file("parts", "core").await.unwrap();
    until("it's here", async || t.has("core").await.then_some(())).await;
    assert_eq!(t.asked.load(Ordering::SeqCst), 1);
    assert!(t.dir.path().join("here").exists());
}

#[tokio::test]
async fn a_server_hands_over_only_what_its_plugins_declare_for_devices() {
    let t = two("needs-handed", true, Player::new()).await;
    let state = |plugin: &str, path: &str| format!("{}/api/v1/file-sets/{plugin}/parts/state/{path}", t.there.ui);
    let status = async |url: String| reqwest::get(url).await.unwrap().status().as_u16();
    assert_eq!(status(state("player", "core")).await, 200);
    assert_eq!(status(state("player", "none")).await, 404);
    assert_eq!(status(state("vault", "core")).await, 404);
    approve(&t.there.ui, false).await;
    assert_eq!(status(state("player", "core")).await, 403);
}

#[tokio::test]
async fn a_plugins_next_version_has_its_own_file_and_the_one_before_goes() {
    let t = two("needs-newer", true, Player::new()).await;
    keep(&t.device, "1").await;
    let kept = || {
        let folder = t.dir.path().join("here").join("player").join("parts");
        std::fs::read_dir(folder).map_or(0, Iterator::count)
    };
    assert_eq!(kept(), 1);

    *t.player.bytes.lock().unwrap() = NEWER;
    t.host.register().await.unwrap();
    t.pass().await;
    let why = t.line("1").await["needs_server"].clone();
    assert!(why.as_str().unwrap().contains("another version"), "the server has the one before: {why}");

    *t.theirs.bytes.lock().unwrap() = NEWER;
    t.their_host.register().await.unwrap();
    approve(&t.there.ui, true).await;
    t.pass().await;
    assert!(t.line("1").await["needs_server"].is_null(), "{}", t.line("1").await);
    assert_eq!(t.host.set_file("parts", "core").await.unwrap().as_deref(), Some(NEWER));
    assert_eq!(kept(), 1, "the one before is gone");
}
