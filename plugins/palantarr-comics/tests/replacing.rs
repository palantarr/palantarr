#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A file imported where one is already, on the default template.

use std::path::PathBuf;

use palantarr_manager::testing::{
    broken, missing, moving,
    replacing::{self, Shelf},
    reviewing, with_quality,
};
use palantarr_manager::{Described, Imports, ScanSummary, Scans};
use palantarr_plugin_palantarr_comics::{ComicRecord, Comics, ComicsConfig};
use palantarr_sdk::{Download, runtime::PluginError};

fn config(shelf: &Shelf) -> ComicsConfig {
    ComicsConfig {
        library_root: shelf.library(),
        downloads_root: shelf.downloads(),
        recycle_dir: shelf.recycle(),
        ..ComicsConfig::default()
    }
}

fn wanted(id: &str) -> ComicRecord {
    ComicRecord {
        id: id.into(),
        about: Described { title: "Kestrel".into(), year: Some(1998), ..Default::default() },
        series: "Kestrel".into(),
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    }
}

/// Imports `file` for the comic `id`: where it went.
async fn import(cfg: &ComicsConfig, id: &str, file: PathBuf) -> Result<String, PluginError> {
    let plugin = Comics::default();
    let rec = plugin.comics.get(id).await?.unwrap_or_else(|| wanted(id));
    Ok(plugin.import_file_with(cfg, &file, rec).await?.file_path.unwrap())
}

/// Wants the title `a`, and scans.
async fn scan(cfg: &ComicsConfig) -> ScanSummary {
    let plugin = Comics::default();
    if plugin.comics.get("a").await.unwrap().is_none() {
        plugin.comics.put(&wanted("a")).await.unwrap();
    }
    plugin.scan_library_with(cfg).await.unwrap()
}

const OLD: &str = "Kestrel (1998) (Scan).cbz";
const NEW: &str = "Kestrel (1998) (Digital).cbz";

#[tokio::test]
async fn an_upgrade_to_the_same_name_recycles_the_old_file() {
    with_quality(async {
        let shelf = Shelf::new("same-name");
        replacing::an_upgrade_recycles(&shelf, OLD, NEW, async |f| import(&config(&shelf), "a", f).await).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_that_cannot_be_recycled_is_not_replaced() {
    with_quality(async {
        let shelf = Shelf::new("unrecyclable");
        let import = async |f| import(&config(&shelf), "a", f).await;
        replacing::one_that_cannot_be_recycled_stays(&shelf, OLD, NEW, import).await;
    })
    .await;
}

#[tokio::test]
async fn importing_the_same_file_again_changes_nothing() {
    with_quality(async {
        let shelf = Shelf::new("again");
        let import = async |f| import(&config(&shelf), "a", f).await;
        replacing::the_same_file_again_changes_nothing(&shelf, OLD, import).await;
    })
    .await;
}

#[tokio::test]
async fn two_comics_of_one_name_do_not_replace_each_other() {
    with_quality(async {
        let shelf = Shelf::new("one-name");
        let cfg = config(&shelf);
        let (a, b) = (async |f| import(&cfg, "a", f).await, async |f| import(&cfg, "b", f).await);
        replacing::another_titles_file_stays(&shelf, (OLD, a), (NEW, b)).await;
    })
    .await;
}

/// A comic has no quality to compare: the first of two by name is taken, and
/// stays.
#[tokio::test]
async fn two_downloads_of_one_title_settle_on_the_first() {
    with_quality(async {
        let shelf = Shelf::new("scan-both");
        let cfg = config(&shelf);
        let mut files = [OLD, NEW];
        files.sort_unstable();
        replacing::scans_settle_on(&shelf, files[0], &files, async || scan(&cfg).await).await;
    })
    .await;
}

/// One being fetched again with its file here, by a person's grab.
#[tokio::test]
async fn a_scan_does_not_replace_a_file_held() {
    with_quality(async {
        let shelf = Shelf::new("scan-held");
        let cfg = config(&shelf);
        let import = async |f| import(&cfg, "a", f).await;
        let scan = async || {
            let titles = Comics::default().comics;
            let held = titles.get("a").await.unwrap().unwrap();
            titles.put(&ComicRecord { status: "downloading".into(), ..held }).await.unwrap();
            scan(&cfg).await
        };
        replacing::a_scan_keeps_what_is_held(&shelf, OLD, NEW, import, scan).await;
    })
    .await;
}

/// Of two comics of one name wanted, the one of the year a file says.
#[tokio::test]
async fn a_file_waiting_goes_to_the_comic_of_its_year() {
    with_quality(async {
        let shelf = Shelf::new("its-year");
        shelf.download("Kestrel 001 (2011) (webrip).cbz");
        let plugin = Comics::default();
        for (id, year) in [("a", 1998), ("b", 2011)] {
            let about = Described { year: Some(year), ..wanted(id).about };
            plugin.comics.put(&ComicRecord { about, number: Some("1".into()), ..wanted(id) }).await.unwrap();
        }
        let has = async |id: &str| plugin.comics.get(id).await.unwrap().unwrap().file_path.is_some();
        plugin.scan_library_with(&config(&shelf)).await.unwrap();
        assert_eq!((has("a").await, has("b").await), (false, true));
    })
    .await;
}

/// Two comics hold the same bytes, and one's file is moved: it's that
/// one's still.
#[tokio::test]
async fn a_file_moved_is_still_its_comics_though_another_holds_the_same() {
    with_quality(async {
        let shelf = Shelf::new("moved");
        let library = std::path::PathBuf::from(shelf.library());
        let plugin = Comics::default();
        for (id, year) in [("a", 1998), ("b", 2011)] {
            let rel = format!("Kestrel ({year}).cbz");
            std::fs::write(library.join(&rel), "the same").unwrap();
            let about = Described { year: Some(year), ..wanted(id).about };
            plugin
                .comics
                .put(&ComicRecord { about, file_path: Some(rel), status: "owned".into(), ..wanted(id) })
                .await
                .unwrap();
            let kept = plugin.comics.get(id).await.unwrap().unwrap();
            let sha1 =
                palantarr_manager::hash::hash_file(library.join(kept.file_path.as_ref().unwrap())).await.unwrap().sha1;
            plugin.comics.put(&ComicRecord { sha1: Some(sha1), ..kept }).await.unwrap();
        }
        std::fs::rename(library.join("Kestrel (2011).cbz"), library.join("moved.cbz")).unwrap();
        plugin.scan_library_with(&config(&shelf)).await.unwrap();
        let at = async |id: &str| plugin.comics.get(id).await.unwrap().unwrap().file_path.unwrap();
        assert_eq!((at("a").await, at("b").await), ("Kestrel (1998).cbz".into(), "moved.cbz".into()));
    })
    .await;
}

/// Two titles of other names, each with a file.
fn two() -> [ComicRecord; 2] {
    ["Kestrel", "Night Ferry"].map(|title| ComicRecord {
        about: Described { title: title.into(), art: Some(format!("{title}.cbz")), ..Default::default() },
        series: title.into(),
        file_path: Some(format!("{title}.cbz")),
        status: "owned".into(),
        ..wanted(&title.to_lowercase().replace(' ', "-"))
    })
}

#[tokio::test]
async fn a_file_moved_to_anothers_place_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("a-file-moved-to-an");
        moving::a_file_moved_to_anothers_place_is_still_its_own(&shelf, &Comics::default(), &config(&shelf), two())
            .await;
    })
    .await;
}

#[tokio::test]
async fn two_files_swapped_are_each_their_own() {
    with_quality(async {
        let shelf = Shelf::new("two-files-swapped");
        moving::two_files_swapped_are_each_their_own(&shelf, &Comics::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_changed_in_place_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("a-file-changed-in");
        moving::a_file_changed_in_place_is_still_its_own(&shelf, &Comics::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_imported_where_anothers_was_is_its_own() {
    with_quality(async {
        let shelf = Shelf::new("anothers-place");
        let other = ComicRecord {
            about: Described { title: "Night Ferry".into(), ..Default::default() },
            series: "Night Ferry".into(),
            status: "owned".into(),
            ..wanted("other")
        };
        moving::a_file_imported_where_anothers_was_is_its_own(&shelf, (OLD, NEW), other, async |f| {
            import(&config(&shelf), "a", f).await
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn a_file_deleted_is_missing_and_not_fetched_again() {
    with_quality(async {
        let shelf = Shelf::new("deleted");
        let (plugin, cfg) = (Comics::default(), config(&shelf));
        missing::a_file_deleted_is_missing_and_not_fetched_again(&shelf, &plugin, &cfg, two(), "Kestrel (webrip).cbz")
            .await;
    })
    .await;
}

/// A download, or a file in the library, of another year than the comic of
/// its name: a person's asked, and says it's that one or another.
#[tokio::test]
async fn a_comic_of_another_year_is_a_persons_to_say() {
    let (server, reviewed) = reviewing().await;
    let task = async {
        let shelf = Shelf::new("another-year");
        let (plugin, cfg) = (Comics::default(), config(&shelf));
        plugin.comics.put(&ComicRecord { number: Some("1".into()), ..wanted("a") }).await.unwrap();
        let name = "Kestrel 001 (2011) (webrip).cbz";
        let file = shelf.download(name);
        let years = || -> Vec<Vec<Option<i32>>> {
            reviewed.lock().unwrap().iter().map(|r| r.candidates.iter().map(|c| c.year).collect()).collect()
        };

        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.held, summary.imported_downloads), (0, 0), "{summary:?}");
        let mut asked = years().remove(0);
        asked.sort();
        assert_eq!(asked, [Some(1998), Some(2011)]);

        // In the library, once.
        std::fs::remove_file(&file).unwrap();
        std::fs::write(PathBuf::from(shelf.library()).join(name), name).unwrap();
        for _ in 0..2 {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.held, summary.total), (1, 1), "{summary:?}");
        }
        assert_eq!(years()[1..], [vec![Some(1998), Some(2011)]]);

        // It's another comic.
        let file = shelf.download(name);
        let picked = reviewed.lock().unwrap()[1].candidates[1].clone();
        let d = Download {
            path: Some(file.to_string_lossy().into_owned()),
            status: "completed".into(),
            identified: Some(picked),
            ..Default::default()
        };
        let new = plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
        assert_eq!((new.about.year, new.id == "a"), (Some(2011), false));
    };
    server.within(task).await;
}

#[tokio::test]
async fn nothing_empties_the_recycle_folder() {
    with_quality(async {
        let shelf = Shelf::new("recycled-stays");
        replacing::what_was_recycled_stays(&shelf, async || scan(&config(&shelf)).await).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_renamed_in_case_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("renamed-in-case");
        moving::a_file_renamed_in_case_is_still_its_own(&shelf, &Comics::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_another_title_holds_is_never_recycled() {
    with_quality(async {
        let holds = |id: &str| ComicRecord { file_path: Some("Kestrel.cbz".into()), ..wanted(id) };
        let titles = [holds("a"), holds("b")];
        replacing::a_file_another_title_holds_is_never_recycled(&Shelf::new("held"), titles, "KESTREL.cbz").await;
    })
    .await;
}

#[tokio::test]
async fn a_file_that_cant_be_whole_is_marked_and_left() {
    with_quality(async {
        let shelf = Shelf::new("broken");
        let (plugin, cfg) = (Comics::default(), config(&shelf));
        for title in two() {
            plugin.comics.put(&title).await.unwrap();
        }
        broken::a_file_that_cant_be_whole_is_marked_and_left(&plugin, &cfg, ["Kestrel.cbz", "Night Ferry.cbz"]).await;
    })
    .await;
}
