//! Files kept for a user beside the store: whole and as their digest says
//! or not there, within what one may keep, gone only once nothing names
//! them, and in a backup.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use chrono::{TimeDelta, Utc};
use palantarr_sdk::{UserFile, UserFileState, testing::TempDir};
use palantarr_store::{
    FILES_DIR, Store, StoreError,
    plugin_data::Scope,
    user_files::{FileLimits, Kept, Refused, digest_of},
};
use serde_json::json;

const ADA: Scope = Scope { plugin: "sync", owner: "ada" };
const BO: Scope = Scope { plugin: "sync", owner: "bo" };

fn named(bytes: &[u8]) -> UserFile {
    UserFile { sha256: digest_of(bytes), size: bytes.len() as u64 }
}

/// Sends `bytes` in parts of `part`, from wherever the store has got to.
async fn keep(store: &Store, s: Scope<'_>, bytes: &[u8], part: usize) -> Kept {
    let file = named(bytes);
    let mut state = store.user_file_state(s, &file).await.unwrap();
    while !state.held {
        let from = usize::try_from(state.got).unwrap();
        let to = bytes.len().min(from + part);
        match store.add_to_user_file(s, &file, state.got, bytes[from..to].to_vec()).await.unwrap() {
            Ok(next) => state = next,
            Err(refused) => return Err(refused),
        }
    }
    Ok(state)
}

async fn read(store: &Store, s: Scope<'_>, bytes: &[u8]) -> Option<Vec<u8>> {
    store.user_file_part(s, &digest_of(bytes), 0, u64::MAX).await.unwrap()
}

async fn name(store: &Store, s: Scope<'_>, key: &str, bytes: &[u8]) {
    let doc = json!({ "path": key, "file": named(bytes) });
    store.put_doc(s, "files", key, &doc, None).await.unwrap().unwrap();
}

/// The files of bytes under `dir`, whoever's.
fn on_disk(dir: &Path) -> usize {
    let under = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    under(&dir.join(FILES_DIR)).iter().map(|d| under(d).len()).sum()
}

#[tokio::test]
async fn a_file_over_a_documents_limit_is_kept() {
    let dir = TempDir::new("files-large");
    let store = Store::open(dir.path()).await.unwrap();
    let bytes: Vec<u8> = (0..3_000_001u32).map(|n| (n % 251) as u8).collect();
    assert!(bytes.len() > palantarr_sdk::DOC_MAX_BYTES);
    let whole = UserFileState { held: true, got: bytes.len() as u64 };
    assert_eq!(keep(&store, ADA, &bytes, 1 << 20).await, Ok(whole));
    assert_eq!(read(&store, ADA, &bytes).await.unwrap(), bytes);
    let part = store.user_file_part(ADA, &digest_of(&bytes), 2_999_999, 10).await.unwrap();
    assert_eq!(part.unwrap(), bytes[2_999_999..], "short at its end");
    // Another user's, or another plugin's, it isn't.
    assert_eq!(read(&store, BO, &bytes).await, None);
    assert_eq!(read(&store, Scope { plugin: "other", ..ADA }, &bytes).await, None);
    assert_eq!(store.user_file_state(BO, &named(&bytes)).await.unwrap(), UserFileState::default());
    // Kept by another too, the bytes are there once.
    assert!(keep(&store, BO, &bytes, 1 << 21).await.is_ok());
    assert_eq!(on_disk(dir.path()), 1);
    store.close().await;
    let again = Store::open(dir.path()).await.unwrap();
    assert_eq!(read(&again, ADA, &bytes).await.unwrap(), bytes);
}

#[tokio::test]
async fn bytes_not_matching_their_digest_are_refused() {
    let store = Store::in_memory().await.unwrap();
    let file = named(b"a save");
    let add = async |file: &UserFile, at, bytes: &[u8]| store.add_to_user_file(ADA, file, at, bytes.to_vec()).await;
    assert_eq!(add(&file, 0, b"a sale").await.unwrap(), Err(Refused::Differs));
    assert_eq!(store.user_file_state(ADA, &file).await.unwrap(), UserFileState::default(), "none of it is left");
    assert_eq!(add(&file, 0, b"a save and more").await.unwrap(), Err(Refused::Differs), "past its size");
    assert!(add(&file, 0, b"a save").await.unwrap().unwrap().held);
    let wrong_size = UserFile { size: 5, ..file.clone() };
    assert_eq!(add(&wrong_size, 0, b"a sav").await.unwrap(), Err(Refused::Differs));
    for sha256 in ["", "../../../etc/passwd", &file.sha256.to_uppercase()] {
        let bad = UserFile { sha256: sha256.to_owned(), size: 6 };
        assert_eq!(add(&bad, 0, b"a save").await.unwrap(), Err(Refused::NotADigest), "{sha256}");
    }
    assert!(keep(&store, ADA, b"", 1).await.is_ok(), "an empty file is one");
    assert_eq!(read(&store, ADA, b"").await.unwrap(), b"");
}

/// A part sent twice, or out of its place, is answered with where to go on.
#[tokio::test]
async fn a_file_goes_on_where_it_stopped() {
    let dir = TempDir::new("files-stopped");
    let store = Store::open(dir.path()).await.unwrap();
    let file = named(b"0123456789");
    let got = |got| Ok(UserFileState { held: false, got });
    assert_eq!(store.add_to_user_file(ADA, &file, 0, b"0123".to_vec()).await.unwrap(), got(4));
    assert_eq!(store.add_to_user_file(ADA, &file, 0, b"0123".to_vec()).await.unwrap(), got(4), "again");
    assert_eq!(store.add_to_user_file(ADA, &file, 8, b"89".to_vec()).await.unwrap(), got(4), "too far on");
    store.close().await;
    let store = Store::open(dir.path()).await.unwrap();
    assert_eq!(store.user_file_state(ADA, &file).await.unwrap(), got(4).unwrap(), "over a restart");
    assert!(store.add_to_user_file(ADA, &file, 4, b"456789".to_vec()).await.unwrap().unwrap().held);
    assert_eq!(read(&store, ADA, b"0123456789").await.unwrap(), b"0123456789");
}

#[tokio::test]
async fn what_one_may_keep_has_a_limit_and_what_nothing_names_makes_room() {
    let limits = FileLimits { file: 10_000, user: 25_000, ..FileLimits::default() };
    let store = Store::in_memory().await.unwrap().limiting_files(limits);
    assert_eq!(keep(&store, ADA, &[0; 10_001], 4096).await, Err(Refused::TooLarge));
    for n in 1..=2u8 {
        assert!(keep(&store, ADA, &[n; 10_000], 4096).await.is_ok());
        name(&store, ADA, &format!("{n}"), &[n; 10_000]).await;
    }
    assert_eq!(keep(&store, ADA, &[3; 10_000], 4096).await, Err(Refused::NoRoom));
    assert!(keep(&store, BO, &[3; 10_000], 4096).await.is_ok(), "another's room is their own");
    // Written over, the first file is named by nothing: but only just.
    name(&store, ADA, "1", &[2; 10_000]).await;
    assert_eq!(keep(&store, ADA, &[3; 10_000], 4096).await, Err(Refused::NoRoom));
    let store = store.limiting_files(FileLimits { spared: TimeDelta::zero(), ..limits });
    assert!(keep(&store, ADA, &[3; 10_000], 4096).await.is_ok(), "it made room");
    assert_eq!(read(&store, ADA, &[1; 10_000]).await, None);
    assert_eq!(read(&store, ADA, &[2; 10_000]).await.unwrap(), [2; 10_000], "never one a document names");
}

/// Every way a user's bytes come, under ids nobody knows and never finished:
/// what's kept of theirs is within their limit.
#[tokio::test]
async fn what_a_user_sends_stays_within_their_limit_however_its_sent() {
    let dir = TempDir::new("files-sent");
    let limits = FileLimits { file: 1000, user: 4000, ..FileLimits::default() };
    let store = Store::open(dir.path()).await.unwrap().limiting_files(limits);
    let plugins: Vec<String> = (0..40).map(|n| format!("made-up-{n}")).collect();
    let mut refused = 0;
    for (n, plugin) in plugins.iter().enumerate() {
        let s = Scope { plugin, ..ADA };
        let file = named(&[u8::try_from(n).unwrap(); 1000]);
        refused += usize::from(store.add_to_user_file(s, &file, 0, vec![0; 900]).await.unwrap().is_err());
    }
    assert!(refused > 0, "begun files count");
    let sizes = |d: &Path| std::fs::read_dir(d).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum::<u64>();
    let begun = sizes(&dir.path().join(FILES_DIR).join("parts"));
    assert!(begun <= limits.user, "{begun}");
    let mut kept = 0;
    for plugin in &plugins {
        let s = Scope { plugin, ..ADA };
        match store.put_doc(s, "notes", "one", &json!("x".repeat(200)), None).await {
            Ok(written) => kept += 200 * usize::from(written.is_ok()),
            Err(e) => assert!(matches!(e, StoreError::NoRoom(Refused::NoRoom)), "{e}"),
        }
    }
    assert!(kept > 0 && kept as u64 + begun <= limits.user, "{kept} and {begun}");
    let ids = |n: usize| std::collections::BTreeMap::from([("made".to_owned(), n.to_string())]);
    let mut tagged = 0;
    while store.put_user_tag("ada", "thing", &ids(tagged), "mine").await.is_ok() {
        tagged += 1;
        assert!(tagged < 40, "tags count");
    }
    assert!(store.put_doc(Scope { owner: "bo", ..ADA }, "notes", "one", &json!(1), None).await.is_ok(), "another's");
    assert!(store.put_doc(Scope { owner: "", ..ADA }, "notes", "one", &json!("x".repeat(5000)), None).await.is_ok());
}

/// What's written over or gone makes room, to the byte.
#[tokio::test]
async fn a_documents_room_is_given_back() {
    let limits = FileLimits { file: 100, user: 2000, ..FileLimits::default() };
    let store = Store::in_memory().await.unwrap().limiting_files(limits);
    let put = async |key: &str, long: usize| store.put_doc(ADA, "notes", key, &json!("é".repeat(long)), None).await;
    for _ in 0..50 {
        assert!(put("one", 800).await.is_ok(), "over itself");
        assert!(put("two", 300).await.is_err());
        assert!(put("one", 100).await.is_ok(), "smaller");
        assert!(put("two", 300).await.is_ok());
        assert!(store.delete_doc(ADA, "notes", "two", None).await.unwrap().unwrap());
    }
}

#[tokio::test]
async fn nothing_of_a_users_is_kept_past_the_disks_reserve() {
    let dir = TempDir::new("files-reserve");
    let store = Store::open(dir.path()).await.unwrap();
    assert!(keep(&store, ADA, b"a save", 6).await.is_ok() && store.disk_leaves(1));
    let store = store.limiting_files(FileLimits { reserve: u64::MAX, ..FileLimits::default() });
    assert!(!store.disk_leaves(1));
    assert_eq!(keep(&store, ADA, b"another", 6).await, Err(Refused::DiskFull));
    let put = |owner| store.put_doc(Scope { plugin: "sync", owner }, "notes", "one", &serde_json::Value::Null, None);
    assert!(matches!(put("ada").await, Err(StoreError::NoRoom(Refused::DiskFull))));
    assert!(put("").await.is_ok(), "a plugin's own goes on");
    assert_eq!(read(&store, ADA, b"a save").await.unwrap(), b"a save");
    assert!(store.delete_doc(ADA, "notes", "none", None).await.is_ok(), "what makes room is never refused");
    let none = store.limiting_files(FileLimits { reserve: 0, ..FileLimits::default() });
    assert!(keep(&none, ADA, b"another", 6).await.is_ok(), "none is kept free");
}

#[tokio::test]
async fn a_users_settings_have_a_limit() {
    let store = Store::in_memory().await.unwrap();
    let patch = |key: String| serde_json::Map::from_iter([(key, json!("x".repeat(100_000)))]);
    let mut kept = 0;
    let refused = loop {
        match store.patch_settings("ada", &patch(format!("k{kept}"))).await {
            Ok(_) => kept += 1,
            Err(e) => break e,
        }
        assert!(kept < 20);
    };
    assert!(matches!(refused, StoreError::NoRoom(Refused::NoRoom)) && kept == 5, "{kept}");
    assert_eq!(store.settings("ada").await.unwrap().len(), kept);
}

#[tokio::test]
async fn a_file_goes_once_nothing_has_named_it_for_long() {
    let dir = TempDir::new("files-tidy");
    let store = Store::open(dir.path()).await.unwrap();
    for bytes in [&b"named"[..], b"not named", b"a copy"] {
        assert!(keep(&store, ADA, bytes, 64).await.is_ok());
    }
    assert!(keep(&store, BO, b"not named", 64).await.is_ok());
    name(&store, ADA, "a", b"named").await;
    name(&store, ADA, "a#conflict-20261227T100000.000Z", b"a copy").await;
    name(&store, BO, "b", b"not named").await;
    // Kept as it came, and not JSON.
    store.put_text(ADA, "files", "odd", "{\"file\"", Utc::now(), None).await.unwrap().unwrap();
    // Begun, and never finished.
    let _ = store.add_to_user_file(ADA, &named(b"begun"), 0, b"be".to_vec()).await.unwrap();
    store.tidy_user_files(Utc::now() + TimeDelta::days(20)).await.unwrap();
    assert!(read(&store, ADA, b"not named").await.is_some());
    store.tidy_user_files(Utc::now() + TimeDelta::days(40)).await.unwrap();
    assert_eq!(read(&store, ADA, b"not named").await, None);
    assert_eq!(read(&store, BO, b"not named").await.unwrap(), b"not named", "bo's is still named");
    assert_eq!(read(&store, ADA, b"named").await.unwrap(), b"named");
    assert_eq!(read(&store, ADA, b"a copy").await.unwrap(), b"a copy");
    assert_eq!(on_disk(dir.path()), 3, "and nothing begun is left");
}

/// Bytes lost from the disk are said not to be there, and taken again.
#[tokio::test]
async fn a_file_whose_bytes_are_gone_is_sent_again() {
    let dir = TempDir::new("files-gone");
    let store = Store::open(dir.path()).await.unwrap();
    assert!(keep(&store, ADA, b"a save", 64).await.is_ok());
    std::fs::remove_dir_all(dir.path().join(FILES_DIR)).unwrap();
    assert_eq!(read(&store, ADA, b"a save").await, None);
    assert!(!store.user_file_state(ADA, &named(b"a save")).await.unwrap().held);
    assert!(keep(&store, ADA, b"a save", 64).await.is_ok());
    assert_eq!(read(&store, ADA, b"a save").await.unwrap(), b"a save");
}

#[tokio::test]
async fn a_backup_holds_users_files() {
    let (live, out, other) = (TempDir::new("files-live"), TempDir::new("files-out"), TempDir::new("files-other"));
    let store = Store::open(live.path()).await.unwrap();
    let large: Vec<u8> = (0..2_500_000u32).map(|n| (n % 241) as u8).collect();
    for (s, key, bytes) in [(ADA, "one", &large[..]), (ADA, "two", b""), (BO, "one", &large)] {
        assert!(keep(&store, s, bytes, 1 << 20).await.is_ok());
        name(&store, s, key, bytes).await;
    }
    assert!(keep(&store, ADA, b"named by nothing", 64).await.is_ok());
    let backup = out.path().join("b.db");
    assert_eq!(store.backup_to(&backup).await.unwrap(), 0, "each could be read");
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 1, "one file, as before");

    // Restored where there's nothing, twice over: an open cut short begins again.
    Store::stage_restore(other.path(), &backup).unwrap();
    for _ in 0..2 {
        let restored = Store::open(other.path()).await.unwrap();
        assert_eq!(read(&restored, ADA, &large).await.unwrap(), large);
        assert_eq!(read(&restored, BO, &large).await.unwrap(), large);
        assert_eq!(read(&restored, ADA, b"").await.unwrap(), b"");
        restored.close().await;
    }
    let size = std::fs::metadata(other.path().join(palantarr_store::DB_FILE)).unwrap().len();
    assert!(size < 1_000_000, "the bytes aren't left in the database: {size}");

    // One whose bytes are gone, or aren't what they were, is said.
    let at = walk(&live.path().join(FILES_DIR)).into_iter().find(|p| p.metadata().unwrap().len() > 100).unwrap();
    std::fs::write(at, b"rotten").unwrap();
    assert_eq!(store.backup_to(&out.path().join("c.db")).await.unwrap(), 1);
    Store::check(live.path()).await.unwrap();
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    entries.flat_map(|p| if p.is_dir() { walk(&p) } else { vec![p] }).collect()
}
