//! A server followed that isn't the one it was: put back from an older
//! backup, begun again, or short of its last writes. A device that was
//! ahead of it gives it back what it lost, takes what's new there, and
//! never has an older copy put over a newer one of its own.

#![allow(clippy::unwrap_used)]

mod common;

use common::{Fixed, LOGIN_SECRET, Server};
use palantarr_sdk::{
    CONFLICT_INFIX, Manifest, OnConflict, UserCollection, UserFile,
    testing::{Moving, TempDir},
};
use palantarr_server::{
    api::AppState,
    follow::{self, Follow, PassReport},
    registry::Registry,
};
use palantarr_store::{DB_FILE, Store, plugin_data::Scope, user_files::digest_of};
use serde_json::{Value, json};

const USER: &str = "default";
const FILES: &str = "files";
const NOTES: &str = "notes";
const HERE: Scope = Scope { plugin: "sync", owner: USER };

fn plugin() -> Fixed {
    let notes = UserCollection { on_conflict: OnConflict::NewestWins, ..UserCollection::new(NOTES) };
    let files = UserCollection::new(FILES).with_files();
    Fixed(Manifest { user_collections: vec![files, notes], ..Manifest::new("sync", "Sync", "1") })
}

async fn serving(state: &AppState) -> Server {
    let server = Server::serve(state.clone()).await;
    assert!(server.register(plugin(), None).await.status().is_success());
    server
}

/// A server at one address, whatever store it has.
struct There {
    at: Moving,
    dirs: Vec<TempDir>,
    store: Store,
}

impl There {
    async fn start() -> There {
        let dir = TempDir::new("restored");
        let store = Store::open(dir.path()).await.unwrap();
        let mut there = There { at: Moving::start().await, dirs: vec![dir], store };
        there.serve().await;
        there
    }

    async fn serve(&mut self) {
        let state = AppState::new(Registry::new(), self.store.clone(), None, false).with_login_secret(LOGIN_SECRET);
        self.at.to(&serving(&state).await.ui);
    }

    async fn backup(&self) -> TempDir {
        let dir = TempDir::new("restored-backup");
        assert_eq!(self.store.backup_to(&dir.path().join("backup.db")).await.unwrap(), 0);
        dir
    }

    /// Starts on `backup`, restored as the command does it, or the file
    /// put in place by hand.
    async fn restore(&mut self, backup: &TempDir, by_hand: bool) {
        let (dir, from) = (TempDir::new("restored"), backup.path().join("backup.db"));
        match by_hand {
            true => drop(std::fs::copy(from, dir.path().join(DB_FILE)).unwrap()),
            false => Store::stage_restore(dir.path(), &from).unwrap(),
        }
        self.store = Store::open(dir.path()).await.unwrap();
        self.dirs.push(dir);
        self.serve().await;
    }

    /// Starts again on the data it has.
    async fn restart(&mut self) {
        self.store = Store::open(self.dirs.last().unwrap().path()).await.unwrap();
        self.serve().await;
    }

    async fn device(&self) -> AppState {
        let store = Store::in_memory().await.unwrap();
        let state = AppState::new(Registry::new(), store, None, false)
            .with_login_secret(LOGIN_SECRET)
            .following(Follow::new(self.at.url(), USER));
        serving(&state).await;
        state
    }
}

/// Keeps `text` as a file, and the document at `key` naming it.
async fn save(store: &Store, key: &str, text: &str) {
    let file = UserFile { sha256: digest_of(text.as_bytes()), size: text.len() as u64 };
    if !store.user_file_state(HERE, &file).await.unwrap().held {
        assert!(store.add_to_user_file(HERE, &file, 0, text.into()).await.unwrap().unwrap().held);
    }
    store.put_doc(HERE, FILES, key, &json!({ "file": file }), None).await.unwrap().unwrap();
}

/// The files the documents in `store` name, by key; a copy kept beside
/// one, by its key and `+`.
async fn saved(store: &Store) -> Vec<(String, String)> {
    let mut all = vec![];
    for d in store.docs(HERE, FILES, "", None, 500).await.unwrap() {
        let file = UserFile::named_in(d.value.get()).unwrap();
        let bytes = store.user_file_part(HERE, &file.sha256, 0, u64::MAX).await.unwrap().expect("its bytes are there");
        let key = d.key.split_once(CONFLICT_INFIX).map_or(d.key.clone(), |(key, _)| format!("{key}+"));
        all.push((key, String::from_utf8(bytes).unwrap()));
    }
    all
}

async fn note(store: &Store, key: &str, value: Value) {
    store.put_doc(HERE, NOTES, key, &value, None).await.unwrap().unwrap();
}

async fn noted(store: &Store, key: &str) -> Option<Value> {
    store.doc(HERE, NOTES, key).await.unwrap().map(|d| d.value)
}

/// A device's turn. One that meets the connection the server's restart cut
/// gets no answer, and takes its next, as a device does.
async fn pass(device: &AppState) -> PassReport {
    let mut report = follow::pass(device).await;
    if report.error.as_ref().is_some_and(|e| e.ends_with("unreachable: error sending request")) {
        report = follow::pass(device).await;
    }
    assert_eq!(report.error, None, "{report:?}");
    report
}

fn all(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

/// What stops travelling, unsaid, when a device goes on from where it was.
#[tokio::test]
async fn a_save_on_a_restored_server_reaches_a_device_that_was_ahead() {
    for by_hand in [false, true] {
        let mut there = There::start().await;
        let (one, two) = (there.device().await, there.device().await);
        save(&one.store, "a", "a1").await;
        pass(&one).await;
        let backup = there.backup().await;
        for n in 0..5 {
            save(&one.store, "b", &format!("b{n}")).await;
            pass(&one).await;
        }
        pass(&two).await;
        there.restore(&backup, by_hand).await;
        // Two is only behind by what one saves now.
        save(&one.store, "a", "a2").await;
        for device in [&one, &two, &one] {
            pass(device).await;
        }
        let now = all(&[("a", "a2"), ("b", "b4")]);
        assert_eq!(saved(&there.store).await, now, "by hand: {by_hand}");
        assert_eq!(saved(&two.store).await, now, "by hand: {by_hand}");
        for device in [&one, &two] {
            assert_eq!(pass(device).await, PassReport::default(), "in step, and quiet");
        }
    }
}

#[tokio::test]
async fn a_restored_server_is_given_back_what_it_lost() {
    let mut there = There::start().await;
    let one = there.device().await;
    save(&one.store, "a", "a1").await;
    note(&one.store, "n", json!("older")).await;
    pass(&one).await;
    let backup = there.backup().await;
    save(&one.store, "a", "a2").await;
    save(&one.store, "new", "new1").await;
    note(&one.store, "n", json!("newer")).await;
    // Pulled again, so there's nothing left to say of any of it.
    pass(&one).await;
    pass(&one).await;
    there.restore(&backup, false).await;
    assert_eq!(saved(&there.store).await, all(&[("a", "a1")]));
    let report = pass(&one).await;
    assert_eq!(report.conflicts, 0, "the server's is only older: {report:?}");
    let now = all(&[("a", "a2"), ("new", "new1")]);
    assert_eq!(saved(&one.store).await, now, "nothing older put over it");
    assert_eq!(saved(&there.store).await, now);
    assert_eq!(noted(&one.store, "n").await, Some(json!("newer")));
    assert_eq!(noted(&there.store, "n").await, Some(json!("newer")));
    assert_eq!(pass(&one).await, PassReport::default());
}

/// Sent, and lost there before this device next looked: where it had
/// pulled to is still in the backup.
#[tokio::test]
async fn a_save_sent_just_before_the_server_was_put_back_is_sent_again() {
    let mut there = There::start().await;
    let one = there.device().await;
    save(&one.store, "a", "a1").await;
    pass(&one).await;
    pass(&one).await;
    let backup = there.backup().await;
    save(&one.store, "a", "a2").await;
    pass(&one).await;
    there.restore(&backup, true).await;
    pass(&one).await;
    assert_eq!(saved(&there.store).await, all(&[("a", "a2")]));
    assert_eq!(saved(&one.store).await, all(&[("a", "a2")]));
}

/// Another device saved to the restored server first, up to the very
/// version this one last knew: the same number, and not the same file.
#[tokio::test]
async fn a_version_seen_before_the_restore_isnt_taken_for_the_one_after() {
    let mut there = There::start().await;
    let one = there.device().await;
    save(&one.store, "a", "a1").await;
    pass(&one).await;
    let backup = there.backup().await;
    save(&one.store, "a", "a2").await;
    pass(&one).await;
    pass(&one).await;
    there.restore(&backup, false).await;
    save(&there.store, "a", "theirs").await;
    pass(&one).await;
    let both = all(&[("a", "theirs"), ("a+", "a2")]);
    assert_eq!(saved(&one.store).await, both, "neither is lost");
    assert_eq!(saved(&there.store).await, both);
}

#[tokio::test]
async fn a_server_begun_again_is_filled_from_the_device() {
    let mut there = There::start().await;
    let one = there.device().await;
    save(&one.store, "a", "a1").await;
    note(&one.store, "n", json!("kept")).await;
    pass(&one).await;
    let empty = TempDir::new("restored");
    there.store = Store::open(empty.path()).await.unwrap();
    there.dirs.push(empty);
    there.serve().await;
    pass(&one).await;
    assert_eq!(saved(&there.store).await, all(&[("a", "a1")]));
    assert_eq!(noted(&there.store, "n").await, Some(json!("kept")));
}

#[tokio::test]
async fn a_server_only_started_again_is_gone_on_with() {
    let mut there = There::start().await;
    let (one, two) = (there.device().await, there.device().await);
    save(&one.store, "a", "a1").await;
    pass(&one).await;
    pass(&two).await;
    for n in 0..3 {
        there.restart().await;
        assert_eq!(pass(&two).await, PassReport::default(), "restart {n}");
    }
    save(&two.store, "a", "a2").await;
    pass(&two).await;
    there.restart().await;
    for device in [&two, &one] {
        assert_eq!(pass(device).await.conflicts, 0);
    }
    assert_eq!(saved(&one.store).await, all(&[("a", "a2")]));
}

/// The reading again is itself cut short, at each poll of it.
#[tokio::test]
async fn reading_it_all_again_can_be_cut_short_anywhere() {
    let mut there = There::start().await;
    let one = there.device().await;
    save(&one.store, "a", "a1").await;
    save(&one.store, "c", "c1").await;
    pass(&one).await;
    let backup = there.backup().await;
    save(&one.store, "a", "a2").await;
    save(&one.store, "b", "b1").await;
    pass(&one).await;
    pass(&one).await;
    let now = all(&[("a", "a2"), ("b", "b1"), ("c", "c1")]);
    for polls in 0..60 {
        there.restore(&backup, false).await;
        palantarr_sdk::testing::cut(follow::pass(&one), polls).await;
        pass(&one).await;
        // What a cut call did there is only seen by the next pull.
        pass(&one).await;
        assert_eq!(saved(&one.store).await, now, "cut after {polls} polls");
        assert_eq!(saved(&there.store).await, now, "cut after {polls} polls");
    }
}
