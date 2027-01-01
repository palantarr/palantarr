//! Backing up a live store, restoring one, and checking a new build
//! against the data before switching to it.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_sdk::testing::TempDir;
use palantarr_store::{DB_FILE, RESTORE_FILE, Store};
use serde_json::json;

fn dir(name: &str) -> TempDir {
    TempDir::new(&format!("backup-{name}"))
}

async fn with_setting(dir: &std::path::Path, theme: &str) -> Store {
    let store = Store::open(dir).await.unwrap();
    let settings = json!({ "theme": theme }).as_object().unwrap().clone();
    store.put_settings("ada", &settings).await.unwrap();
    store
}

#[tokio::test]
async fn a_backup_of_a_live_store_opens_as_it_was() {
    let live_dir = dir("live");
    let live = live_dir.path();
    let store = with_setting(live, "dark").await;
    let out_dir = dir("out");
    let out = out_dir.path().join("palantarr.db");

    store.backup_to(&out).await.unwrap();
    // The live store carries on.
    store.put_settings("ada", json!({ "theme": "light" }).as_object().unwrap()).await.unwrap();

    let copy_dir = dir("copy");
    let copy = copy_dir.path();
    std::fs::copy(&out, copy.join(DB_FILE)).unwrap();
    let restored = Store::open(copy).await.unwrap();
    assert_eq!(restored.settings("ada").await.unwrap()["theme"], "dark");
    assert!(store.backup_to(&out).await.is_err(), "never overwrites a backup");
}

/// The files in `dir` but the database and SQLite's own beside it.
fn beside_the_database(dir: &std::path::Path) -> Vec<String> {
    let sqlite = [DB_FILE.to_owned(), format!("{DB_FILE}-wal"), format!("{DB_FILE}-shm")];
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !sqlite.contains(n))
        .collect()
}

#[tokio::test]
async fn a_staged_restore_is_applied_when_the_store_next_opens() {
    let live_dir = dir("staged");
    let live = live_dir.path();
    let store = with_setting(live, "dark").await;
    let backup_dir = dir("staged-out");
    let backup = backup_dir.path().join("b.db");
    store.backup_to(&backup).await.unwrap();
    store.put_settings("ada", json!({ "theme": "light" }).as_object().unwrap()).await.unwrap();

    Store::stage_restore(live, &backup).unwrap();
    assert!(live.join(RESTORE_FILE).exists());
    // While the server runs, nothing changes.
    assert_eq!(store.settings("ada").await.unwrap()["theme"], "light");
    store.close().await;

    let reopened = Store::open(live).await.unwrap();
    assert_eq!(reopened.settings("ada").await.unwrap()["theme"], "dark");
    assert!(!live.join(RESTORE_FILE).exists(), "applied once");
}

#[tokio::test]
async fn staging_refuses_what_isnt_a_database() {
    let live_dir = dir("bad");
    let live = live_dir.path();
    let junk = live.join("junk.db");
    std::fs::write(&junk, b"not sqlite").unwrap();
    assert!(Store::stage_restore(live, &junk).is_err());
    assert!(!live.join(RESTORE_FILE).exists());
}

/// `restore -`: a backup read from a pipe goes straight into the staged
/// file, never a scratch copy first, so it needs its own size free once.
#[tokio::test]
async fn a_restore_from_a_stream_stages_it_with_no_copy_beside() {
    let live_dir = dir("stream");
    let live = live_dir.path();
    let store = with_setting(live, "dark").await;
    let backup_dir = dir("stream-out");
    let backup = backup_dir.path().join("b.db");
    store.backup_to(&backup).await.unwrap();
    store.close().await;

    let bytes = std::fs::read(&backup).unwrap();
    Store::stage_restore_from(live, &mut bytes.as_slice()).unwrap();
    assert_eq!(std::fs::read(live.join(RESTORE_FILE)).unwrap(), bytes);
    let left = beside_the_database(live);
    assert_eq!(left, [RESTORE_FILE], "nothing but the staged file");

    // What isn't a database is refused, and leaves no part behind.
    std::fs::remove_file(live.join(RESTORE_FILE)).unwrap();
    assert!(Store::stage_restore_from(live, &mut &b"not sqlite, and longer than a header"[..]).is_err());
    assert!(Store::stage_restore_from(live, &mut &b"short"[..]).is_err());
    let left = beside_the_database(live);
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn check_migrates_a_copy_and_leaves_the_data_alone() {
    let live_dir = dir("check");
    let live = live_dir.path();
    let store = with_setting(live, "dark").await;
    let before = std::fs::metadata(live.join(DB_FILE)).unwrap().modified().unwrap();
    Store::check(live).await.unwrap();
    assert_eq!(std::fs::metadata(live.join(DB_FILE)).unwrap().modified().unwrap(), before);
    assert_eq!(store.settings("ada").await.unwrap()["theme"], "dark");
    assert!(Store::check(dir("empty").path()).await.is_err(), "nothing to check");
}

/// The chart's server has a read-only root: the data directory is the one
/// place it may write, so `check` works there and leaves nothing behind.
#[tokio::test]
async fn check_writes_only_inside_the_data_directory() {
    let live_dir = dir("scratch");
    let live = live_dir.path();
    with_setting(live, "dark").await.close().await;
    let copy = Store::checked_copy(live).await.unwrap();
    assert!(copy.store().path().unwrap().starts_with(live), "{:?}", copy.store().path());
    copy.discard().await;
    // Only the database (and SQLite's own -wal and -shm) is left.
    let left: Vec<_> = std::fs::read_dir(live)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with(DB_FILE))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(live);
}

/// The old data is moved whole, its users' files too, a new folder each
/// time; what else is in the folder stays.
#[tokio::test]
async fn data_set_aside_is_whole_and_leaves_room_to_begin_again() {
    let dir = dir("set-aside");
    let at = dir.path();
    with_setting(at, "dark").await.close().await;
    std::fs::create_dir_all(at.join(palantarr_store::FILES_DIR)).unwrap();
    std::fs::write(at.join(palantarr_store::FILES_DIR).join("a"), "bytes").unwrap();
    std::fs::write(at.join("device.json"), "{}").unwrap();

    let first = palantarr_store::set_aside(at).unwrap();
    assert_eq!(std::fs::read(first.join(palantarr_store::FILES_DIR).join("a")).unwrap(), b"bytes");
    let begun = Store::open(at).await.unwrap();
    assert!(begun.settings("ada").await.unwrap().get("theme").is_none(), "begun with none");
    begun.close().await;
    assert_ne!(palantarr_store::set_aside(at).unwrap(), first);
    let old = Store::open(&first).await.unwrap();
    assert_eq!(old.settings("ada").await.unwrap()["theme"], "dark", "the old one opens where it went");
    assert!(at.join("device.json").is_file());
}

/// The schema is edited in place: data made by a build before is refused,
/// said in words, and left as it was.
#[tokio::test]
async fn data_of_another_version_is_refused_and_left_as_it_was() {
    let dir = dir("other-version");
    let store = Store::open(dir.path()).await.unwrap();
    store.put_settings("ada", json!({ "theme": "dark" }).as_object().unwrap()).await.unwrap();
    store.close().await;
    let path = dir.path().join(palantarr_store::DB_FILE);
    let opts = sqlx::sqlite::SqliteConnectOptions::new().filename(&path);
    let db = sqlx::SqlitePool::connect_with(opts).await.unwrap();
    sqlx::query("UPDATE _sqlx_migrations SET checksum = x'00'").execute(&db).await.unwrap();
    db.close().await;
    let before = std::fs::read(&path).unwrap();
    for _ in 0..2 {
        let said = Store::open(dir.path()).await.err().unwrap().to_string();
        assert!(said.contains("made by another version") && said.contains("left as it was"), "{said}");
        // `palantarr.sh up` looks for this in the log.
        assert!(said.contains("previously applied but has been modified"), "{said}");
        // How to begin again depends on where it runs: whoever shows it says so.
        assert!(!said.contains("begin again"), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}
