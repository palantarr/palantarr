//! Whose a library's file is when people move, swap and change files by
//! hand, for each manager that knows a file by its bytes to be held to.

use std::path::PathBuf;

use palantarr_sdk::runtime::PluginError;

use super::replacing::Shelf;
use crate::{Collection, Config, Graded, Keyed, Requestable, Scans, Shelved};

/// Two titles of `manager`'s, each its file kept and scanned: `titles`'
/// files are written with their names as their bytes.
struct Two<'a, M: Scans> {
    manager: &'a M,
    cfg: &'a Config<M>,
    library: PathBuf,
    ids: [String; 2],
    files: [String; 2],
}

impl<'a, M: Scans<Title: Graded>> Two<'a, M> {
    async fn kept(shelf: &Shelf, manager: &'a M, cfg: &'a Config<M>, titles: [M::Title; 2]) -> Self {
        let library = PathBuf::from(shelf.library());
        let files = titles.each_ref().map(|t| t.file().expect("a title with a file").to_owned());
        for (title, file) in titles.iter().zip(&files) {
            let at = library.join(file);
            std::fs::create_dir_all(at.parent().expect("a folder")).expect("a folder");
            std::fs::write(at, format!("{} ", title.key())).expect("a file");
            manager.titles().put(title).await.expect("kept");
        }
        let two = Self { manager, cfg, library, ids: titles.each_ref().map(|t| t.key().to_owned()), files };
        two.scan().await;
        assert_eq!(two.at().await, two.files.clone().map(Some), "each its own to begin with");
        two
    }

    /// Scans twice: the second changes nothing, and there are two titles
    /// after each.
    async fn scan(&self) {
        let mut before = None;
        for _ in 0..2 {
            let said = self.manager.scan_library_with(self.cfg).await.expect("scanned");
            assert_eq!(said.failures, Vec::<String>::new());
            assert_eq!(said.total, 2, "neither merged with the other, nor a third made");
            let now = serde_json::to_value(self.manager.titles().list().await.expect("kept")).expect("records");
            assert!(before.is_none_or(|b| b == now), "a second scan changed something: {now:#}");
            before = Some(now);
        }
    }

    /// Where each title's file is kept as.
    async fn at(&self) -> [Option<String>; 2] {
        let titles = self.manager.titles();
        let of = async |id: &str| titles.get(id).await.expect("read").expect("kept").file().map(str::to_owned);
        [of(&self.ids[0]).await, of(&self.ids[1]).await]
    }

    fn rename(&self, from: &str, to: &str) {
        super::rename(&self.library.join(from), &self.library.join(to)).expect("renamed");
    }
}

/// The first of `titles`' file deleted and the second's moved to its place:
/// it's the second's there, its art too, and the first has neither.
pub async fn a_file_moved_to_anothers_place_is_still_its_own<M: Scans<Title: Graded>>(
    shelf: &Shelf,
    manager: &M,
    cfg: &Config<M>,
    titles: [M::Title; 2],
) {
    let two = Two::kept(shelf, manager, cfg, titles).await;
    let [a, b] = &two.files;
    std::fs::remove_file(two.library.join(a)).expect("deleted");
    two.rename(b, a);
    two.scan().await;
    assert_eq!(two.at().await, [None, Some(a.clone())]);
    let first = manager.titles().get(&two.ids[0]).await.expect("read").expect("kept");
    assert_eq!((first.status(), first.about().art.as_deref()), ("wanted", None));
    let second = manager.titles().get(&two.ids[1]).await.expect("read").expect("kept");
    assert_ne!(second.about().art.as_ref(), Some(b), "its art is where its file was");

    // Its file put back, elsewhere, is its own again.
    std::fs::write(two.library.join(b), format!("{} ", two.ids[0])).expect("a file");
    two.scan().await;
    assert_eq!(two.at().await, [Some(b.clone()), Some(a.clone())]);
}

/// `titles`' two files swap names: each title's goes with it.
pub async fn two_files_swapped_are_each_their_own<M: Scans<Title: Graded>>(
    shelf: &Shelf,
    manager: &M,
    cfg: &Config<M>,
    titles: [M::Title; 2],
) {
    let two = Two::kept(shelf, manager, cfg, titles).await;
    let [a, b] = &two.files;
    two.rename(a, "between");
    two.rename(b, a);
    two.rename("between", b);
    two.scan().await;
    assert_eq!(two.at().await, [Some(b.clone()), Some(a.clone())]);
}

/// The first of `titles`' file renamed in its case alone, on a disk that
/// ignores it or heeds it, is still its own, and no copy of it.
pub async fn a_file_renamed_in_case_is_still_its_own<M: Scans<Title: Graded>>(
    shelf: &Shelf,
    manager: &M,
    cfg: &Config<M>,
    titles: [M::Title; 2],
) {
    let two = Two::kept(shelf, manager, cfg, titles).await;
    let [a, b] = &two.files;
    let (folder, name) = a.rsplit_once('/').map_or(("", a.as_str()), |(folder, name)| (folder, name));
    let to = format!("{folder}/{}", name.to_lowercase());
    let to = to.trim_start_matches('/');
    two.rename(a, to);
    let said = manager.scan_library_with(cfg).await.expect("scanned");
    assert_eq!((said.missing, said.skipped), (0, vec![]));
    two.scan().await;
    assert_eq!(two.at().await, [Some(to.to_owned()), Some(b.clone())]);
    let held = manager.titles().get(&two.ids[0]).await.expect("read").expect("kept").held();
    assert_eq!(held, [to], "it's no copy of itself");
}

/// The first of `titles`' file changed where it is (a patch, a retag) is
/// still its own, and is known by its new bytes when it's moved after.
pub async fn a_file_changed_in_place_is_still_its_own<M: Scans<Title: Graded>>(
    shelf: &Shelf,
    manager: &M,
    cfg: &Config<M>,
    titles: [M::Title; 2],
) {
    let two = Two::kept(shelf, manager, cfg, titles).await;
    let [a, b] = &two.files;
    std::fs::write(two.library.join(a), "changed where it is").expect("changed");
    two.scan().await;
    assert_eq!(two.at().await, two.files.clone().map(Some));

    std::fs::remove_file(two.library.join(b)).expect("deleted");
    two.rename(a, b);
    two.scan().await;
    assert_eq!(two.at().await, [Some(b.clone()), None]);
}

/// `old` imported and deleted by hand, then `new` imported for another
/// title to the same place: each is still a title, and the file is the
/// second's alone. `import` says where the file of the title of an id went.
pub async fn a_file_imported_where_anothers_was_is_its_own<T: Graded>(
    shelf: &Shelf,
    (old, new): (&str, &str),
    mut other: T,
    import: impl AsyncFn(PathBuf) -> Result<String, PluginError>,
) {
    let titles = Collection::<T>::default();
    let place = import(shelf.download(old)).await.expect("imported");
    let imported = titles.list().await.expect("read").remove(0);
    other.filed(place.clone(), None);
    titles.put(&other).await.expect("kept");
    std::fs::remove_file(PathBuf::from(shelf.library()).join(&place)).expect("deleted");

    let again = import(shelf.download(new)).await.expect("imported");
    assert_eq!(again, place);
    let file = async |t: &T| titles.get(t.key()).await.expect("read").expect("still a title").file().map(str::to_owned);
    assert_eq!((file(&imported).await, file(&other).await), (Some(place), None));
}
