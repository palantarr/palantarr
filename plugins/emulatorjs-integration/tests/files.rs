//! In-game saves as files, in a real folder: what a browser saves is there
//! for other programs, and what they save is there for the browser.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{collections::BTreeMap, fs, path::PathBuf};

use palantarr_file_ops::folder::RECYCLED;
use palantarr_plugin_emulatorjs_integration::{
    ID,
    files::{FOLDER, Game, MARKER, NAME, job, opening, settings},
};
use palantarr_sdk::{
    CONFLICT_INFIX, JobOutcome, Resolved,
    one_user::For,
    runtime::{Expect, Host, PluginStore},
    testing::{FakeServer, TempDir},
};
use serde_json::{Value, json};

const GAME: &str = "games:g1";
const FILE: &str = "Orbit (World).srm";

struct Device {
    host: Host,
    dir: TempDir,
    set: BTreeMap<String, Value>,
    _server: FakeServer,
}

impl Device {
    async fn new() -> Device {
        let (server, dir) = (FakeServer::start().await, TempDir::new("emulator-saves"));
        let set = BTreeMap::from([(FOLDER.to_owned(), json!(dir.path()))]);
        Device { host: server.host(), dir, set, _server: server }
    }

    /// One whose folder is Ada's, with her save `data` of the game.
    async fn with(data: &str) -> Device {
        let d = Device::new().await;
        d.browser_saves(GAME, "Orbit", "Orbit (World).gb", data).await;
        d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;
        assert_eq!(d.file(FILE).as_deref(), Some(data));
        d
    }

    fn store(&self) -> PluginStore {
        self.host.store_of("ada")
    }

    fn settings(&self) -> Resolved {
        Resolved::resolve(ID, &settings(), &self.set, |_| None)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn file(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.at(name)).ok()
    }

    async fn browser_saves(&self, key: &str, title: &str, file: &str, data: &str) {
        let doc = json!({ "data": base64(data), "title": title, "file": file, "writer": "a browser" });
        self.store().put("sram", key, &doc, Expect::Any).await.unwrap().unwrap();
    }

    async fn opened_by(&self, user: &str, key: &str, title: &str, file: &str) {
        let game = Game { key: key.into(), title: Some(title.into()), file: Some(file.into()), folder: None };
        self.opened(user, &game).await;
    }

    async fn opened(&self, user: &str, game: &Game) {
        let me = For { id: user.into(), name: user.to_uppercase() };
        opening(&self.host, self.host.store_of(user), &me, &self.settings(), game).await;
    }

    async fn job(&self) -> JobOutcome {
        job(&self.host, &self.settings(), 0).await.unwrap()
    }

    /// What's kept, by key: the save, and any copy beside it as `copy`.
    async fn kept(&self) -> BTreeMap<String, String> {
        let docs = self.store().list_all::<Value>("sram", "", None).await.unwrap();
        let name = |k: &str| if k.contains(CONFLICT_INFIX) { "copy".to_owned() } else { k.to_owned() };
        docs.iter().map(|d| (name(&d.key), text(d.value["data"].as_str().unwrap()))).collect()
    }
}

fn base64(data: &str) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(data)
}

fn sha256(data: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(data))
}

fn text(data: &str) -> String {
    use base64::Engine as _;
    String::from_utf8(base64::engine::general_purpose::STANDARD.decode(data).unwrap()).unwrap()
}

fn kept(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    all.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[tokio::test]
async fn a_save_goes_both_ways_between_the_browser_and_its_file() {
    let d = Device::with("one").await;
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "two").await;
    let done = d.job().await;
    assert!(done.ok && done.message.contains("1 saves of ADA"), "{done:?}");
    assert_eq!(d.file(FILE).as_deref(), Some("two"));
    assert_eq!(fs::read(d.at(RECYCLED).join(FILE)).unwrap(), b"one", "what it replaced");

    fs::write(d.at(FILE), "three").unwrap();
    assert!(d.job().await.ok);
    assert_eq!(d.kept().await, kept(&[(GAME, "three")]));
    assert!(d.job().await.ok);
    assert_eq!(d.file(FILE).as_deref(), Some("three"));
}

#[tokio::test]
async fn a_game_first_played_in_another_program_opens_with_its_save() {
    let d = Device::new().await;
    fs::write(d.at(FILE), "theirs").unwrap();
    d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;
    assert_eq!(d.kept().await, kept(&[(GAME, "theirs")]));
}

#[tokio::test]
async fn a_save_changed_in_both_is_kept_twice_until_the_user_chooses() {
    let d = Device::with("one").await;
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "browser").await;
    fs::write(d.at(FILE), "program").unwrap();
    for _ in 0..2 {
        let done = d.job().await;
        assert!(!done.ok && done.message.contains("choose one under Saves"), "{done:?}");
        assert_eq!(d.kept().await, kept(&[(GAME, "browser"), ("copy", "program")]));
        assert_eq!(d.file(FILE).as_deref(), Some("program"), "left until then");
    }
    // The copy deleted: the save it is.
    let docs = d.store().list_all::<Value>("sram", "", None).await.unwrap();
    let copy = docs.iter().find(|k| k.key.contains(CONFLICT_INFIX)).unwrap();
    d.store().delete("sram", &copy.key, Expect::Any).await.unwrap().unwrap();
    assert!(d.job().await.ok);
    assert_eq!(d.file(FILE).as_deref(), Some("browser"));
    assert_eq!(d.kept().await, kept(&[(GAME, "browser")]));
}

/// The same save reached here by itself and as a file.
#[tokio::test]
async fn a_second_copy_the_same_as_the_save_is_dropped() {
    let d = Device::with("one").await;
    let key = format!("{GAME}{CONFLICT_INFIX}20260101T000000.000Z");
    d.store().put("sram", &key, &json!({ "data": base64("one") }), Expect::Any).await.unwrap().unwrap();
    assert!(d.job().await.ok);
    assert_eq!(d.kept().await, kept(&[(GAME, "one")]));
}

#[tokio::test]
async fn a_deletion_never_travels() {
    let d = Device::with("one").await;
    fs::remove_file(d.at(FILE)).unwrap();
    assert!(d.job().await.ok);
    assert_eq!((d.file(FILE), d.kept().await), (None, kept(&[(GAME, "one")])));
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "two").await;
    assert!(d.job().await.ok);
    assert_eq!(d.file(FILE).as_deref(), Some("two"), "the next save is written");
    d.store().delete("sram", GAME, Expect::Any).await.unwrap().unwrap();
    d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;
    assert_eq!((d.file(FILE).as_deref(), d.kept().await), (Some("two"), kept(&[])));
}

/// A disk that isn't mounted looks like an empty folder.
#[tokio::test]
async fn an_emptied_folder_is_said_and_starts_again_once_unset() {
    let mut d = Device::with("one").await;
    fs::remove_file(d.at(FILE)).unwrap();
    fs::remove_file(d.at(MARKER)).unwrap();
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "two").await;
    let done = d.job().await;
    assert!(!done.ok && done.message.contains("empty now"), "{done:?}");
    assert!(!d.at(FILE).exists() && !d.at(MARKER).exists(), "nothing written");

    let folder = d.set.remove(FOLDER).unwrap();
    assert!(d.job().await.ok);
    d.set.insert(FOLDER.into(), folder);
    assert!(d.job().await.message.contains("waiting for a game"), "no one's again");
    d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;
    assert_eq!(d.file(FILE).as_deref(), Some("two"));
}

#[tokio::test]
async fn the_folder_is_the_first_users_alone() {
    let d = Device::with("one").await;
    d.opened_by("bo", GAME, "Orbit", "Orbit (World).gb").await;
    assert!(d.host.store_of("bo").list_all::<Value>("sram", "", None).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_file_is_named_as_the_settings_say_and_one_games_only() {
    let mut d = Device::with("one").await;
    d.browser_saves("games:g2", "Orbit", "Orbit (World).nes", "other").await;
    let done = d.job().await;
    assert!(!done.ok && done.message.contains("another game's save"), "{done:?}");
    assert_eq!(d.file(FILE).as_deref(), Some("one"));

    d.set.insert(NAME.into(), json!("{title}/{id}.sav"));
    assert!(d.job().await.ok);
    assert_eq!(d.file("Orbit/g1.sav").as_deref(), Some("one"));
    assert_eq!(d.file("Orbit/g2.sav").as_deref(), Some("other"));

    for (name, title) in [("../{id}", "Orbit"), ("{title}.srm", "..")] {
        d.set.insert(NAME.into(), json!(name));
        d.browser_saves("games:g3", title, "x.gb", "bad").await;
        let done = d.job().await;
        assert!(!done.ok, "{name} {title}: {done:?}");
    }
    assert!(!d.dir.path().parent().unwrap().join("g3").exists());
}

/// Folders already in use have one for each system, as the games do.
const IN_FOLDER: &str = "Pocket Games/Orbit (World).srm";

fn in_folder() -> Game {
    let (title, file) = (Some("Orbit".into()), Some("Orbit (World).gb".into()));
    Game { key: GAME.into(), title, file, folder: Some("Pocket Games".into()) }
}

/// A folder another program's saves and states are in, laid out by the
/// games' own folders.
async fn in_use() -> Device {
    let mut d = Device::new().await;
    d.set.insert(NAME.into(), json!("{folder}/{file}.srm"));
    fs::create_dir(d.at("Pocket Games")).unwrap();
    fs::write(d.at(IN_FOLDER), "theirs").unwrap();
    d
}

#[tokio::test]
async fn a_save_is_in_the_folder_named_as_its_games_is() {
    let d = in_use().await;
    let others = ["Pocket Games/Orbit (World).state", "Pocket Games/Orbit (World).state1", "Pocket Games/Another.srm"];
    others.iter().for_each(|name| fs::write(d.at(name), name).unwrap());
    d.opened("ada", &in_folder()).await;
    assert_eq!(d.kept().await, kept(&[(GAME, "theirs")]), "read before the game's first save is written");

    let doc = json!({ "data": base64("two"), "title": "Orbit", "file": "Orbit (World).gb", "folder": "Pocket Games" });
    d.store().put("sram", GAME, &doc, Expect::Any).await.unwrap().unwrap();
    let done = d.job().await;
    assert!(done.ok, "{done:?}");
    assert_eq!(d.file(IN_FOLDER).as_deref(), Some("two"));
    assert_eq!(fs::read(d.at(RECYCLED).join(IN_FOLDER)).unwrap(), b"theirs", "what it replaced");
    others.iter().for_each(|name| assert_eq!(d.file(name).as_deref(), Some(*name), "left alone"));
}

#[tokio::test]
async fn a_save_kept_before_the_folder_was_set_never_takes_the_place_of_the_one_there() {
    let d = in_use().await;
    let doc = json!({ "data": base64("ours"), "file": "Orbit (World).gb", "folder": "Pocket Games" });
    d.store().put("sram", GAME, &doc, Expect::Any).await.unwrap().unwrap();
    d.opened("ada", &in_folder()).await;
    assert_eq!(d.kept().await, kept(&[(GAME, "ours"), ("copy", "theirs")]));
    assert_eq!(d.file(IN_FOLDER).as_deref(), Some("theirs"), "till the user chooses");
}

#[tokio::test]
async fn a_game_whose_folder_isnt_known_has_no_file_and_it_says_so() {
    let mut d = Device::with("one").await;
    d.set.insert(NAME.into(), json!("{folder}/{file}.srm"));
    let done = d.job().await;
    assert!(!done.ok && done.message.contains("folder isn't known"), "{done:?}");
    for bad in ["..", "."] {
        d.opened("ada", &Game { folder: Some(bad.into()), ..in_folder() }).await;
    }
    assert!(!d.dir.path().parent().unwrap().join(FILE).exists());
}

/// A share that's gone for a while: its folder isn't there at all.
#[tokio::test]
async fn while_the_folder_cant_be_reached_nothing_is_lost_and_it_says_so() {
    let mut d = Device::new().await;
    let share = d.at("share");
    fs::create_dir(&share).unwrap();
    d.set.insert(FOLDER.into(), json!(share));
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "one").await;
    d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;

    fs::rename(&share, d.at("away")).unwrap();
    fs::write(d.at("away").join(FILE), "program").unwrap();
    d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "browser").await;
    let done = d.job().await;
    assert!(!done.ok && done.message.contains("can't be reached"), "{done:?}");
    assert!(!share.exists(), "none is made in its place");
    assert_eq!(d.kept().await, kept(&[(GAME, "browser")]));

    fs::rename(d.at("away"), &share).unwrap();
    assert!(!d.job().await.ok);
    assert_eq!(d.kept().await, kept(&[(GAME, "browser"), ("copy", "program")]), "both, to choose from");
}

/// A share whose machine went away: a touch of it neither ends nor fails,
/// for as long as it's gone.
#[tokio::test]
async fn while_the_folder_doesnt_answer_a_game_opens_and_saves_and_its_file_is_written_after() {
    let d = Device::with("one").await;
    let hung = palantarr_sdk::testing::Hung::at(d.dir.path()).await;

    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "two").await;
    d.opened_by("ada", GAME, "Orbit", "Orbit (World).gb").await;
    assert_eq!(d.kept().await, kept(&[(GAME, "two")]));
    let done = d.job().await;
    assert!(!done.ok && done.message.contains("isn't answering"), "{done:?}");

    hung.back().await;
    let done = d.job().await;
    assert!(done.ok, "{done:?}");
    assert_eq!(d.file(FILE).as_deref(), Some("two"));
}

/// The folder stopped answering as a save was put there, which it was in
/// the end: no other program's.
#[tokio::test]
async fn a_save_put_there_by_a_pass_that_never_heard_is_no_change_of_the_files() {
    let d = Device::with("one").await;
    let filed = d.host.store().list_all::<Value>("filed", "", None).await.unwrap().remove(0);
    let mut value = filed.value;
    value["placing"] = json!(sha256("two"));
    d.host.store().put("filed", &filed.key, &value, Expect::Any).await.unwrap().unwrap();
    fs::write(d.at(FILE), "two").unwrap();
    d.browser_saves(GAME, "Orbit", "Orbit (World).gb", "three").await;
    let done = d.job().await;
    assert!(done.ok, "{done:?}");
    assert_eq!((d.file(FILE).as_deref(), d.kept().await), (Some("three"), kept(&[(GAME, "three")])));
}

#[tokio::test]
async fn a_file_too_large_for_a_save_is_said_and_left() {
    let d = Device::with("one").await;
    fs::write(d.at(FILE), vec![b'x'; 600 * 1024]).unwrap();
    let done = d.job().await;
    assert!(!done.ok && done.message.contains("512 KiB"), "{done:?}");
    assert_eq!(d.kept().await, kept(&[(GAME, "one")]));
}
