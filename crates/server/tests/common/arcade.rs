//! A server with a plugin of games on it, which keeps saves of them, and
//! someone who played there: what the tests of a user's own data start from.

use std::{
    collections::BTreeMap,
    io::{Cursor, Read as _},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::{DateTime, Utc};
use palantarr_sdk::{
    BringDoc, BringRecords, BroughtDoc, CellFrom, Item, LibraryQuery, Manifest, MediaType, MergeRequest, Merged,
    NamesUsers, OfferedCapability, OnConflict, PlainFile, RecordBrought, RecordsBrought, SyncedCopy, UserCollection,
    UserData, UserDocOf, UserFile, UserItem, UserRecord, UserTable,
    runtime::{Plugin, PluginError, caller},
    service,
};
use palantarr_server::{api::AppState, file_sets::FileSets, registry::Registry, secrets::Sealer};
use palantarr_store::{Store, plugin_data::Scope, user_files::digest_of};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::{LOGIN_SECRET, Server, lines};

pub const ADA: &str = "ada@example.com";
pub const BO: &str = "bo@example.com";
pub const STATE: &[u8] = b"the state's own bytes";

/// A game's id here, its title, and its id everywhere.
pub type Game = (&'static str, &'static str, &'static str);

/// Has games, and keeps saves of them, documents by the game's id.
#[derive(Clone, Default)]
pub struct Arcade {
    pub games: Arc<Mutex<Vec<Game>>>,
    pub fails: Arc<AtomicBool>,
    /// Who asked for what, as it's kept in its own store.
    pub asked: Arc<Mutex<Vec<(String, String)>>>,
}

pub fn arcade(games: &[Game]) -> Arcade {
    Arcade { games: Arc::new(Mutex::new(games.to_vec())), ..Default::default() }
}

#[async_trait]
impl Plugin for Arcade {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![
                MediaType::new("game", "Games").table(
                    UserTable::new("Games (log)")
                        .finished()
                        .column("Name", CellFrom::Title)
                        .column("Year", CellFrom::field("year"))
                        .column("Day", CellFrom::FinishedAt { slashes: false })
                        .column("Labels", CellFrom::Tags),
                ),
            ],
            offers: [service::LIBRARY, service::LOOKUP]
                .map(|service| OfferedCapability { cache_secs: Some(0), ..OfferedCapability::new(service) })
                .into(),
            user_collections: vec![
                UserCollection::new("saves").labelled("Saved games"),
                UserCollection::new("states").with_files(),
                UserCollection::new("prefs").on_conflict(OnConflict::NewestWins).secret(&["address"]),
                UserCollection::new("window").device_only(),
                UserCollection::new("best").on_conflict(OnConflict::AskPlugin),
            ],
            user_data: true,
            names_users: vec![
                NamesUsers::given("asked").labelled("What you asked for"),
                NamesUsers::not_theirs("limits", "an admin's limits"),
            ],
            ..Manifest::new("arcade", "Arcade", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let item = |(id, title, everywhere): &(&str, &str, &str)| Item {
            id: (*id).into(),
            media_type: "game".into(),
            title: (*title).into(),
            available: true,
            fields: BTreeMap::from([("year".to_owned(), json!(1994))]),
            external_ids: BTreeMap::from([("gameref".to_owned(), (*everywhere).to_owned())]),
            ..Default::default()
        };
        Ok(self.games.lock().unwrap().iter().map(item).collect())
    }

    async fn item(&self, _: &str, _: &str) -> Result<Option<Item>, PluginError> {
        Ok(None)
    }

    async fn take_user_data(&self) -> Result<UserData, PluginError> {
        if self.fails.load(Ordering::SeqCst) {
            return Err(PluginError::Upstream("out of order".into()));
        }
        let me = caller().unwrap().user;
        let item = |id: &str| Some(UserItem { plugin: "arcade".into(), media_type: String::new(), item_id: id.into() });
        let games = self.games.lock().unwrap().clone();
        let docs = games.iter().flat_map(|(id, title, _)| {
            [("saves", "srm", Some("data".to_owned())), ("states", "state", None)].map(|(collection, ending, field)| {
                UserDocOf {
                    collection: collection.into(),
                    key: (*id).into(),
                    title: Some((*title).into()),
                    item: item(id),
                    plain: Some(PlainFile { name: format!("{title}.{ending}"), field }),
                }
            })
        });
        let asked = self.asked.lock().unwrap().clone();
        let records = asked.into_iter().filter(|(who, _)| *who == me).map(|(_, id)| UserRecord {
            collection: "asked".into(),
            key: id.clone(),
            title: None,
            item: item(&id),
            value: json!({ "wanted": true }),
        });
        Ok(UserData { docs: docs.collect(), records: records.collect() })
    }

    /// The higher score.
    async fn merge(&self, _: &str, copies: MergeRequest) -> Result<Merged, PluginError> {
        if self.fails.load(Ordering::SeqCst) {
            return Err(PluginError::Upstream("out of order".into()));
        }
        let score = |copy: &SyncedCopy| serde_json::from_str::<Value>(copy.body.as_ref()?).ok()?["score"].as_u64();
        Ok(Merged { body: [copies.device, copies.server].into_iter().max_by_key(score).and_then(|c| c.body) })
    }

    async fn bring_user_doc(&self, doc: BringDoc) -> Result<BroughtDoc, PluginError> {
        let key = doc.moved().map_or_else(|| doc.key.clone(), |(_, to)| to.item_id.clone());
        Ok(BroughtDoc { key, value: doc.value })
    }

    async fn bring_user_data(&self, brought: BringRecords) -> Result<RecordsBrought, PluginError> {
        let me = caller().unwrap().user;
        let mut asked = self.asked.lock().unwrap();
        let records = brought.records.into_iter().map(|r| {
            let one = (me.clone(), r.item.unwrap().item_id);
            if asked.contains(&one) {
                return RecordBrought::There;
            }
            asked.push(one);
            RecordBrought::Added
        });
        Ok(RecordsBrought { records: records.collect() })
    }
}

/// Ada's server, with an arcade on it.
pub struct There {
    pub server: Server,
    pub store: Store,
    pub state: AppState,
    pub arcade: Arcade,
}

pub async fn there(arcade: Arcade) -> There {
    fetching(arcade, FileSets::default()).await
}

/// [`there`], the files its plugins need kept as `files` says.
pub async fn fetching(arcade: Arcade, files: FileSets) -> There {
    on(Store::in_memory().await.unwrap(), arcade, files).await
}

/// [`there`], keeping its data in `store`.
pub async fn on(store: Store, arcade: Arcade, files: FileSets) -> There {
    let state = AppState::new(Registry::new(), store.clone(), None, true).with_login_secret(LOGIN_SECRET);
    let state = state.with_sealer(Sealer::from_key(&"k".repeat(32)).unwrap()).with_file_sets(files);
    let server = Server::serve(state.clone()).await;
    assert!(server.register(arcade.clone(), None).await.status().is_success());
    There { server, store, state, arcade }
}

pub fn of(owner: &str) -> Scope<'_> {
    Scope { plugin: "arcade", owner }
}

pub fn at(day: u32) -> DateTime<Utc> {
    format!("2026-03-{day:02}T10:00:00Z").parse().unwrap()
}

impl There {
    pub async fn send(&self, user: &str, method: Method, path: &str, body: Option<Value>) -> reqwest::Response {
        let mut req = palantarr_sdk::testing::client().request(method, format!("{}/api/v1/{path}", self.server.ui));
        req = req.header("x-auth-request-email", user);
        if let Some(body) = body {
            req = req.json(&body);
        }
        req.send().await.unwrap()
    }

    pub async fn get(&self, user: &str, path: &str) -> Value {
        let r = self.send(user, Method::GET, path, None).await;
        assert_eq!(r.status(), StatusCode::OK, "{path}");
        r.json().await.unwrap()
    }

    pub async fn write(&self, owner: &str, collection: &str, key: &str, value: &Value, day: u32) {
        let text = value.to_string();
        self.store.put_text(of(owner), collection, key, &text, at(day), None).await.unwrap().unwrap();
    }

    pub async fn doc(&self, owner: &str, collection: &str, key: &str) -> Option<Value> {
        self.store.doc(of(owner), collection, key).await.unwrap().map(|d| d.value)
    }

    /// The archive of `user`'s, by the name of each file in it.
    pub async fn archive(&self, user: &str) -> (Vec<u8>, BTreeMap<String, Vec<u8>>) {
        self.archive_but(user, "").await
    }

    /// [`There::archive`], without the parts `leave_out` names.
    pub async fn archive_but(&self, user: &str, leave_out: &str) -> (Vec<u8>, BTreeMap<String, Vec<u8>>) {
        let r = self.send(user, Method::GET, &format!("my-data/archive?leave_out={leave_out}"), None).await;
        assert_eq!((r.status(), &r.headers()["content-type"]), (StatusCode::OK, &"application/zip".parse().unwrap()));
        let bytes = r.bytes().await.unwrap().to_vec();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
        let mut files = BTreeMap::new();
        for n in 0..zip.len() {
            let mut file = zip.by_index(n).unwrap();
            let mut read = vec![];
            file.read_to_end(&mut read).unwrap();
            files.insert(file.name().unwrap().to_string(), read);
        }
        (bytes, files)
    }

    pub async fn part(&self, user: &str, (at, size): (usize, usize), part: &[u8]) -> reqwest::Response {
        palantarr_sdk::testing::client()
            .put(format!("{}/api/v1/my-data/upload?at={at}&size={size}", self.server.ui))
            .header("x-auth-request-email", user)
            .header("content-type", "application/octet-stream")
            .body(part.to_vec())
            .send()
            .await
            .unwrap()
    }

    /// Sends `archive` in parts and brings it back: its last line.
    pub async fn bring(&self, user: &str, archive: &[u8]) -> Value {
        let mut at = 0;
        for part in archive.chunks(700.max(archive.len() / 50)) {
            let r = self.part(user, (at, archive.len()), part).await;
            assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
            at += part.len();
        }
        let said = lines(self.send(user, Method::POST, "my-data/bring", None).await).await;
        assert!(said.iter().rev().skip(1).all(|l| l["line"] == "step"), "{said:?}");
        said.last().unwrap().clone()
    }

    /// Ada's own storage, the one linked, once no copy is being made.
    pub async fn rested(&self) -> Value {
        for _ in 0..6000 {
            let one = self.get(ADA, "my-data/storage").await["linked"][0].clone();
            if one["running"].is_null() {
                return one;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("a copy is still being made");
    }

    /// The one linked, once a copy to it was asked for and made.
    pub async fn copied(&self, id: &str) -> Value {
        let r = self.send(ADA, Method::POST, &format!("my-data/storage/{id}/copy"), None).await;
        assert_eq!(r.status(), StatusCode::ACCEPTED);
        self.rested().await
    }

    /// The last line of bringing `copy` back from the storage linked as `id`.
    pub async fn brought(&self, id: &str, copy: &str) -> Value {
        let path = format!("my-data/storage/{id}/bring");
        let said = lines(self.send(ADA, Method::POST, &path, Some(json!({ "copy": copy }))).await).await;
        said.last().unwrap().clone()
    }

    /// Ada's account here: some of everything.
    pub async fn played(&self) {
        let settings = json!({ "theme": "dusk", "home": [1, 2] });
        assert!(self.send(ADA, Method::PUT, "settings", Some(settings)).await.status().is_success());
        let place = json!({ "position": 0.25, "cursor": "level-2" });
        assert!(self.send(ADA, Method::PUT, "progress/arcade/game/g1", Some(place)).await.status().is_success());
        let tag = json!({ "media_type": "game", "external_ids": { "gameref": "900" } });
        assert!(self.send(ADA, Method::PUT, "tags/cosy", Some(tag)).await.status().is_success());
        self.write(ADA, "saves", "g1", &json!({ "data": BASE64.encode(b"SRAM"), "title": "Micro City" }), 1).await;
        let file = UserFile { sha256: digest_of(STATE), size: STATE.len() as u64 };
        self.store.add_to_user_file(of(ADA), &file, 0, STATE.to_vec()).await.unwrap().unwrap();
        self.write(ADA, "states", "g1", &json!({ "file": file }), 1).await;
        self.write(ADA, "prefs", "all", &json!({ "volume": 3, "address": "https://hook.example/s3cret" }), 1).await;
        self.write(ADA, "window", "all", &json!({ "wide": true }), 1).await;
        self.write(BO, "saves", "g1", &json!({ "data": BASE64.encode(b"bo's"), "title": "Micro City" }), 1).await;
        *self.arcade.asked.lock().unwrap() = vec![(ADA.into(), "g1".into()), (BO.into(), "g2".into())];
    }
}

pub const GAMES: [(&str, &str, &str); 2] = [("g1", "Micro City", "900"), ("g2", "Orbit Line", "901")];
