//! Kept titles placed in a folder, as the plugin does it: against a server
//! that keeps them, and a real folder.
#![allow(clippy::unwrap_used)]

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use palantarr_file_ops::folder::RECYCLED;
use palantarr_plugin_device_sync::{
    config::{LAYOUT, Target},
    digest::PART,
    folder::{MARKER, WriteAt, write_at},
    pass::{Last, Pass},
    status::{self, FileStatus, Status},
};
use palantarr_sdk::{
    AssetRole, MediaAsset, OfflineItem,
    runtime::{Expect, Host, PluginError},
    testing::{FakeServer, TempDir},
};
use serde_json::json;

const PART_LEN: usize = PART as usize;

struct Device {
    server: FakeServer,
    host: Host,
    dir: TempDir,
    write: WriteAt,
    layout: &'static str,
}

/// A kept title of one file.
fn title(id: &str, title: &str, file: &str, version: &str) -> OfflineItem {
    let asset = MediaAsset {
        version: Some(version.into()),
        ..MediaAsset::new(format!("f:{id}"), AssetRole::Primary, file, "application/octet-stream")
    };
    OfflineItem {
        plugin: "vault".into(),
        media_type: "film".into(),
        item_id: id.into(),
        title: title.into(),
        ready: true,
        files: vec![asset],
        ..Default::default()
    }
}

impl Device {
    async fn new() -> Device {
        let server = FakeServer::start().await;
        let host = server.host();
        let _ = host.store_of("ada").put("user", "me", &json!({}), Expect::Any).await.unwrap();
        Device { server, host, dir: TempDir::new("device-sync"), write: write_at, layout: LAYOUT }
    }

    fn keep(&self, item: OfflineItem, bytes: &[u8]) {
        self.server.keep_offline(item, &[bytes]);
    }

    fn targets(&self) -> Vec<Target> {
        let folder = self.dir.path().to_string_lossy().into_owned();
        vec![Target { media_type: "film".into(), folder, layout: self.layout.into(), only: None }]
    }

    fn pass_for(&self, lasts: Duration) -> Pass<'_> {
        Pass { host: &self.host, user: "ada", until: Instant::now() + lasts, write: self.write, shared: &[], settle: 0 }
    }

    async fn pass(&self) -> Result<Last, PluginError> {
        self.pass_for(Duration::from_secs(60)).run(&self.targets()).await
    }

    async fn retry(&self) {
        self.pass_for(Duration::from_secs(60)).retry(&self.targets()).await.unwrap();
        self.pass().await.unwrap();
    }

    async fn status(&self) -> Status {
        status::of(&self.host, &self.targets(), &[]).await.unwrap()
    }

    /// The one file that isn't settled.
    async fn unsettled(&self) -> FileStatus {
        let mut files = self.status().await.folders.remove(0).files;
        assert_eq!(files.len(), 1, "{files:?}");
        files.remove(0)
    }

    async fn why(&self) -> String {
        self.unsettled().await.why.unwrap()
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    /// Every file in the folder but its marker, `/` between its parts.
    fn files(&self) -> Vec<String> {
        fn under(dir: &Path, root: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                match e.path().is_dir() {
                    true => under(&e.path(), root, out),
                    false => out.push(e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")),
                }
            }
        }
        let mut out = vec![];
        under(self.dir.path(), self.dir.path(), &mut out);
        out.retain(|f| f != MARKER);
        out.sort();
        out
    }
}

#[tokio::test]
async fn a_program_with_its_own_folder_names_has_its_titles_there() {
    let d = Device::new().await;
    let of = |id: &str, system: &str| OfflineItem {
        fields: [("system".to_owned(), json!(system))].into(),
        ..title(id, id, &format!("{id}.bin"), "v1")
    };
    d.keep(of("orbit", "ps1"), b"one");
    d.keep(of("tides", "gba"), b"two");
    let entry = |layout: &str, only: Option<&str>| Target {
        layout: layout.into(),
        only: only.map(str::to_owned),
        ..d.targets().remove(0)
    };
    let targets = [entry("psx/{file}", Some("system=ps1")), entry("{system}/{file}", None)];
    let last = d.pass_for(Duration::from_secs(60)).run(&targets).await.unwrap();
    assert_eq!((d.files(), last.unplaced), (vec!["gba/tides.bin".to_owned(), "psx/orbit.bin".to_owned()], vec![]));
    let shown = status::of(&d.host, &targets, &[]).await.unwrap();
    assert_eq!(shown.folders.iter().map(|f| f.placed).collect::<Vec<_>>(), [2], "one folder, shown once");
}

#[tokio::test]
async fn a_kept_title_is_placed_in_its_folder() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit: One", "orbit.mkv", "v1"), b"film one");
    d.keep(OfflineItem { media_type: "book".into(), ..title("2", "Tides", "tides.epub", "v1") }, b"a book");
    d.keep(title("3", "Empty", "empty.mkv", "v1"), b"");
    let last = d.pass().await.unwrap();
    assert_eq!((last.error, last.more), (None, false));
    assert_eq!(d.files(), ["Empty/empty.mkv", "Orbit One/orbit.mkv"], "the book has no folder");
    assert_eq!(fs::read(d.at("Orbit One/orbit.mkv")).unwrap(), b"film one");
    let status = d.status().await;
    assert_eq!((status.folders[0].placed, status.folders[0].placed_bytes), (2, 8));
    assert_eq!(status.folders[0].files, []);

    // Nothing is read again while nothing changes.
    let reads = d.server.kept_reads().len();
    d.pass().await.unwrap();
    assert_eq!(d.server.kept_reads().len(), reads);

    // Its new version takes its place, the old one kept in the recycle folder.
    d.keep(title("1", "Orbit: One", "orbit.mkv", "v2"), b"film one, better");
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit One/orbit.mkv")).unwrap(), b"film one, better");
    let folder = d.status().await.folders.remove(0);
    assert_eq!((folder.recycled_bytes, folder.recycled_unread), (8, false));
    {
        let recycled = d.at(RECYCLED).join("Orbit One");
        let _locked = palantarr_file_ops::testing::Unreadable::dir(&recycled);
        // As root on Unix, everything can be read.
        if fs::read_dir(&recycled).is_err() {
            let folder = d.status().await.folders.remove(0);
            assert_eq!((folder.recycled_bytes, folder.recycled_unread), (0, true), "never as if it held nothing");
        }
    }
    assert_eq!(fs::read(d.at(RECYCLED).join("Orbit One/orbit.mkv")).unwrap(), b"film one");
}

#[tokio::test]
async fn a_large_title_goes_on_where_it_stopped() {
    let d = Device::new().await;
    let film: Vec<u8> = (0..PART_LEN * 2 + 1000).map(|n| (n % 251) as u8).collect();
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), &film);
    d.server.kept_parts_left(Some(1));
    d.pass().await.unwrap();
    let shown = d.unsettled().await;
    assert_eq!(
        (shown.step.as_deref(), shown.done_bytes, shown.total_bytes),
        (Some("Copying"), PART, film.len() as u64)
    );
    assert!(shown.why.unwrap().contains("can't be read"));
    assert!(!d.at("Orbit/orbit.mkv").exists(), "nothing half-written has its name");

    d.server.kept_parts_left(None);
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), film);
    assert_eq!(d.files(), ["Orbit/orbit.mkv"], "nothing staged is left");
    let froms: Vec<u64> = d.server.kept_reads().iter().map(|r| r.2).collect();
    assert_eq!(froms, [0, PART, PART * 2], "each part once");

    // Out of time, it says there's more, and goes on.
    d.keep(title("2", "Tides", "tides.mkv", "v1"), b"another");
    let last = d.pass_for(Duration::ZERO).run(&d.targets()).await.unwrap();
    assert!(last.more);
    assert!(!d.pass().await.unwrap().more);
    assert!(d.at("Tides/tides.mkv").exists());
}

#[tokio::test]
async fn a_version_changed_half_way_is_begun_again() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), &vec![1; PART_LEN + 1]);
    d.server.kept_parts_left(Some(1));
    d.pass().await.unwrap();
    d.server.kept_parts_left(None);
    let new = vec![2; PART_LEN + 5];
    d.keep(title("1", "Orbit", "orbit.mkv", "v2"), &new);
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), new);
    assert_eq!(d.files(), ["Orbit/orbit.mkv"]);
}

#[tokio::test]
async fn a_part_written_over_by_another_is_fetched_again() {
    let d = Device::new().await;
    let film = vec![1; PART_LEN + 1];
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), &film);
    d.server.kept_parts_left(Some(1));
    d.pass().await.unwrap();
    let staged = d.files().remove(0);
    fs::write(d.at(&staged), vec![9; PART_LEN]).unwrap();
    d.server.kept_parts_left(None);
    d.pass().await.unwrap();
    assert!(d.why().await.contains("fetched again"));
    assert!(!d.at("Orbit/orbit.mkv").exists());
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), film);
}

#[tokio::test]
async fn a_placed_file_the_program_changed_is_not_replaced() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    d.pass().await.unwrap();
    fs::write(d.at("Orbit/orbit.mkv"), b"tagged by a program").unwrap();
    d.keep(title("1", "Orbit", "orbit.mkv", "v2"), b"film two");
    for _ in 0..2 {
        d.pass().await.unwrap();
        assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), b"tagged by a program");
        assert!(d.why().await.contains("changed on this device"));
    }
    assert_eq!(d.files(), ["Orbit/orbit.mkv"]);
    assert_eq!(d.server.kept_reads().len(), 1, "not fetched for nothing");

    // Nor is it taken away once it isn't kept: it's the user's own now.
    d.server.drop_offline("1");
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), b"tagged by a program");
    assert_eq!(d.status().await.folders[0].files, []);
}

#[tokio::test]
async fn a_file_that_was_there_first_is_left() {
    let d = Device::new().await;
    fs::create_dir_all(d.at("Orbit")).unwrap();
    fs::write(d.at("Orbit/orbit.mkv"), b"the user's own").unwrap();
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    d.pass().await.unwrap();
    d.retry().await;
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), b"the user's own");
    assert!(d.why().await.contains("another file is there"));
    // Moved away, it's placed.
    fs::remove_file(d.at("Orbit/orbit.mkv")).unwrap();
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), b"film one");
}

#[tokio::test]
async fn an_unchanged_copy_goes_once_its_title_is_no_longer_kept() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    d.keep(title("2", "Tides", "tides.mkv", "v1"), b"film two");
    d.pass().await.unwrap();
    d.server.drop_offline("1");
    d.pass().await.unwrap();
    assert_eq!(d.files(), ["Tides/tides.mkv"]);
    assert!(!d.at("Orbit").exists(), "nor its empty folder");

    // Kept, but its files can't be read; or a server that keeps nothing: left.
    d.keep(OfflineItem { ready: false, ..title("2", "Tides", "tides.mkv", "v1") }, b"film two");
    d.pass().await.unwrap();
    assert_eq!(d.files(), ["Tides/tides.mkv"]);
    assert!(d.status().await.unplaced[0].why.contains("can't be read now"));
    d.server.keeps_nothing(true);
    assert!(d.pass().await.is_err());
    assert!(d.status().await.error.unwrap().contains("keeps nothing offline"));
    d.server.refuse_kept(Some("download_media"));
    assert!(d.pass().await.is_err());
    assert_eq!(d.files(), ["Tides/tides.mkv"]);
}

#[tokio::test]
async fn a_file_taken_out_of_the_folder_is_put_back_only_when_asked() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    d.pass().await.unwrap();
    fs::remove_file(d.at("Orbit/orbit.mkv")).unwrap();
    d.pass().await.unwrap();
    assert!(d.why().await.contains("taken out"));
    assert_eq!(d.files(), [""; 0]);
    d.retry().await;
    assert_eq!(d.files(), ["Orbit/orbit.mkv"]);
}

#[tokio::test]
async fn an_executable_is_not_placed() {
    let d = Device::new().await;
    d.keep(title("1", "Setup", "setup.exe", "v1"), b"whatever it holds");
    d.keep(title("2", "Orbit", "orbit.mkv", "v1"), b"MZ\x90\0 not a film");
    d.pass().await.unwrap();
    d.retry().await;
    assert_eq!(d.files(), [""; 0]);
    assert!(d.why().await.contains("program"), "by its content");
    let left = d.status().await.unplaced;
    assert!(left.len() == 1 && left[0].why.contains("program"), "by its name: {left:?}");
}

/// Writes the first part, then is full.
fn full_after_a_part(path: &Path, at: u64, bytes: &[u8]) -> io::Result<()> {
    if at == 0 { write_at(path, at, bytes) } else { Err(io::ErrorKind::StorageFull.into()) }
}

#[tokio::test]
async fn a_full_disk_leaves_the_old_file() {
    let mut d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    d.pass().await.unwrap();
    let new = vec![3; PART_LEN + 1];
    d.keep(title("1", "Orbit", "orbit.mkv", "v2"), &new);
    d.write = full_after_a_part;
    d.pass().await.unwrap();
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), b"film one");
    assert_eq!(d.files(), ["Orbit/orbit.mkv"], "what was written doesn't keep it full");
    assert!(d.why().await.contains("disk is full"));
    // It isn't fetched again and again until someone makes room and says so.
    let reads = d.server.kept_reads().len();
    d.pass().await.unwrap();
    assert_eq!(d.server.kept_reads().len(), reads);
    d.write = write_at;
    d.retry().await;
    assert_eq!(fs::read(d.at("Orbit/orbit.mkv")).unwrap(), new);

    // One that waits is still taken away once it isn't kept.
    d.write = full_after_a_part;
    d.keep(title("1", "Orbit", "orbit.mkv", "v3"), &vec![4; PART_LEN + 1]);
    d.pass().await.unwrap();
    d.server.drop_offline("1");
    d.pass().await.unwrap();
    assert!(!d.at("Orbit").exists());
}

#[tokio::test]
async fn a_hostile_server_writes_nothing_outside_the_folder() {
    let mut d = Device::new().await;
    let outer = TempDir::new("device-sync-outer");
    d.dir = TempDir::new("device-sync-inner");
    let names = ["../../out.mkv", "/out.mkv", "C:\\out.mkv", "..\\..\\out.mkv", "a/../../out.mkv", "..", "nul", "a\0b"];
    for (n, name) in names.iter().enumerate() {
        let item = title(&n.to_string(), &format!("{name}{}", ["", "/..", "\\.."][n % 3]), name, "v1");
        d.keep(item, b"theirs");
    }
    d.pass().await.unwrap();
    let parent = d.dir.path().parent().unwrap();
    for out in ["out.mkv", "b"] {
        assert!(!parent.join(out).exists() && !outer.path().join(out).exists());
    }
    // Each is somewhere in the folder, by a name any system holds, or said.
    let (placed, left) = (d.files(), d.status().await.unplaced.len());
    assert_eq!(placed.len() + left, names.len(), "{placed:?}");
    assert!(placed.iter().all(|f| f.split('/').all(|part| part != "..")), "{placed:?}");
}

#[tokio::test]
async fn two_kept_files_that_would_be_one_are_told_apart() {
    let mut d = Device::new().await;
    d.keep(title("1", "Orbit", "film.mkv", "v1"), b"one");
    d.keep(title("2", "Orbit", "film.mkv", "v1"), b"two");
    d.keep(title("3", "orbit", "Film.mkv", "v1"), b"three");
    d.pass().await.unwrap();
    assert_eq!(d.files(), ["Orbit/film.mkv"]);
    assert_eq!(fs::read(d.at("Orbit/film.mkv")).unwrap(), b"one");
    let status = d.status().await;
    assert!(status.unplaced[0].why.contains("{id}"), "{status:?}");
    assert!(status.folders[0].files[0].why.as_ref().unwrap().contains("can't tell the two apart"), "{status:?}");
    // By a layout with their ids, all three are placed, and the first moves.
    d.layout = "{id}/{file}";
    d.pass().await.unwrap();
    assert_eq!(d.files(), ["1/film.mkv", "2/film.mkv", "3/Film.mkv"]);
}

/// The call that renamed it ended before it was recorded.
#[tokio::test]
async fn a_file_put_in_place_and_not_recorded_is_found_there() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    d.pass().await.unwrap();
    // Its record, as it was just before the rename.
    let store = d.host.store();
    let doc = store.list_all::<serde_json::Value>("placed", "", None).await.unwrap().remove(0);
    let mut before = doc.value.clone();
    let digest = before["placed"]["digest"].clone();
    before["work"] = json!({ "version": before["placed"]["version"], "size": 8, "step": "placing", "done": 0,
        "digest": digest, "fetched": digest, "staged": "Orbit/.gone", "seen": null });
    before["placed"] = json!(null);
    let _ = store.put("placed", &doc.key, &before, Expect::Any).await.unwrap();
    d.pass().await.unwrap();
    let status = d.status().await;
    assert_eq!((status.folders[0].placed, status.folders[0].files.len()), (1, 0), "{status:?}");
    assert_eq!(d.server.kept_reads().len(), 1);
}

#[tokio::test]
async fn a_file_of_no_known_size_is_not_placed_empty() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    let mut kept = d.host.kept_offline(Some("ada"), None).await.unwrap().items.remove(0);
    kept.files[0].size_bytes = None;
    let target = &d.targets()[0];
    let left = palantarr_plugin_device_sync::pass::unplaced(target, &[kept]);
    assert!(left.len() == 1 && left[0].1.contains("size isn't known"), "{left:?}");
}

#[tokio::test]
async fn one_pass_at_a_time() {
    let d = Device::new().await;
    d.keep(title("1", "Orbit", "orbit.mkv", "v1"), b"film one");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let _ = d.host.store().put("state", "turn", &(now + 30), Expect::Any).await.unwrap();
    d.pass().await.unwrap();
    assert_eq!(d.files(), [""; 0], "another is being made");
    let said = d.pass_for(Duration::from_secs(1)).retry(&d.targets()).await;
    assert!(said.unwrap_err().to_string().contains("being synced"), "and a retry says so");
    let _ = d.host.store().put("state", "turn", &(now - 1), Expect::Any).await.unwrap();
    d.pass().await.unwrap();
    assert_eq!(d.files(), ["Orbit/orbit.mkv"], "one cut short doesn't stop them for good");
}

#[tokio::test]
async fn a_folder_that_hangs_is_said_and_left_as_it_is() {
    let d = Device::new().await;
    d.keep(title("orbit", "Orbit Racer", "orbit.bin", "v1"), b"one");
    d.pass().await.unwrap();
    let folder = d.targets()[0].folder.clone();
    // A share whose machine went away: nothing that touches it returns.
    let hung = palantarr_sdk::testing::Hung::at(d.dir.path()).await;
    let last = d.pass().await.unwrap();
    let status = d.status().await;
    assert!(last.folders[&folder].contains("isn't answering"), "{last:?}");
    let shown = &status.folders[0];
    assert!(shown.placed == 1 && shown.error.as_ref().unwrap().contains("isn't answering"), "{shown:?}");
    assert!(!status.outcome().ok);
    hung.back().await;
    assert_eq!(d.pass().await.unwrap().folders, [].into(), "it goes on once the folder is back");
    assert!(d.status().await.outcome().ok);
}
