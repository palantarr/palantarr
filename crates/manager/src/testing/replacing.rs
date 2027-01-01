//! What every manager's import keeps to when a file is at its place
//! already, for each to be held to on its default template: nothing lost
//! that isn't in the recycle folder, and why it wasn't replaced said.

use std::path::PathBuf;

use palantarr_sdk::{HistoryEntry, runtime::PluginError, testing::TempDir};

use crate::{Collection, Fetched, History, Keyed, ScanSummary, Shelved, Shelves};

/// A manager's folders, in a temporary one.
pub struct Shelf {
    tmp: TempDir,
}

impl Shelf {
    /// Its library and downloads folders made; not its recycle folder.
    pub fn new(what: &str) -> Self {
        let shelf = Self { tmp: TempDir::new(what) };
        for folder in [shelf.library(), shelf.downloads()] {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        shelf
    }

    pub fn library(&self) -> String {
        self.folder("library")
    }

    pub fn downloads(&self) -> String {
        self.folder("downloads")
    }

    pub fn recycle(&self) -> String {
        self.folder("recycle")
    }

    fn folder(&self, name: &str) -> String {
        self.tmp.path().join(name).to_string_lossy().into_owned()
    }

    /// A finished download called `name`, its name its bytes.
    pub fn download(&self, name: &str) -> PathBuf {
        let file = self.tmp.path().join("downloads").join(name);
        std::fs::write(&file, name).expect("a download");
        file
    }

    /// The bytes of each file under `folder`, sorted.
    fn held(folder: &str) -> Vec<String> {
        let files = palantarr_file_ops::files_under(&PathBuf::from(folder), 8);
        // A games library's gamelist isn't a title's file.
        let titles = files.iter().filter(|f| !f.ends_with("gamelist.xml"));
        let mut held: Vec<String> = titles.map(|f| std::fs::read_to_string(f).expect("a file of text")).collect();
        held.sort();
        held
    }

    /// The bytes of each file in the library.
    pub fn shelved(&self) -> Vec<String> {
        Self::held(&self.library())
    }

    /// The bytes of each file recycled.
    pub fn recycled(&self) -> Vec<String> {
        Self::held(&self.recycle())
    }
}

/// What history says, the newest first.
async fn history() -> Vec<HistoryEntry> {
    let mut said = Collection::<HistoryEntry>::default().list().await.expect("history");
    said.sort_by(|a, b| (b.at, b.key()).cmp(&(a.at, a.key())));
    said
}

/// `old` imported, then `new` for the same title: where the old one was,
/// the old one recycled, and history says so.
pub async fn an_upgrade_recycles(
    shelf: &Shelf,
    old: &str,
    new: &str,
    import: impl AsyncFn(PathBuf) -> Result<String, PluginError>,
) {
    let had = import(shelf.download(old)).await.expect("imported");
    let now = import(shelf.download(new)).await.expect("imported over it");
    assert_eq!(had, now, "this is for a name that stays the same");
    assert_eq!(shelf.shelved(), [new]);
    assert_eq!(shelf.recycled(), [old], "the replaced file isn't in the recycle folder");
    let said = history().await;
    assert!(said.iter().any(|h| h.details.as_deref().is_some_and(|d| d.contains("recycled to"))), "{said:?}");
}

/// `old` imported, then `new` for the same title with a recycle folder
/// nothing can be put in: refused, the old one still there, and history
/// says why.
pub async fn one_that_cannot_be_recycled_stays(
    shelf: &Shelf,
    old: &str,
    new: &str,
    import: impl AsyncFn(PathBuf) -> Result<String, PluginError>,
) {
    import(shelf.download(old)).await.expect("imported");
    std::fs::write(shelf.recycle(), "a file, not a folder").expect("in its way");
    let refused = import(shelf.download(new)).await.expect_err("refused").to_string();
    assert!(refused.contains("recycle"), "{refused}");
    assert_eq!(shelf.shelved(), [old]);
    let said = history().await;
    let failed = said.iter().find(|h| h.event_type == "failed").expect("said in history");
    assert!(failed.details.as_deref().is_some_and(|d| d.contains("recycleDir")), "no way forward: {failed:?}");

    std::fs::remove_file(shelf.recycle()).expect("out of its way");
    import(shelf.download(new)).await.expect("imported once it can be");
    assert_eq!((shelf.shelved(), shelf.recycled()), (vec![new.to_owned()], vec![old.to_owned()]));
}

/// `name` imported, and again, twice: nothing recycled, nothing left
/// beside it, and history says once that it was there.
pub async fn the_same_file_again_changes_nothing(
    shelf: &Shelf,
    name: &str,
    import: impl AsyncFn(PathBuf) -> Result<String, PluginError>,
) {
    let file = shelf.download(name);
    let had = import(file.clone()).await.expect("imported");
    for _ in 0..2 {
        assert_eq!(import(file.clone()).await.expect("imported again"), had);
    }
    assert_eq!(shelf.shelved(), [name]);
    assert!(shelf.recycled().is_empty(), "{:?}", shelf.recycled());
    let said = history().await;
    let again = said.iter().filter(|h| h.details.as_deref().is_some_and(|d| d.starts_with("Already in place")));
    assert_eq!(again.count(), 1, "{said:?}");
}

/// `name` imported for a title, then `other` for another whose file would
/// have the same name: refused, the first's still there, and history says
/// whose it is.
pub async fn another_titles_file_stays(
    shelf: &Shelf,
    (name, import): (&str, impl AsyncFn(PathBuf) -> Result<String, PluginError>),
    (other, import_other): (&str, impl AsyncFn(PathBuf) -> Result<String, PluginError>),
) {
    let had = import(shelf.download(name)).await.expect("imported");
    let refused = import_other(shelf.download(other)).await.expect_err("refused").to_string();
    assert!(refused.contains(&had) && refused.contains("renameTemplate"), "{refused}");
    assert_eq!(shelf.shelved(), [name]);
    assert!(shelf.recycled().is_empty(), "{:?}", shelf.recycled());
    let said = history().await;
    assert!(said.iter().any(|h| h.event_type == "failed"), "{said:?}");
}

/// Scans `times`: the library and the recycle folder the same after each
/// as after the first, and history no longer. What the last one said.
async fn settled(shelf: &Shelf, times: usize, scan: impl AsyncFn() -> ScanSummary) -> ScanSummary {
    let mut summary = scan().await;
    let first = (shelf.shelved(), shelf.recycled(), history().await.len());
    for _ in 1..times {
        summary = scan().await;
        assert_eq!((shelf.shelved(), shelf.recycled(), history().await.len()), first, "{summary:?}");
    }
    assert!(summary.failures.is_empty(), "{summary:?}");
    summary
}

/// `held` imported, then `worse` waiting for the same title: scans leave
/// it be, and say why.
pub async fn a_scan_keeps_what_is_held(
    shelf: &Shelf,
    held: &str,
    worse: &str,
    import: impl AsyncFn(PathBuf) -> Result<String, PluginError>,
    scan: impl AsyncFn() -> ScanSummary,
) {
    import(shelf.download(held)).await.expect("imported");
    shelf.download(worse);
    let said = settled(shelf, 3, scan).await;
    assert_eq!(shelf.shelved(), [held], "{said:?}");
    assert!(shelf.recycled().is_empty(), "{:?}", shelf.recycled());
    assert_eq!(said.imported_downloads, 0, "{said:?}");
    assert!(said.skipped.iter().any(|s| s.contains(worse)), "not said: {said:?}");
}

/// `files` waiting for a wanted title: the first scan takes `best`, and
/// the next change nothing.
pub async fn scans_settle_on(shelf: &Shelf, best: &str, files: &[&str], scan: impl AsyncFn() -> ScanSummary) {
    for name in files {
        shelf.download(name);
    }
    let said = settled(shelf, 3, scan).await;
    assert_eq!(shelf.shelved(), [best], "{said:?}");
    assert!(shelf.recycled().is_empty(), "{:?}", shelf.recycled());
}

/// `held` imported, then `better` waiting for the same title: a scan puts
/// it in its place, `held` recycled, and the next change nothing.
pub async fn a_scan_upgrades(
    shelf: &Shelf,
    held: &str,
    better: &str,
    import: impl AsyncFn(PathBuf) -> Result<String, PluginError>,
    scan: impl AsyncFn() -> ScanSummary,
) {
    import(shelf.download(held)).await.expect("imported");
    shelf.download(better);
    let said = settled(shelf, 3, scan).await;
    assert_eq!((shelf.shelved(), shelf.recycled()), (vec![better.to_owned()], vec![held.to_owned()]), "{said:?}");
}

/// `better`'s download, finished, imported; then `worse`, by a person who
/// says it's `picked`: scans leave it, the better one still waiting.
pub async fn a_persons_pick_stays(
    shelf: &Shelf,
    better: &str,
    worse: &str,
    picked: palantarr_sdk::Candidate,
    import: impl AsyncFn(palantarr_sdk::Download),
    scan: impl AsyncFn() -> crate::ScanSummary,
) {
    let of = |name: &str, identified| palantarr_sdk::Download {
        id: name.into(),
        title: name.into(),
        status: "completed".into(),
        path: Some(shelf.download(name).to_string_lossy().into_owned()),
        identified,
        ..Default::default()
    };
    import(of(better, None)).await;
    assert_eq!(shelf.shelved(), [better]);
    import(of(worse, Some(picked))).await;
    assert_eq!(shelf.shelved(), [worse]);
    for _ in 0..2 {
        let said = scan().await;
        assert_eq!(shelf.shelved(), [worse], "{said:?}");
        assert!(said.skipped.iter().any(|s| s.contains(better) && s.contains("picked by a person")), "{said:?}");
    }
}

/// A file recycled long ago, still there after scans: nothing but its owner
/// empties the recycle folder.
pub async fn what_was_recycled_stays(shelf: &Shelf, scan: impl AsyncFn() -> ScanSummary) {
    let old = PathBuf::from(shelf.recycle()).join("old");
    std::fs::create_dir_all(shelf.recycle()).expect("a folder");
    std::fs::write(&old, "old").expect("a file");
    let years_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(5 * 365 * 24 * 60 * 60);
    let file = std::fs::File::options().write(true).open(&old).expect("the file");
    file.set_modified(years_ago).expect("dated");
    drop(file);
    for _ in 0..2 {
        let said = scan().await;
        assert_eq!(shelf.recycled(), ["old"], "{said:?}");
    }
}

/// Whatever had two titles hold one file: neither has it recycled, replaced
/// or removed, till only one does. `titles`' files are one, which `spelled`
/// calls it too, differing in its case at most.
pub async fn a_file_another_title_holds_is_never_recycled<T: Shelved + Fetched>(
    shelf: &Shelf,
    titles: [T; 2],
    spelled: &str,
) {
    let (kept, history) = (Collection::<T>::default(), History::default());
    let (root, bin) = (shelf.library(), shelf.recycle());
    let shelves = Shelves { library_root: &root, recycle_dir: &bin };
    let file = titles[0].held().remove(0);
    let at = PathBuf::from(&root).join(&file);
    std::fs::create_dir_all(at.parent().expect("a folder")).expect("a folder");
    std::fs::write(&at, "held").expect("a file");
    for title in &titles {
        kept.put(title).await.expect("kept");
    }
    // The other's spelling of it counts where the disk takes it for the same.
    let theirs = if PathBuf::from(&root).join(spelled).is_file() { spelled } else { &file };

    kept.recycle_replaced(&history, shelves, &titles[1], theirs, "new").await;
    let removed = kept.recycle(shelves, titles[1].key(), vec![theirs.to_owned()]).await.expect("answered");
    assert_eq!((removed, shelf.shelved(), shelf.recycled()), (vec![], vec!["held".to_owned()], vec![]));
    let said = self::history().await;
    assert!(said.iter().any(|h| h.details.as_deref().is_some_and(|d| d.contains(titles[0].key()))), "{said:?}");

    kept.delete(titles[0].key()).await.expect("deleted");
    kept.recycle_replaced(&history, shelves, &titles[1], theirs, "new").await;
    assert_eq!((shelf.shelved(), shelf.recycled()), (vec![], vec!["held".to_owned()]));
}
