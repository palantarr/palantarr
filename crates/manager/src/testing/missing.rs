//! What becomes of a title whose file is deleted by hand, for each manager
//! to be held to.

use std::path::PathBuf;

use palantarr_sdk::HistoryEntry;

use super::replacing::Shelf;
use crate::{Collection, Config, Graded, Keyed, MISSING, Requestable, Scans, Shelved, Title, needing_search};

/// Whether history says a file is gone, how many times.
async fn said_gone() -> usize {
    let said = Collection::<HistoryEntry>::default().list().await.expect("history");
    said.iter().filter(|h| h.details.as_deref().is_some_and(|d| d.starts_with("Its file is gone"))).count()
}

/// The first of `titles`' files deleted by hand: it's missing, said once,
/// and neither searched for nor imported from a `download` waiting with its
/// name, until its file is back, or it's asked for. Then the library found
/// empty: nothing's taken as deleted.
pub async fn a_file_deleted_is_missing_and_not_fetched_again<M: Scans<Title: Graded>>(
    shelf: &Shelf,
    manager: &M,
    cfg: &Config<M>,
    titles: [M::Title; 2],
    download: &str,
) {
    let library = PathBuf::from(shelf.library());
    let ids = titles.each_ref().map(|t| t.key().to_owned());
    let files = titles.each_ref().map(|t| library.join(t.file().expect("a title with a file")));
    for (title, file) in titles.iter().zip(&files) {
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        std::fs::write(file, title.key()).expect("a file");
        manager.titles().put(title).await.expect("kept");
    }
    let scan = async || manager.scan_library_with(cfg).await.expect("scanned");
    let first = async || manager.titles().get(&ids[0]).await.expect("read").expect("still kept");
    assert_eq!((scan().await.missing, first().await.has_file()), (0, true));

    std::fs::remove_file(&files[0]).expect("deleted");
    shelf.download(download);
    for found in [1, 0] {
        let summary = scan().await;
        assert_eq!((summary.missing, summary.failures.as_slice()), (found, [].as_slice()), "{summary:?}");
        assert_eq!((summary.imported_downloads, summary.total), (0, 2), "{summary:?}");
        let gone = first().await;
        assert_eq!((gone.status(), gone.has_file(), gone.to_item().available), (MISSING, false, false));
        assert!(gone.monitored(), "it's still monitored: only its search stops");
        let searched = manager.titles().query(&needing_search()).await.expect("read");
        assert!(!searched.iter().any(|t| t.key() == ids[0]), "searched for again");
        assert_eq!(said_gone().await, 1);
    }

    // Where it was can't be looked at (no file has such a name): said.
    let was = first().await.missing().expect("missing").path.clone();
    let missing_at = async |path: &str| {
        let mut title = first().await;
        title.file_gone(path);
        manager.titles().put(&title).await.expect("kept");
    };
    missing_at("a\0file").await;
    let summary = scan().await;
    assert!(matches!(summary.failures.as_slice(), [why] if why.contains("whether it's back")), "{summary:?}");
    assert!(first().await.missing().is_some(), "it's still missing");
    missing_at(&was).await;

    // Back where it was: its own again.
    std::fs::write(&files[0], &ids[0]).expect("put back");
    scan().await;
    let back = first().await;
    assert_eq!((back.has_file(), back.missing(), back.to_item().available), (true, None, true));

    // Gone again, and asked for.
    std::fs::remove_file(&files[0]).expect("deleted");
    scan().await;
    let mut asked = first().await;
    asked.want();
    manager.titles().put(&asked).await.expect("kept");
    let summary = scan().await;
    assert_eq!((summary.missing, summary.imported_downloads), (0, 1), "{summary:?}");
    assert!(first().await.has_file(), "what's waiting is taken once it's asked for");

    // The library's disk not there: its folder is, and nothing in it.
    std::fs::remove_dir_all(&library).expect("gone");
    std::fs::create_dir_all(&library).expect("an empty folder");
    let summary = scan().await;
    assert!(summary.failures.iter().any(|f| f.contains("is its disk there?")), "{summary:?}");
    assert_eq!(summary.missing, 0);
    assert!(first().await.has_file(), "taken as deleted");
}
