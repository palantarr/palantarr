//! A folder of the user's own files on one device, against what other
//! devices store: a real folder, and a server cut off at every step.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use palantarr_file_ops::{
    folder::RECYCLED,
    look::{WRITING, read},
};
use palantarr_plugin_device_sync::{
    config::{LAYOUT, Shared, Target},
    folder::{MARKER, WriteAt, write_at},
    pass::Pass,
    shared::entry::{Entry, FILES, stored},
    status::{self, SharedFile, SharedStatus},
};
use palantarr_sdk::{
    USER_FILE_MAX_BYTES, UserFile, conflict_key,
    runtime::{Expect, Host, PluginError},
    testing::{FakeServer, TempDir},
};
use serde_json::json;

const NAME: &str = "Saves";

struct Device {
    server: FakeServer,
    host: Host,
    dir: TempDir,
    write: WriteAt,
    shared: Vec<Shared>,
    settle: u64,
}

fn file_of(bytes: &[u8]) -> UserFile {
    let dir = TempDir::new("sharing-digest");
    let at = dir.path().join("f");
    fs::write(&at, bytes).unwrap();
    read(&at).unwrap()
}

impl Device {
    async fn new() -> Device {
        let server = FakeServer::start().await;
        let host = server.host();
        let _ = host.store_of("ada").put("user", "me", &json!({}), Expect::Any).await.unwrap();
        let dir = TempDir::new("sharing");
        let shared = vec![Shared { name: NAME.into(), folder: dir.path().to_string_lossy().into_owned() }];
        Device { server, host, dir, write: write_at, shared, settle: 0 }
    }

    fn pass(&self) -> Pass<'_> {
        let until = Instant::now() + Duration::from_secs(60);
        Pass { host: &self.host, user: "ada", until, write: self.write, shared: &self.shared, settle: self.settle }
    }

    async fn sync(&self) -> SharedStatus {
        self.pass().run(&[]).await.unwrap();
        self.status().await
    }

    async fn status(&self) -> SharedStatus {
        status::of(&self.host, &[], &self.shared).await.unwrap().shared.remove(0)
    }

    async fn choose(&self, path: &str, keep: &str) -> Result<(), PluginError> {
        self.pass().choose(NAME, path, keep).await
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    /// A program saves `bytes`.
    fn save(&self, path: &str, bytes: &[u8]) {
        fs::create_dir_all(self.at(path).parent().unwrap()).unwrap();
        fs::write(self.at(path), bytes).unwrap();
    }

    fn on_disk(&self, path: &str) -> Option<Vec<u8>> {
        fs::read(self.at(path)).ok()
    }

    /// What's stored for every device as `path`.
    async fn stored(&self, path: &str) -> Option<Vec<u8>> {
        let all = stored(&self.host.store_of("ada")).await.unwrap();
        let sha256 = all.get(&(NAME.to_owned(), path.to_owned()))?.digest()?;
        Some(self.server.user_file("ada", &sha256).expect("a document's bytes are there"))
    }

    /// Another device stores `bytes` as `path`, over whatever is; at `key`,
    /// beside it.
    async fn elsewhere(&self, path: &str, bytes: &[u8], key: Option<String>) {
        let store = self.host.store_of("ada");
        let file = file_of(bytes);
        assert!(store.put_file_part(&file, 0, bytes).await.unwrap().unwrap().held);
        let entry = Entry::new(NAME, path, Some(file));
        store.put(FILES, &key.unwrap_or_else(|| entry.key()), &entry, Expect::Any).await.unwrap().unwrap();
    }

    /// Every file's bytes there are, wherever: on the disk, put aside, or
    /// named by a document.
    async fn everywhere(&self) -> BTreeSet<Vec<u8>> {
        fn under(dir: &Path, all: &mut BTreeSet<Vec<u8>>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                match e.file_type().unwrap().is_dir() {
                    true => under(&e.path(), all),
                    false => drop(all.insert(fs::read(e.path()).unwrap())),
                }
            }
        }
        let mut all = BTreeSet::new();
        under(self.dir.path(), &mut all);
        for s in stored(&self.host.store_of("ada")).await.unwrap().into_values() {
            for file in s.main.iter().chain(&s.copies).filter_map(|d| d.value.file.as_ref()) {
                all.insert(self.server.user_file("ada", &file.sha256).expect("a document's bytes are there"));
            }
        }
        all
    }
}

fn waits(status: &SharedStatus, path: &str) -> SharedFile {
    status.waiting.iter().find(|f| f.path == path).cloned().unwrap_or_else(|| panic!("{path} waits not: {status:?}"))
}

fn offered(file: &SharedFile) -> Vec<&str> {
    file.offers.iter().map(|o| o.keep.as_str()).collect()
}

#[tokio::test]
async fn a_save_changed_on_the_device_reaches_the_server() {
    let d = Device::new().await;
    let large: Vec<u8> = (0..20_000_000u32).map(|n| (n % 251) as u8).collect();
    d.save("slot.sav", b"one");
    d.save("deep/er/slot.sav", &large);
    d.save("empty", b"");
    let status = d.sync().await;
    assert_eq!((status.in_step, status.waiting.len()), (3, 0), "{status:?}");
    assert_eq!(d.stored("slot.sav").await.unwrap(), b"one");
    assert!(d.stored("deep/er/slot.sav").await.unwrap() == large);
    assert_eq!(d.stored("empty").await.unwrap(), b"");
    d.save("slot.sav", b"two");
    d.sync().await;
    assert_eq!(d.stored("slot.sav").await.unwrap(), b"two");
    assert!(!d.at(RECYCLED).exists(), "nothing of this device's was replaced");
    assert_eq!(d.stored(MARKER).await, None);
}

/// What the page says of whether it's safe to put the device to sleep.
#[tokio::test]
async fn a_save_not_sent_yet_is_counted_until_it_is() {
    let mut d = Device::new().await;
    d.save("slot", b"one");
    assert_eq!(d.status().await.unsent, 1, "new, and not looked at yet");
    assert!(!d.at(MARKER).exists(), "looking writes nothing");
    assert_eq!(d.sync().await.unsent, 0);
    d.save("slot", b"longer");
    assert_eq!(d.status().await.unsent, 1, "changed since");
    d.settle = 3600;
    assert_eq!(d.sync().await.unsent, 1, "still being written");
    d.settle = 0;
    assert_eq!(d.sync().await.unsent, 0);

    // One another device sent has nothing to go; one that's refused says why.
    d.elsewhere("theirs", b"theirs", None).await;
    d.save("setup.exe", b"MZ");
    let status = d.sync().await;
    assert_eq!((status.unsent, status.waiting.len()), (0, 1), "{status:?}");
    assert_eq!(d.on_disk("theirs").unwrap(), b"theirs");
    d.save("theirs", b"played on");
    assert_eq!(d.status().await.unsent, 1);
}

#[tokio::test]
async fn a_save_from_another_device_is_put_in_place() {
    let d = Device::new().await;
    d.elsewhere("deep/slot.sav", b"one", None).await;
    d.sync().await;
    assert_eq!(d.on_disk("deep/slot.sav").unwrap(), b"one");
    d.elsewhere("deep/slot.sav", b"two", None).await;
    let status = d.sync().await;
    assert_eq!(d.on_disk("deep/slot.sav").unwrap(), b"two");
    assert_eq!(fs::read(d.at(RECYCLED).join("deep/slot.sav")).unwrap(), b"one", "what it replaced");
    assert_eq!((status.in_step, status.recycled_bytes), (1, 3), "and nothing else is left there");
}

#[tokio::test]
async fn a_save_changed_on_both_keeps_both() {
    let d = Device::new().await;
    d.save("slot", b"first");
    d.sync().await;
    d.elsewhere("slot", b"theirs", None).await;
    d.save("slot", b"mine");
    for _ in 0..3 {
        let status = d.sync().await;
        assert_eq!(d.on_disk("slot").unwrap(), b"mine", "the program keeps this device's");
        assert_eq!(d.stored("slot").await.unwrap(), b"theirs");
        assert_eq!(offered(&waits(&status, "slot")), ["this", "stored"]);
    }
    let all = d.everywhere().await;
    assert!(all.contains(&b"mine"[..]) && all.contains(&b"theirs"[..]));
    // It's gone on with here, and still no other is written over.
    d.save("slot", b"mine, later");
    d.sync().await;
    assert!(d.everywhere().await.contains(&b"theirs"[..]));
    d.choose("slot", "this").await.unwrap();
    let status = d.sync().await;
    assert_eq!((status.waiting.len(), d.stored("slot").await.unwrap()), (0, b"mine, later".to_vec()));
    assert!(d.everywhere().await.contains(&b"theirs"[..]), "the other is put aside here");

    d.save("slot", b"mine again");
    d.elsewhere("slot", b"theirs again", None).await;
    d.sync().await;
    d.choose("slot", "stored").await.unwrap();
    assert_eq!(d.on_disk("slot").unwrap(), b"theirs again");
    assert!(d.everywhere().await.contains(&b"mine again"[..]), "put aside at once, no copy of it stored any more");
    let status = d.sync().await;
    assert_eq!((status.waiting.len(), d.on_disk("slot").unwrap()), (0, b"theirs again".to_vec()));
    assert!(d.everywhere().await.contains(&b"mine again"[..]), "what was replaced is put aside");
    assert!(d.choose("slot", "stored").await.is_err(), "nothing to choose any more");
}

/// What following does when a document changed on two devices: the other's
/// keeps the key, and this one's is beside it.
#[tokio::test]
async fn a_conflict_following_found_leaves_this_devices_file_in_place() {
    let d = Device::new().await;
    d.save("slot", b"mine");
    d.sync().await;
    let key = Entry::new(NAME, "slot", None).key();
    d.elsewhere("slot", b"mine", Some(conflict_key(&key, chrono_now()))).await;
    d.elsewhere("slot", b"theirs", None).await;
    let status = d.sync().await;
    assert_eq!(d.on_disk("slot").unwrap(), b"mine");
    assert_eq!(offered(&waits(&status, "slot")), ["this", "stored"]);
    // Chosen on another device, whose choice is the main one: placed here.
    let copies = stored(&d.host.store_of("ada")).await.unwrap().into_values().next().unwrap().copies;
    for c in copies {
        d.host.store_of("ada").delete(FILES, &c.key, Expect::Any).await.unwrap().unwrap();
    }
    d.sync().await;
    assert_eq!(d.on_disk("slot").unwrap(), b"theirs");
    assert_eq!(fs::read(d.at(RECYCLED).join("slot")).unwrap(), b"mine");
    // A copy no disk here has may be chosen too.
    d.elsewhere("slot", b"a third", Some(conflict_key(&key, chrono_now()))).await;
    let third = file_of(b"a third").sha256;
    assert_eq!(offered(&waits(&d.sync().await, "slot")), ["this", third.as_str()]);
    d.choose("slot", &third).await.unwrap();
    let status = d.sync().await;
    assert_eq!((d.on_disk("slot").unwrap(), status.waiting.len()), (b"a third".to_vec(), 0));
}

/// The same change on two devices, and a copy no longer another: neither
/// asks anything.
#[tokio::test]
async fn the_same_change_on_both_is_no_conflict() {
    let d = Device::new().await;
    d.save("slot", b"one");
    d.sync().await;
    d.save("slot", b"two");
    let key = Entry::new(NAME, "slot", None).key();
    d.elsewhere("slot", b"two", None).await;
    d.elsewhere("slot", b"two", Some(conflict_key(&key, chrono_now()))).await;
    d.sync().await;
    let status = d.sync().await;
    assert_eq!((status.in_step, status.waiting.len()), (1, 0), "{status:?}");
    assert!(!d.at(RECYCLED).exists());
}

fn chrono_now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

#[tokio::test]
async fn a_deleted_file_is_not_deleted_elsewhere() {
    let d = Device::new().await;
    d.save("slot", b"one");
    d.save("other", b"other");
    d.sync().await;
    fs::remove_file(d.at("slot")).unwrap();
    for _ in 0..3 {
        let status = d.sync().await;
        assert_eq!(d.stored("slot").await.unwrap(), b"one");
        assert_eq!(offered(&waits(&status, "slot")), ["stored", "this"]);
    }
    d.choose("slot", "stored").await.unwrap();
    d.sync().await;
    assert_eq!(d.on_disk("slot").unwrap(), b"one", "put back");
    fs::remove_file(d.at("slot")).unwrap();
    d.sync().await;
    d.choose("slot", "this").await.unwrap();
    let status = d.sync().await;
    assert_eq!((d.stored("slot").await, status.waiting.len(), status.in_step), (None, 0, 1), "deleted everywhere");
    // A new one of its name is a new file.
    d.save("slot", b"new");
    d.sync().await;
    assert_eq!(d.stored("slot").await.unwrap(), b"new");
}

/// Deleted everywhere on another device: gone from here only if it's the
/// file that was meant, and kept in the recycle folder.
#[tokio::test]
async fn a_file_deleted_everywhere_goes_unless_it_changed_here() {
    let d = Device::new().await;
    for path in ["same", "changed", "missing"] {
        d.save(path, b"one");
    }
    d.sync().await;
    d.save("changed", b"since");
    let store = d.host.store_of("ada");
    for path in ["same", "changed"] {
        let entry = Entry { deleted: Some(file_of(b"one").sha256), ..Entry::new(NAME, path, None) };
        store.put(FILES, &entry.key(), &entry, Expect::Any).await.unwrap().unwrap();
    }
    // Its document only missing, as from a server restored from a backup.
    store.delete(FILES, &Entry::new(NAME, "missing", None).key(), Expect::Any).await.unwrap().unwrap();
    let status = d.sync().await;
    assert_eq!(d.on_disk("same"), None);
    assert_eq!(fs::read(d.at(RECYCLED).join("same")).unwrap(), b"one");
    assert_eq!(d.stored("changed").await.unwrap(), b"since", "stored again");
    assert_eq!(d.on_disk("missing").unwrap(), b"one", "left, and asked about");
    assert_eq!(offered(&waits(&status, "missing")), ["this", "stored"]);
    d.choose("missing", "this").await.unwrap();
    assert_eq!(d.stored("missing").await.unwrap(), b"one");
}

/// An unmounted disk's folder is there, and empty.
#[tokio::test]
async fn a_folder_suddenly_empty_is_never_read_as_all_deleted() {
    let d = Device::new().await;
    d.save("a", b"a");
    d.save("b", b"b");
    d.sync().await;
    let away = TempDir::new("sharing-away");
    let everything: Vec<PathBuf> = fs::read_dir(d.dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
    for from in &everything {
        fs::rename(from, away.path().join(from.file_name().unwrap())).unwrap();
    }
    for _ in 0..2 {
        let status = d.sync().await;
        assert!(status.emptied && status.error.unwrap().contains("nothing is taken for deleted"));
        assert_eq!(fs::read_dir(d.dir.path()).unwrap().count(), 0, "and nothing is written there");
    }
    // Mounted again, a change made elsewhere meanwhile and all.
    for to in &everything {
        fs::rename(away.path().join(to.file_name().unwrap()), to).unwrap();
    }
    d.elsewhere("a", b"a2", None).await;
    let status = d.sync().await;
    assert_eq!((status.error, status.in_step, d.on_disk("a").unwrap()), (None, 2, b"a2".to_vec()));
    // Emptied for good, it's begun again when the user says: all put back.
    for from in fs::read_dir(d.dir.path()).unwrap().map(|e| e.unwrap().path()).collect::<Vec<_>>() {
        if from.is_dir() { fs::remove_dir_all(from).unwrap() } else { fs::remove_file(from).unwrap() }
    }
    assert!(d.sync().await.error.is_some());
    d.pass().restart(NAME).await.unwrap();
    let status = d.sync().await;
    assert_eq!((status.emptied, status.in_step), (false, 2));
    assert_eq!((d.on_disk("a").unwrap(), d.on_disk("b").unwrap()), (b"a2".to_vec(), b"b".to_vec()));
    // Gone altogether, it's said.
    fs::remove_dir_all(d.dir.path()).unwrap();
    assert!(d.sync().await.error.is_some());
    assert_eq!(d.stored("a").await.unwrap(), b"a2");
}

#[tokio::test]
async fn a_file_still_being_written_waits() {
    let mut d = Device::new().await;
    d.settle = 100;
    d.save("slot", b"half");
    for _ in 0..2 {
        let status = d.sync().await;
        assert_eq!(waits(&status, "slot").why, WRITING);
        assert_eq!(d.stored("slot").await, None);
    }
    d.settle = 1;
    tokio::time::sleep(Duration::from_millis(2100)).await;
    d.save("slot", b"half and half");
    // Still at once more in the same pass, once it's been still that long.
    let status = d.sync().await;
    assert_eq!((status.waiting.len(), d.stored("slot").await.unwrap()), (0, b"half and half".to_vec()));
}

/// Two writes in one tick of the disk's clock, of one size.
#[tokio::test]
async fn a_change_that_kept_its_size_and_time_is_found() {
    let d = Device::new().await;
    d.save("slot", b"one");
    d.sync().await;
    let time = fs::metadata(d.at("slot")).unwrap().modified().unwrap();
    d.save("slot", b"two");
    fs::File::options().write(true).open(d.at("slot")).unwrap().set_modified(time).unwrap();
    d.sync().await;
    d.sync().await;
    assert_eq!(d.stored("slot").await.unwrap(), b"two");
}

#[tokio::test]
async fn a_wrong_clock_decides_nothing() {
    let d = Device::new().await;
    let set = |path: &str, secs: u64| {
        let time = std::time::UNIX_EPOCH + Duration::from_secs(secs);
        fs::File::options().write(true).open(d.at(path)).unwrap().set_modified(time).unwrap();
    };
    d.save("slot", b"one");
    set("slot", 4_000_000_000);
    d.sync().await;
    // Later, and dated long before: still the change.
    d.save("slot", b"two");
    set("slot", 1);
    d.sync().await;
    assert_eq!(d.stored("slot").await.unwrap(), b"two");
    // Dated after what another device stored: no reason to keep it over it.
    set("slot", 4_000_000_000);
    d.elsewhere("slot", b"three", None).await;
    d.sync().await;
    assert_eq!(d.on_disk("slot").unwrap(), b"three");
}

#[cfg(windows)]
#[tokio::test]
async fn a_file_open_in_a_program_is_left_and_said() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let d = Device::new().await;
    d.save("slot", b"one");
    d.save("other", b"other");
    d.sync().await;
    d.elsewhere("slot", b"theirs", None).await;
    let held = fs::File::options().read(true).write(true).share_mode(0).open(d.at("slot")).unwrap();
    let status = d.sync().await;
    assert!(waits(&status, "slot").why.contains("open"), "{status:?}");
    assert_eq!(status.in_step, 1, "the rest goes on");
    drop(held);
    d.sync().await;
    assert_eq!(d.on_disk("slot").unwrap(), b"theirs");
    assert_eq!(fs::read(d.at(RECYCLED).join("slot")).unwrap(), b"one");
}

#[tokio::test]
async fn names_that_differ_only_by_case_are_both_kept() {
    let d = Device::new().await;
    d.save("slot", b"mine");
    d.sync().await;
    d.elsewhere("Slot", b"theirs", None).await;
    for _ in 0..2 {
        let status = d.sync().await;
        assert!(waits(&status, "Slot").why.contains("slot is there"), "{status:?}");
        assert_eq!(d.on_disk("slot").unwrap(), b"mine");
        assert_eq!(d.stored("Slot").await.unwrap(), b"theirs");
        assert_eq!(d.stored("slot").await.unwrap(), b"mine");
    }
}

/// Renamed by its case alone: what's chosen for the old name is never done
/// to the new one's file, though a disk may find that by both.
#[tokio::test]
async fn a_choice_for_one_name_leaves_another_of_other_case() {
    let d = Device::new().await;
    d.save("slot", b"one");
    d.sync().await;
    fs::rename(d.at("slot"), d.at("Slot")).unwrap();
    assert_eq!(offered(&waits(&d.sync().await, "slot")), ["stored", "this"]);
    d.choose("slot", "this").await.unwrap();
    let status = d.sync().await;
    assert_eq!((status.waiting.len(), status.in_step), (0, 1), "{status:?}");
    assert_eq!((d.stored("slot").await, d.stored("Slot").await), (None, Some(b"one".to_vec())));
    assert_eq!(d.on_disk("Slot").unwrap(), b"one");
}

#[tokio::test]
async fn a_hostile_server_writes_nothing_outside_the_folder() {
    let d = Device::new().await;
    let before: BTreeSet<_> =
        fs::read_dir(d.dir.path().parent().unwrap()).unwrap().map(|e| e.unwrap().path()).collect();
    let bad = [
        "../out",
        "a/../../out",
        "/out",
        "C:/out",
        "a\\..\\..\\out",
        "nul",
        MARKER,
        ".PALANTARR-RECYCLED/x",
        ".palantarr-by-another/x",
        "run.exe",
    ];
    for path in bad {
        d.elsewhere(path, b"theirs", None).await;
    }
    d.elsewhere("looks-fine", b"MZ\x90\0", None).await;
    // One whose document names another file than its key does.
    let entry = Entry::new(NAME, "slot", Some(file_of(b"theirs")));
    d.host.store_of("ada").put(FILES, "another's key", &entry, Expect::Any).await.unwrap().unwrap();
    let status = d.sync().await;
    assert_eq!(status.waiting.len(), bad.len() + 1, "{status:?}");
    let there: Vec<_> = fs::read_dir(d.dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(there.iter().all(|n| *n == *MARKER || *n == *RECYCLED), "{there:?}");
    let after: BTreeSet<_> = fs::read_dir(d.dir.path().parent().unwrap()).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(after.difference(&before).all(|p| p.file_name().unwrap() != "out"), "nothing beside it");
}

#[tokio::test]
async fn a_link_out_of_the_folder_is_never_followed() {
    let (d, out) = (Device::new().await, TempDir::new("sharing-out"));
    fs::write(out.path().join("secret"), "secret").unwrap();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(out.path(), d.at("link"))
        .and_then(|()| std::os::unix::fs::symlink(out.path().join("secret"), d.at("slot")));
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(out.path(), d.at("link"))
        .and_then(|()| std::os::windows::fs::symlink_file(out.path().join("secret"), d.at("slot")));
    if let Err(e) = made {
        // Windows lets only some make one.
        eprintln!("no link can be made here, nothing checked: {e}");
        return;
    }
    d.elsewhere("link/new", b"theirs", None).await;
    d.elsewhere("slot", b"theirs", None).await;
    let status = d.sync().await;
    assert_eq!(status.waiting.len(), 2, "{status:?}");
    assert_eq!(d.stored("link/secret").await, None, "nor read through");
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    assert_eq!(fs::read(out.path().join("secret")).unwrap(), b"secret");
}

#[tokio::test]
async fn a_folder_that_isnt_only_shared_is_refused() {
    let mut d = Device::new().await;
    d.save("slot", b"one");
    let folder = d.shared[0].folder.clone();
    let titles = |folder: String| vec![Target { media_type: "film".into(), folder, layout: LAYOUT.into(), only: None }];
    fs::create_dir(d.at("films")).unwrap();
    d.pass().run(&titles(format!("{folder}/films"))).await.unwrap();
    assert!(d.status().await.error.unwrap().contains("same place"));
    d.shared.push(Shared { name: "Other".into(), folder: folder.clone() });
    assert!(d.sync().await.error.unwrap().contains("same place"));
    d.shared[1] = Shared { name: NAME.into(), folder: "/elsewhere".into() };
    assert!(d.sync().await.error.unwrap().contains("this name"));
    d.shared.truncate(1);
    fs::write(d.at(MARKER), "another").unwrap();
    assert!(d.sync().await.error.unwrap().contains("another palantarr"));
    assert_eq!(d.stored("slot").await, None);
}

#[tokio::test]
async fn what_cant_be_kept_is_said_and_the_rest_goes_on() {
    let d = Device::new().await;
    let large = fs::File::create(d.at("large")).unwrap();
    large.set_len(USER_FILE_MAX_BYTES + 1).unwrap();
    d.save("tool.exe", b"program");
    d.save("disguised", b"MZ\x90\0");
    d.save("slot", b"one");
    let status = d.sync().await;
    assert_eq!((status.in_step, status.waiting.len()), (1, 3), "{status:?}");
    assert!(waits(&status, "large").why.contains("larger"));
    // Stored, and its bytes not here yet: tried again by itself.
    d.elsewhere("late", b"late", None).await;
    let sha256 = file_of(b"late").sha256;
    d.server.lose_user_file("ada", &sha256);
    assert!(waits(&d.sync().await, "late").why.contains("haven't reached"));
    d.elsewhere("late", b"late", None).await;
    d.sync().await;
    assert_eq!(d.on_disk("late").unwrap(), b"late");
}

#[tokio::test]
async fn a_full_disk_leaves_the_old_file() {
    let mut d = Device::new().await;
    d.save("slot", b"one");
    d.sync().await;
    d.elsewhere("slot", b"theirs", None).await;
    d.write = |path, at, bytes| match bytes.is_empty() {
        true => write_at(path, at, bytes),
        false => Err(std::io::ErrorKind::StorageFull.into()),
    };
    let status = d.sync().await;
    assert!(waits(&status, "slot").why.contains("can't be written"));
    assert_eq!(d.on_disk("slot").unwrap(), b"one");
    d.write = write_at;
    d.sync().await;
    assert_eq!(d.on_disk("slot").unwrap(), b"theirs");
}

/// Every call a pass makes, failed, once done and once not: nothing's lost
/// at any, and the next passes end where one never cut short does.
#[tokio::test]
async fn a_pass_cut_short_anywhere_loses_nothing_and_is_gone_on_with() {
    let mut calls = 0;
    for cut in 0.. {
        let mut reached = false;
        for done in [false, true] {
            let d = Device::new().await;
            for (path, bytes) in [("edited", &b"e1"[..]), ("both", b"b1"), ("placed", b"p1"), ("gone", b"g1")] {
                d.save(path, bytes);
            }
            d.sync().await;
            d.save("edited", b"e2");
            d.save("both", b"b2");
            d.save("new", b"n1");
            d.elsewhere("both", b"b3", None).await;
            d.elsewhere("placed", b"p2", None).await;
            d.elsewhere("other", b"o1", None).await;
            fs::remove_file(d.at("gone")).unwrap();
            let before = d.everywhere().await;
            d.server.cut_off_after(Some(cut), done);
            let whole = d.pass().run(&[]).await.is_ok();
            d.server.cut_off_after(None, false);
            let now = d.everywhere().await;
            // `e1` alone was written over, by the program.
            let lost: Vec<_> = before.difference(&now).filter(|b| **b != b"e1").collect();
            assert!(lost.is_empty(), "cut at {cut}, done {done}: {lost:?}");
            // As if a while passed: a turn left taken is over.
            let _ = d.host.store().delete("state", "turn", Expect::Any).await.unwrap();
            d.sync().await;
            let status = d.sync().await;
            for (path, disk, there) in [
                ("edited", Some(&b"e2"[..]), &b"e2"[..]),
                ("both", Some(b"b2"), b"b3"),
                ("placed", Some(b"p2"), b"p2"),
                ("gone", None, b"g1"),
                ("new", Some(b"n1"), b"n1"),
                ("other", Some(b"o1"), b"o1"),
            ] {
                assert_eq!(d.on_disk(path).as_deref(), disk, "{path}, cut at {cut}, done {done}");
                assert_eq!(d.stored(path).await.unwrap(), there, "{path}, cut at {cut}, done {done}");
            }
            assert_eq!((status.in_step, status.waiting.len()), (4, 2), "cut at {cut}, done {done}: {status:?}");
            let left = fs::read_dir(d.at(RECYCLED)).unwrap().map(|e| e.unwrap().file_name());
            assert_eq!(left.collect::<Vec<_>>(), ["placed"], "nothing half fetched is left");
            reached |= !whole;
        }
        calls = cut;
        if !reached {
            break;
        }
    }
    assert!(calls > 20, "each call was cut: {calls}");
}

#[tokio::test]
async fn a_folder_that_hangs_deletes_nothing_that_is_stored() {
    let d = Device::new().await;
    fs::write(d.dir.path().join("orbit.sav"), b"one").unwrap();
    assert_eq!(d.sync().await.in_step, 1);
    let hung = palantarr_sdk::testing::Hung::at(d.dir.path()).await;
    let shown = d.sync().await;
    assert!(shown.error.unwrap().contains("isn't answering"));
    assert_eq!((shown.in_step, shown.emptied, shown.unsent), (1, false, 0));
    hung.back().await;
    let shown = d.sync().await;
    assert_eq!((shown.error, shown.in_step), (None, 1));
}
