//! What becomes of a file that can't be whole, for each manager to be held
//! to.

use std::path::Path;

use palantarr_sdk::{Item, LibraryQuery};
use serde_json::json;

use crate::{Config, Scans, broken};

/// A zip, which every media type's file may be by its first bytes.
fn whole() -> Vec<u8> {
    palantarr_probe::testing::zip(&[palantarr_probe::testing::In("a.txt", b"made up", false)])
}

/// The first of `files` (relative to `cfg`'s library, each a title's
/// `manager` keeps or finds) is cut short: its title says so, and stands as
/// the other does, the scan counts it and the check names it, each time;
/// it's where it was. Put right, or gone, nothing says so any more.
pub async fn a_file_that_cant_be_whole_is_marked_and_left<M: Scans>(manager: &M, cfg: &Config<M>, files: [&str; 2]) {
    let at = |file: &str| Path::new(&cfg.library_root).join(file);
    let cut = whole()[..40].to_vec();
    for (file, bytes) in files.iter().zip([cut.clone(), whole()]) {
        std::fs::create_dir_all(at(file).parent().expect("a folder")).expect("a folder");
        std::fs::write(at(file), bytes).expect("a file");
    }
    let scan = async || manager.scan_library_with(cfg).await.expect("scanned");
    let item = async |file: &str| {
        let kept = manager.library_with(cfg, LibraryQuery::default()).await.expect("a library");
        kept.into_iter().find(|i: &Item| i.files.iter().any(|f| f.name == file)).expect("a title with it")
    };
    for _ in 0..2 {
        let summary = scan().await;
        assert!(matches!(summary.broken.as_slice(), [said] if said.starts_with(files[0])), "{summary:?}");
        let outcome = summary.outcome(&M::SCANNING);
        assert!(outcome.message.contains("1 file(s) can't be whole."), "{outcome:?}");
        assert!(outcome.ok, "it fails no scan: {outcome:?}");
        let (its, other) = (item(files[0]).await, item(files[1]).await);
        assert_eq!(its.fields.get(broken::FIELD), Some(&json!(["No index"])));
        assert_eq!(other.fields.get(broken::FIELD), None);
        assert_eq!((its.available, its.fields.get("status")), (other.available, other.fields.get("status")));
        let alone = manager.item_with(cfg, &its.media_type, &its.id).await.expect("read").expect("kept");
        assert_eq!(alone.fields.get(broken::FIELD), its.fields.get(broken::FIELD));
        let checked = broken::check().await.expect("checked");
        assert!(!checked.ok && checked.message.contains(files[0]), "{checked:?}");
        assert_eq!(std::fs::read(at(files[0])).expect("still there"), cut);
    }
    std::fs::write(at(files[0]), whole()).expect("put right");
    assert!(scan().await.broken.is_empty());
    assert_eq!(item(files[0]).await.fields.get(broken::FIELD), None);
    assert!(broken::check().await.expect("checked").ok);

    std::fs::write(at(files[0]), cut).expect("cut again");
    assert_eq!(scan().await.broken.len(), 1);
    std::fs::remove_file(at(files[0])).expect("deleted");
    assert!(scan().await.broken.is_empty(), "gone, it's missing, not broken");
}
