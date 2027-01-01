#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A file imported where one is already, on the default template.

use std::path::PathBuf;

use palantarr_manager::testing::{
    broken, covers, missing, moving,
    replacing::{self, Shelf},
    reviewing, with_quality,
};
use palantarr_manager::{Described, Imports, ScanSummary, Scans};
use palantarr_plugin_palantarr_movies::{MovieRecord, Movies, MoviesConfig};
use palantarr_sdk::{Candidate, Download, runtime::PluginError};

fn config(shelf: &Shelf) -> MoviesConfig {
    MoviesConfig {
        library_root: shelf.library(),
        downloads_root: shelf.downloads(),
        recycle_dir: shelf.recycle(),
        ..MoviesConfig::default()
    }
}

fn wanted(id: &str) -> MovieRecord {
    MovieRecord {
        id: id.into(),
        about: Described { title: "Kestrel".into(), year: Some(1998), ..Default::default() },
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    }
}

/// Imports `file` for the film `id`: where it went.
async fn import(cfg: &MoviesConfig, id: &str, file: PathBuf) -> Result<String, PluginError> {
    let plugin = Movies::default();
    let rec = plugin.movies.get(id).await?.unwrap_or_else(|| wanted(id));
    Ok(plugin.import_file_with(cfg, &file, rec).await?.file_path.unwrap())
}

/// Wants the title `a`, and scans.
async fn scan(cfg: &MoviesConfig) -> ScanSummary {
    let plugin = Movies::default();
    if plugin.movies.get("a").await.unwrap().is_none() {
        plugin.movies.put(&wanted("a")).await.unwrap();
    }
    plugin.scan_library_with(cfg).await.unwrap()
}

const OLD: &str = "Kestrel.1998.1080p.WEB-DL.x264-ONE.mkv";
const NEW: &str = "Kestrel.1998.1080p.WEB-DL.x264-TWO.mkv";
/// Below the cutoff, as what's worse than it is.
const BETTER: &str = "Kestrel.1998.720p.WEB-DL.x264-ONE.mkv";
const WORSE: [&str; 2] = ["Kestrel.1998.480p.DVDRip.x264-TWO.mkv", "Kestrel.1998.HDTV.720p.x264-TWO.mkv"];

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
async fn two_films_of_one_name_do_not_replace_each_other() {
    with_quality(async {
        let shelf = Shelf::new("one-name");
        let cfg = config(&shelf);
        let (a, b) = (async |f| import(&cfg, "a", f).await, async |f| import(&cfg, "b", f).await);
        replacing::another_titles_file_stays(&shelf, (OLD, a), (NEW, b)).await;
    })
    .await;
}

#[tokio::test]
async fn a_scan_does_not_replace_a_better_file() {
    with_quality(async {
        let shelf = Shelf::new("scan-worse");
        let cfg = config(&shelf);
        let import = async |f| import(&cfg, "a", f).await;
        replacing::a_scan_keeps_what_is_held(&shelf, BETTER, WORSE[1], import, async || scan(&cfg).await).await;
    })
    .await;
}

/// The better one between the others by name.
#[tokio::test]
async fn two_downloads_of_one_title_settle_on_the_better() {
    with_quality(async {
        let shelf = Shelf::new("scan-both");
        let cfg = config(&shelf);
        let files = [WORSE[0], BETTER, WORSE[1]];
        replacing::scans_settle_on(&shelf, BETTER, &files, async || scan(&cfg).await).await;
    })
    .await;
}

#[tokio::test]
async fn a_scan_still_upgrades_a_worse_file() {
    with_quality(async {
        let shelf = Shelf::new("scan-better");
        let cfg = config(&shelf);
        let import = async |f| import(&cfg, "a", f).await;
        replacing::a_scan_upgrades(&shelf, WORSE[1], BETTER, import, async || scan(&cfg).await).await;
    })
    .await;
}

/// The best one can't be put in the library: it's said, and the next best
/// is taken.
#[tokio::test]
async fn a_download_that_cannot_be_imported_leaves_the_next_best() {
    with_quality(async {
        let shelf = Shelf::new("scan-next");
        let cfg = config(&shelf);
        for name in [WORSE[0], WORSE[1], BETTER] {
            shelf.download(name);
        }
        let in_its_way = PathBuf::from(shelf.library()).join("Kestrel (1998)/Kestrel (1998) [WEB-DL 720p].mkv");
        std::fs::create_dir_all(in_its_way).unwrap();
        let said = scan(&cfg).await;
        assert_eq!(said.failures.len(), 1, "{said:?}");
        assert!(said.failures[0].contains(BETTER), "{said:?}");
        assert_eq!(shelf.shelved(), [WORSE[1]]);
    })
    .await;
}

#[tokio::test]
async fn a_worse_file_a_person_picks_stays() {
    with_quality(async {
        let shelf = Shelf::new("picked");
        let cfg = config(&shelf);
        let plugin = Movies::default();
        plugin.movies.put(&wanted("a")).await.unwrap();
        let picked =
            Candidate { media_type: "movie".into(), title: "Kestrel".into(), year: Some(1998), ..Default::default() };
        let import = async |d: Download| {
            plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
        };
        replacing::a_persons_pick_stays(&shelf, BETTER, WORSE[0], picked, import, async || scan(&cfg).await).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_imported_where_anothers_was_is_its_own() {
    with_quality(async {
        let shelf = Shelf::new("anothers-place");
        let about = Described { title: "Night Ferry".into(), ..Default::default() };
        let other = MovieRecord { about, status: "owned".into(), ..wanted("other") };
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
        let (plugin, cfg) = (Movies::default(), config(&shelf));
        missing::a_file_deleted_is_missing_and_not_fetched_again(
            &shelf,
            &plugin,
            &cfg,
            two(),
            "Kestrel.1080p.WEB-DL.x264-ONE.mkv",
        )
        .await;
    })
    .await;
}

/// Two films, each with a file.
fn two() -> [MovieRecord; 2] {
    ["Kestrel", "Night Ferry"].map(|title| MovieRecord {
        about: Described { title: title.into(), year: Some(1998), ..Default::default() },
        file_path: Some(format!("{title} (1998)/{title} (1998).mkv")),
        status: "owned".into(),
        ..wanted(&title.to_lowercase().replace(' ', "-"))
    })
}

/// Wants two films called Kestrel: `a` of 1998, `b` of 2011.
async fn want_two(plugin: &Movies) {
    for (id, year) in [("a", 1998), ("b", 2011)] {
        let about = Described { title: "Kestrel".into(), year: Some(year), ..Default::default() };
        plugin.movies.put(&MovieRecord { about, ..wanted(id) }).await.unwrap();
    }
}

/// Whether `a` and `b` each have a file.
async fn have(plugin: &Movies) -> [bool; 2] {
    let has = async |id: &str| plugin.movies.get(id).await.unwrap().unwrap().file_path.is_some();
    [has("a").await, has("b").await]
}

const YEARLESS: &str = "Kestrel.1080p.WEB-DL.x264-ONE.mkv";

/// Finished download `file`, `picked` by a person or not.
fn finished(file: &std::path::Path, picked: Option<Candidate>) -> Download {
    Download {
        title: file.file_stem().unwrap().to_string_lossy().into_owned(),
        status: "completed".into(),
        path: Some(file.to_string_lossy().into_owned()),
        identified: picked,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_download_either_of_two_films_may_be_is_a_persons_to_pick() {
    let (server, reviewed) = reviewing().await;
    let task = async {
        let shelf = Shelf::new("either");
        let (plugin, cfg) = (Movies::default(), config(&shelf));
        want_two(&plugin).await;
        let file = shelf.download(YEARLESS);

        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.held, summary.imported_downloads), (1, 0), "{summary:?}");
        assert!(plugin.import_finished(&cfg, &finished(&file, None)).await.unwrap().is_none());
        assert_eq!(have(&plugin).await, [false, false]);
        let asked = reviewed.lock().unwrap().clone();
        for review in &asked {
            let years: Vec<_> = review.candidates.iter().map(|c| c.year).collect();
            assert_eq!(years, [Some(1998), Some(2011)], "{review:?}");
        }
        assert_eq!(asked.len(), 2, "by the scan, and as its client finished it");

        // Picked, it's that one's; and it isn't the other's while it seeds.
        let picked = asked[0].candidates[1].clone();
        plugin.import_finished(&cfg, &finished(&file, Some(picked))).await.unwrap().unwrap();
        assert_eq!(have(&plugin).await, [false, true]);
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(have(&plugin).await, [false, true], "one file, imported for both");
        assert_eq!(reviewed.lock().unwrap().len(), 2, "asked again of what was answered");
    };
    server.within(task).await;
}

#[tokio::test]
async fn with_nobody_to_ask_a_download_of_either_of_two_films_is_left_and_said() {
    with_quality(async {
        let shelf = Shelf::new("nobody");
        let (plugin, cfg) = (Movies::default(), config(&shelf));
        want_two(&plugin).await;
        shelf.download(YEARLESS);
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(have(&plugin).await, [false, false]);
        assert!(summary.skipped.iter().any(|s| s.contains("Kestrel (1998) or Kestrel (2011)")), "{summary:?}");
    })
    .await;
}

/// The one grabbed as this release; else, one here already, the other.
#[tokio::test]
async fn what_else_is_known_of_a_download_picks_between_two_films() {
    with_quality(async {
        let shelf = Shelf::new("known");
        let (plugin, cfg) = (Movies::default(), config(&shelf));
        want_two(&plugin).await;
        let mut b = plugin.movies.get("b").await.unwrap().unwrap();
        b.grabs.grabbed(YEARLESS.trim_end_matches(".mkv"));
        plugin.movies.put(&b).await.unwrap();
        shelf.download(YEARLESS);
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(have(&plugin).await, [false, true]);

        shelf.download("Kestrel.1080p.BluRay.x264-ANOTHER.mkv");
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(have(&plugin).await, [true, true]);
    })
    .await;
}

#[tokio::test]
async fn nothing_empties_the_recycle_folder() {
    with_quality(async {
        let shelf = Shelf::new("recycled-stays");
        replacing::what_was_recycled_stays(&shelf, async || scan(&config(&shelf)).await).await;
    })
    .await;
}

/// One of two films got in the scan leaves the other as what a file saying
/// no year is: in that scan, not the next.
#[tokio::test]
async fn a_file_either_film_may_be_is_the_others_once_one_is_in() {
    with_quality(async {
        let shelf = Shelf::new("once-one-is-in");
        let (plugin, cfg) = (Movies::default(), config(&shelf));
        want_two(&plugin).await;
        shelf.download("Kestrel.2011.1080p.BluRay.x264-ONE.mkv");
        shelf.download("Kestrel.720p.HDTV.x264-TWO.mkv");
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.imported_downloads, 2, "{summary:?}");
        assert_eq!(have(&plugin).await, [true, true]);
    })
    .await;
}

#[tokio::test]
async fn a_file_renamed_in_case_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("renamed-in-case");
        moving::a_file_renamed_in_case_is_still_its_own(&shelf, &Movies::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_another_title_holds_is_never_recycled() {
    with_quality(async {
        let holds = |id: &str| MovieRecord { file_path: Some("Kestrel.mkv".into()), ..wanted(id) };
        let titles = [holds("a"), holds("b")];
        replacing::a_file_another_title_holds_is_never_recycled(&Shelf::new("held"), titles, "KESTREL.mkv").await;
    })
    .await;
}

#[tokio::test]
async fn a_file_that_cant_be_whole_is_marked_and_left() {
    with_quality(async {
        let shelf = Shelf::new("broken");
        let (plugin, cfg) = (Movies::default(), config(&shelf));
        for title in two() {
            plugin.movies.put(&title).await.unwrap();
        }
        broken::a_file_that_cant_be_whole_is_marked_and_left(
            &plugin,
            &cfg,
            ["Kestrel (1998)/Kestrel (1998).mkv", "Night Ferry (1998)/Night Ferry (1998).mkv"],
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn a_scanned_film_with_no_cover_is_asked_for_once() {
    let shelf = Shelf::new("covers");
    let files = ["Kestrel (1998)/Kestrel (1998).mkv", "Kestrel (1998)/poster.jpg"];
    covers::a_scanned_title_with_no_cover_is_asked_for_once(&Movies::default(), &config(&shelf), files).await;
}

#[tokio::test]
async fn what_stops_a_films_cover_is_in_its_history() {
    let shelf = Shelf::new("covers-stopped");
    let file = "Kestrel (1998)/Kestrel (1998).mkv";
    covers::what_stops_a_cover_is_in_its_titles_history(&Movies::default(), &config(&shelf), file).await;
}
