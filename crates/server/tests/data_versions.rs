//! What a plugin keeps outlives the version that wrote it: a newer one is
//! asked to bring it forward, and an older one never runs over it.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{Arc, Mutex};

use common::Server;
use palantarr_sdk::{
    Manifest,
    runtime::{self, Plugin, PluginError},
    testing::{cut_off, eventually},
};
use palantarr_server::{api::AppState, registry::Registry};
use palantarr_store::Store;
use reqwest::StatusCode;
use serde_json::{Value, json};

/// A plugin whose data is of `version`.
#[derive(Clone, Default)]
struct Songs {
    version: u32,
    /// Another plugin than `songs`, that can take over from it.
    instead: bool,
    /// What it's been asked to bring forward from.
    asked: Arc<Mutex<Vec<u32>>>,
    /// Why it can't, while there's a reason.
    fails: Arc<Mutex<Option<&'static str>>>,
    /// Never done, nor failing: until it's stopped.
    hangs: bool,
}

#[async_trait::async_trait]
impl Plugin for Songs {
    fn manifest(&self) -> Manifest {
        let (id, name, replaces) =
            if self.instead { ("tunes", "Tunes", vec!["songs".into()]) } else { ("songs", "Songs", vec![]) };
        Manifest { data_version: self.version, replaces, ..Manifest::new(id, name, format!("{}.0", self.version)) }
    }
    async fn bring_data_forward(&self, from: u32) -> Result<(), PluginError> {
        self.asked.lock().unwrap().push(from);
        if self.hangs {
            std::future::pending::<()>().await;
        }
        self.fails.lock().unwrap().map_or(Ok(()), |why| Err(PluginError::Upstream(why.into())))
    }
}

/// A server over `store`, as one starts: it recalls what it knew.
async fn over(store: &Store) -> Server {
    known(store).await.0
}

/// And what it knows of.
async fn known(store: &Store) -> (Server, Registry) {
    let state = AppState::new(Registry::new(), store.clone(), None, false).with_login_secret(common::LOGIN_SECRET);
    state.recall_plugins().await.unwrap();
    let registry = state.registry.clone();
    (Server::serve(state).await, registry)
}

async fn doctor_says(server: &Server, id: &str) -> Option<String> {
    let lines = common::lines(reqwest::get(format!("{}/api/v1/doctor", server.ui)).await.unwrap()).await;
    Some(lines.iter().find(|c| c["id"] == id)?["message"].as_str().unwrap().to_owned())
}

async fn from_version(store: &Store) -> Option<u32> {
    store.data_versions().await.unwrap()[0].from_version
}

/// A store holding a document of the plugin's, written by `version`.
async fn written_by(version: u32) -> Store {
    let store = Store::in_memory().await.unwrap();
    store.data_written_as("songs", version).await.unwrap();
    let scope = palantarr_store::plugin_data::Scope { plugin: "songs", owner: "" };
    store.put_doc(scope, "plays", "one", &json!({ "times": 3 }), None).await.unwrap().unwrap();
    store
}

#[tokio::test]
async fn a_newer_plugin_is_asked_once_to_bring_older_data_forward() {
    let store = written_by(1).await;
    let server = over(&store).await;
    let songs = Songs { version: 3, ..Default::default() };
    let url = server.serve_plugin(songs.clone(), Default::default()).await;
    assert_eq!(server.register_url(&url, None).await.status(), StatusCode::OK);
    assert_eq!(eventually(async || from_version(&store).await, Option::is_none).await, None);
    assert_eq!(doctor_says(&server, "plugin-data:songs").await, None);

    // The server started again, there's nothing left to bring.
    assert_eq!(over(&store).await.register_url(&url, None).await.status(), StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(*songs.asked.lock().unwrap(), [1], "told once");
}

#[tokio::test]
async fn one_that_cant_says_why_and_is_asked_again() {
    let store = written_by(1).await;
    let server = over(&store).await;
    let songs = Songs { version: 2, ..Default::default() };
    *songs.fails.lock().unwrap() = Some("a play has no song");
    let url = server.serve_plugin(songs.clone(), Default::default()).await;
    server.register_url(&url, None).await;
    let said = eventually(
        async || doctor_says(&server, "plugin-data:songs").await.unwrap_or_default(),
        |said| said.contains("a play has no song"),
    )
    .await;
    assert!(said.contains("from version 1 to 2: ") && said.contains("a play has no song"), "{said}");

    *songs.fails.lock().unwrap() = None;
    over(&store).await.register_url(&url, None).await;
    assert_eq!(eventually(async || from_version(&store).await, Option::is_none).await, None);
    assert_eq!(*songs.asked.lock().unwrap(), [1, 1]);
}

/// `songs` started at `port` and stopped, as its process ends, once it's
/// bringing its data forward: where it was.
async fn stopped_bringing(server: &Server, songs: &Songs, port: u16) -> u16 {
    let (plugins, songs) = (server.plugins.clone(), Songs { hangs: true, ..songs.clone() });
    let before = songs.asked.lock().unwrap().len();
    cut_off(async move {
        let bound = runtime::bind_at(port).await.unwrap();
        let port = bound.url.rsplit(':').next().unwrap().parse().unwrap();
        let _served = {
            let served = bound.serve(songs.clone(), &plugins, None);
            served.host.register().await.unwrap();
            eventually(async || songs.asked.lock().unwrap().len(), |n| *n > before).await;
            served
        };
        port
    })
    .await
}

const DATA: &str = "plugin-data:songs";

#[tokio::test]
async fn one_stopped_as_it_brings_it_forward_is_asked_again_as_soon_as_its_back() {
    let store = written_by(1).await;
    let server = over(&store).await;
    let songs = Songs { version: 2, ..Default::default() };
    let port = stopped_bringing(&server, &songs, 0).await;
    let said = eventually(
        async || doctor_says(&server, DATA).await.unwrap_or_default(),
        |said| said.contains("stopped or restarted"),
    )
    .await;
    assert_eq!(
        said,
        "from version 1 to 2: Songs stopped or restarted before this finished. It's asked again as soon as it's back."
    );

    let served = runtime::bind_at(port).await.unwrap().serve(songs.clone(), &server.plugins, None);
    served.host.register().await.unwrap();
    assert_eq!(eventually(async || from_version(&store).await, Option::is_none).await, None);
    assert_eq!(*songs.asked.lock().unwrap(), [1, 1]);
    assert_eq!(doctor_says(&server, DATA).await, None);
}

/// It may be what stops it: it's left to run without, for a while.
#[tokio::test]
async fn one_stopped_by_it_again_and_again_isnt_asked_each_time_it_starts() {
    let store = written_by(1).await;
    let server = over(&store).await;
    let songs = Songs { version: 2, ..Default::default() };
    let mut port = 0;
    for _ in 0..4 {
        port = stopped_bringing(&server, &songs, port).await;
        eventually(
            async || doctor_says(&server, DATA).await.unwrap_or_default(),
            |said| said.contains("stopped or restarted"),
        )
        .await;
    }
    let said = doctor_says(&server, DATA).await.unwrap();
    assert!(said.contains("4 times in a row") && said.contains("ten minutes"), "{said}");
    let served = runtime::bind_at(port).await.unwrap().serve(songs.clone(), &server.plugins, None);
    served.host.register().await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(songs.asked.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn one_not_here_since_the_server_started_is_waited_for_and_said_so() {
    let store = written_by(1).await;
    store.data_written_as("songs", 2).await.unwrap();
    let said = doctor_says(&over(&store).await, DATA).await;
    assert_eq!(said.as_deref(), Some("from version 1 to 2: waiting for songs to start"));
}

#[tokio::test]
async fn an_older_plugin_never_runs_over_newer_data() {
    let store = written_by(2).await;
    let server = over(&store).await;
    let older = Songs { version: 1, ..Default::default() };
    let r = server.register(older, None).await;
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let why = r.json::<Value>().await.unwrap()["error"].as_str().unwrap().to_owned();
    assert!(why.contains("Songs 1.0") && why.contains("version 1") && why.contains("version 2"), "{why}");
    let live: Vec<Value> = reqwest::get(format!("{}/api/v1/plugins", server.ui)).await.unwrap().json().await.unwrap();
    assert!(live.is_empty(), "it has no key, so it reaches none of it");
    assert_eq!(doctor_says(&server, "plugin-refused:songs").await.as_deref(), Some(why.as_str()));

    // The newer one runs, and the Doctor has nothing more to say.
    let newer = Songs { version: 2, ..Default::default() };
    assert_eq!(server.register(newer, None).await.status(), StatusCode::OK);
    assert_eq!(doctor_says(&server, "plugin-refused:songs").await, None);
}

/// What `tunes` can take over, as the app asks.
async fn replaces(server: &Server) -> Value {
    let url = format!("{}/api/v1/plugins/tunes/replaces", server.ui);
    reqwest::get(url).await.unwrap().json::<Value>().await.unwrap()["plugins"].clone()
}

/// Has `tunes` take over from `plugin`: the answer, and why not.
async fn take_over(server: &Server, plugin: &str) -> (StatusCode, String) {
    let url = format!("{}/api/v1/plugins/tunes/replaces/{plugin}", server.ui);
    let r = reqwest::Client::new().post(url).send().await.unwrap();
    let status = r.status();
    let said = r.json::<Value>().await.unwrap_or_default();
    (status, said["error"].as_str().unwrap_or_default().to_owned())
}

#[tokio::test]
async fn a_plugin_that_replaces_another_gets_its_data_when_an_admin_says_so() {
    let store = written_by(1).await;
    let (server, registry) = known(&store).await;
    let old = Songs { version: 1, ..Default::default() };
    assert_eq!(server.register(old, None).await.status(), StatusCode::OK);
    let tunes = Songs { version: 2, instead: true, ..Default::default() };
    assert_eq!(server.register(tunes.clone(), None).await.status(), StatusCode::OK);
    assert_eq!(
        replaces(&server).await,
        json!([{ "plugin": "songs", "name": "Songs", "documents": 1, "running": true }])
    );
    let (status, why) = take_over(&server, "songs").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(why.contains("Songs is still running"), "{why}");
    assert_eq!(take_over(&server, "another").await.0, StatusCode::UNPROCESSABLE_ENTITY, "one it doesn't name");

    registry.stopped("songs");
    assert_eq!(take_over(&server, "songs").await.0, StatusCode::OK);
    assert_eq!(replaces(&server).await, json!([]));
    let asked = eventually(async || tunes.asked.lock().unwrap().clone(), |a| !a.is_empty()).await;
    assert_eq!(asked, [1], "told what version it's of");
    let ours = palantarr_store::plugin_data::Scope { plugin: "tunes", owner: "" };
    assert_eq!(store.doc(ours, "plays", "one").await.unwrap().unwrap().value, json!({ "times": 3 }));
}

#[tokio::test]
async fn none_of_it_moves_to_one_that_cant_read_it() {
    let store = written_by(3).await;
    let server = over(&store).await;
    let tunes = Songs { version: 2, instead: true, ..Default::default() };
    assert_eq!(server.register(tunes, None).await.status(), StatusCode::OK);
    let (status, why) = take_over(&server, "songs").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(why.contains("version 3") && why.contains("version 2"), "{why}");
    assert_eq!(store.documents_kept("songs").await.unwrap(), 1);
}
