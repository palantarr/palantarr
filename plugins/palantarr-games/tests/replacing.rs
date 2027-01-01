#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A file imported where one is already, on the default template.

use std::path::PathBuf;

use palantarr_manager::testing::{
    broken, missing, moving,
    replacing::{self, Shelf},
    with_quality,
};
use palantarr_manager::{Described, ScanSummary, Scans};
use palantarr_plugin_palantarr_games::{GameRecord, Games, GamesConfig};
use palantarr_sdk::runtime::PluginError;

fn config(shelf: &Shelf) -> GamesConfig {
    GamesConfig {
        library_root: shelf.library(),
        downloads_root: shelf.downloads(),
        recycle_dir: shelf.recycle(),
        ..GamesConfig::default()
    }
}

fn wanted(id: &str) -> GameRecord {
    GameRecord {
        id: id.into(),
        about: Described { title: "Kestrel".into(), year: Some(1998), ..Default::default() },
        platform: "gba".into(),
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    }
}

/// Imports `file` for the game `id`: where it went.
async fn import(cfg: &GamesConfig, id: &str, file: PathBuf) -> Result<String, PluginError> {
    let plugin = Games::default();
    let rec = plugin.games.get(id).await?.unwrap_or_else(|| wanted(id));
    Ok(plugin.import_file_with(cfg, &file, rec).await?.file_path.unwrap())
}

/// Wants the title `a`, and scans.
async fn scan(cfg: &GamesConfig) -> ScanSummary {
    let plugin = Games::default();
    if plugin.games.get("a").await.unwrap().is_none() {
        plugin.games.put(&wanted("a")).await.unwrap();
    }
    plugin.scan_library_with(cfg).await.unwrap()
}

const OLD: &str = "Kestrel (Europe).gba";
const NEW: &str = "Kestrel (USA).gba";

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

/// Both named without their year, by a template of the admin's.
#[tokio::test]
async fn two_games_of_one_name_do_not_replace_each_other() {
    with_quality(async {
        let shelf = Shelf::new("one-name");
        let cfg = GamesConfig { rename_template: "{platform}/{title}.{ext}".into(), ..config(&shelf) };
        let remake = GameRecord {
            id: "b".into(),
            about: Described { title: "Kestrel".into(), year: Some(2021), ..Default::default() },
            platform: "gba".into(),
            ..Default::default()
        };
        let b = async |f: PathBuf| {
            Ok(Games::default().import_file_with(&cfg, &f, remake.clone()).await?.file_path.unwrap())
        };
        replacing::another_titles_file_stays(&shelf, (OLD, async |f| import(&cfg, "a", f).await), (NEW, b)).await;
    })
    .await;
}

/// A game has no quality to compare: the first of two by name is taken, and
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
            let titles = Games::default().games;
            let held = titles.get("a").await.unwrap().unwrap();
            titles.put(&GameRecord { status: "downloading".into(), ..held }).await.unwrap();
            scan(&cfg).await
        };
        replacing::a_scan_keeps_what_is_held(&shelf, OLD, NEW, import, scan).await;
    })
    .await;
}

#[tokio::test]
async fn a_sequel_waiting_is_not_the_first_game() {
    with_quality(async {
        let shelf = Shelf::new("sequel");
        shelf.download("Kestrel 2 (USA).gba");
        let said = scan(&config(&shelf)).await;
        assert_eq!(said.imported_downloads, 0, "{said:?}");
        assert!(said.skipped[0].contains("no wanted game matches its name"), "{said:?}");
    })
    .await;
}

/// Each game's file is its own, though its bytes are another's too.
#[tokio::test]
async fn two_games_holding_the_same_bytes_keep_their_own_files() {
    with_quality(async {
        let shelf = Shelf::new("same-bytes");
        let cfg = config(&shelf);
        let plugin = Games::default();
        for (id, year) in [("a", 1998), ("b", 2011)] {
            let rel = format!("gba/Kestrel ({year})/Kestrel.gba");
            let file = std::path::Path::new(&shelf.library()).join(&rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "the same").unwrap();
            let about = Described { year: Some(year), ..wanted(id).about };
            let rec = GameRecord { about, file_path: Some(rel), status: "owned".into(), ..wanted(id) };
            plugin.games.put(&rec).await.unwrap();
        }
        for _ in 0..2 {
            let said = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(said.skipped, Vec::<String>::new());
            let kept: Vec<_> = plugin.games.list().await.unwrap().into_iter().map(|g| (g.id, g.file_path)).collect();
            let of = |id: &str, year| (id.to_owned(), Some(format!("gba/Kestrel ({year})/Kestrel.gba")));
            assert_eq!(kept, [of("a", 1998), of("b", 2011)]);
        }
        // One moved is still its own.
        let library = std::path::PathBuf::from(shelf.library());
        std::fs::rename(library.join("gba/Kestrel (2011)/Kestrel.gba"), library.join("gba/moved.gba")).unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        let at = async |id: &str| plugin.games.get(id).await.unwrap().unwrap().file_path.unwrap();
        assert_eq!((at("a").await, at("b").await), ("gba/Kestrel (1998)/Kestrel.gba".into(), "gba/moved.gba".into()));
        // With both gone from their places, one there is its who was nearest.
        std::fs::rename(library.join("gba/moved.gba"), library.join("gba/Kestrel (2011)/Kestrel.gba")).unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        std::fs::create_dir(library.join("gba/Kestrel (2011)/Sorted")).unwrap();
        let to = "gba/Kestrel (2011)/Sorted/Kestrel.gba";
        std::fs::rename(library.join("gba/Kestrel (2011)/Kestrel.gba"), library.join(to)).unwrap();
        std::fs::remove_file(library.join("gba/Kestrel (1998)/Kestrel.gba")).unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(at("b").await, to);
    })
    .await;
}

/// A file waiting that may be either of two wanted games, with nobody to
/// ask: neither's, at any scan, and why is said.
#[tokio::test]
async fn a_file_either_of_two_games_may_be_is_neithers_until_someone_says() {
    with_quality(async {
        let shelf = Shelf::new("either");
        shelf.download("Kestrel (USA).gba");
        let plugin = Games::default();
        for (id, year) in [("a", 1998), ("b", 2011)] {
            let about = Described { year: Some(year), ..wanted(id).about };
            plugin.games.put(&GameRecord { about, ..wanted(id) }).await.unwrap();
        }
        let cfg = config(&shelf);
        for _ in 0..2 {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(summary.imported_downloads, 0, "{summary:?}");
            assert!(summary.skipped.iter().any(|s| s.contains("Kestrel (1998) or Kestrel (2011)")), "{summary:?}");
        }
        assert!(plugin.games.list().await.unwrap().iter().all(|g| g.file_path.is_none()));
    })
    .await;
}

/// Two titles of other names, each with a file.
fn two() -> [GameRecord; 2] {
    ["Kestrel", "Night Ferry"].map(|title| GameRecord {
        about: Described { title: title.into(), art: Some(format!("gba/{title}.gba")), ..Default::default() },
        file_path: Some(format!("gba/{title}.gba")),
        status: "owned".into(),
        ..wanted(&title.to_lowercase().replace(' ', "-"))
    })
}

#[tokio::test]
async fn a_file_moved_to_anothers_place_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("a-file-moved-to-an");
        moving::a_file_moved_to_anothers_place_is_still_its_own(&shelf, &Games::default(), &config(&shelf), two())
            .await;
    })
    .await;
}

#[tokio::test]
async fn two_files_swapped_are_each_their_own() {
    with_quality(async {
        let shelf = Shelf::new("two-files-swapped");
        moving::two_files_swapped_are_each_their_own(&shelf, &Games::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_changed_in_place_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("a-file-changed-in");
        moving::a_file_changed_in_place_is_still_its_own(&shelf, &Games::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_imported_where_anothers_was_is_its_own() {
    with_quality(async {
        let shelf = Shelf::new("anothers-place");
        let other = GameRecord {
            about: Described { title: "Night Ferry".into(), ..Default::default() },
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
        let (plugin, cfg) = (Games::default(), config(&shelf));
        missing::a_file_deleted_is_missing_and_not_fetched_again(&shelf, &plugin, &cfg, two(), "Kestrel (USA).gba")
            .await;
    })
    .await;
}

/// Added by hand with its region in its title, a wanted game is the one a
/// release of any region names; and a file saying one goes to that one.
#[tokio::test]
async fn a_wanted_games_region_is_not_part_of_its_name() {
    with_quality(async {
        let shelf = Shelf::new("region");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        let of = |id: &str, title: &str| {
            let about = Described { title: title.into(), ..Default::default() };
            GameRecord { about, ..wanted(id) }
        };
        plugin.games.put(&of("a", "Kestrel (USA)")).await.unwrap();
        shelf.download("Kestrel (Europe).gba");
        plugin.scan_library_with(&cfg).await.unwrap();
        let has = async |id: &str| plugin.games.get(id).await.unwrap().unwrap().file_path.is_some();
        assert!(has("a").await);

        plugin.games.put(&of("b", "Night Ferry, The (USA)")).await.unwrap();
        plugin.games.put(&of("c", "Night Ferry, The (Japan)")).await.unwrap();
        shelf.download("Night Ferry, The (Japan).gba");
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((has("b").await, has("c").await), (false, true));
    })
    .await;
}

/// Two of one name on two platforms: a file goes to its platform's.
#[tokio::test]
async fn a_file_goes_to_the_game_of_its_platform() {
    with_quality(async {
        let shelf = Shelf::new("platform");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        plugin.games.put(&GameRecord { platform: "snes".into(), ..wanted("a") }).await.unwrap();
        plugin.games.put(&wanted("b")).await.unwrap();
        shelf.download("Kestrel (USA).gba");
        plugin.scan_library_with(&cfg).await.unwrap();
        let has = async |id: &str| plugin.games.get(id).await.unwrap().unwrap().file_path.is_some();
        assert_eq!((has("a").await, has("b").await), (false, true));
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

#[tokio::test]
async fn a_file_renamed_in_case_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("renamed-in-case");
        moving::a_file_renamed_in_case_is_still_its_own(&shelf, &Games::default(), &config(&shelf), two()).await;
    })
    .await;
}

#[tokio::test]
async fn a_file_another_title_holds_is_never_recycled() {
    with_quality(async {
        let holds = |id: &str| GameRecord { file_path: Some("gba/Kestrel.gba".into()), ..wanted(id) };
        let titles = [holds("a"), holds("b")];
        replacing::a_file_another_title_holds_is_never_recycled(&Shelf::new("held"), titles, "gba/KESTREL.gba").await;
    })
    .await;
}

/// Games kept by a scan before their folder said a year: named again with
/// one, and with another, each stays the one game, all it's kept with by its
/// id too.
#[tokio::test]
async fn a_folder_given_another_year_is_still_its_games() {
    with_quality(async {
        let shelf = Shelf::new("another-year");
        let (cfg, plugin) = (config(&shelf), Games::default());
        let folder = |name: &str| PathBuf::from(shelf.library()).join("gba").join(name);
        for copy in ["a", "b"] {
            std::fs::create_dir_all(folder("Orbit Racer").join(copy)).unwrap();
            std::fs::write(folder("Orbit Racer").join(copy).join("Orbit Racer.gba"), copy).unwrap();
        }
        plugin.scan_library_with(&cfg).await.unwrap();
        let first = plugin.games.list().await.unwrap().remove(0);
        assert_eq!((first.id.as_str(), first.files.len()), ("gba-orbit-racer", 1));

        let names = ["Orbit Racer", "Orbit Racer (1998)", "Orbit Racer (2001)", "Orbit Racer"];
        for (from, to) in names.iter().zip(&names[1..]) {
            std::fs::rename(folder(from), folder(to)).unwrap();
            // Its other copy is the likelier now.
            if *to == "Orbit Racer (2001)" {
                std::fs::rename(folder(to).join("a"), folder(to).join("z")).unwrap();
            }
            for _ in 0..2 {
                plugin.scan_library_with(&cfg).await.unwrap();
                let kept = plugin.games.list().await.unwrap();
                let ids: Vec<_> = kept.iter().map(|g| (g.id.as_str(), g.files.len())).collect();
                assert_eq!(ids, [("gba-orbit-racer", 1)], "{to}: {kept:#?}");
                assert!(kept[0].file_path.as_deref().unwrap().contains(&format!("{to}/")), "{kept:#?}");
            }
        }
    })
    .await;
}

/// Another copy as good, in a folder that comes first: the game's own file
/// stays its own, on every scan.
#[tokio::test]
async fn a_copy_no_better_does_not_take_its_games_place() {
    with_quality(async {
        let shelf = Shelf::new("no-better");
        let (cfg, plugin) = (config(&shelf), Games::default());
        for folder in ["b", "a"] {
            let at = PathBuf::from(shelf.library()).join("gba").join(folder);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("Orbit Racer.gba"), "one").unwrap();
            for _ in 0..2 {
                plugin.scan_library_with(&cfg).await.unwrap();
                let files: Vec<_> = plugin.games.list().await.unwrap().into_iter().map(|g| g.file_path).collect();
                assert_eq!(files, [Some("gba/b/Orbit Racer.gba".to_owned())]);
            }
        }
    })
    .await;
}

#[tokio::test]
async fn a_file_that_cant_be_whole_is_marked_and_left() {
    with_quality(async {
        let shelf = Shelf::new("broken");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        for title in two() {
            plugin.games.put(&title).await.unwrap();
        }
        broken::a_file_that_cant_be_whole_is_marked_and_left(&plugin, &cfg, ["gba/Kestrel.gba", "gba/Night Ferry.gba"])
            .await;
    })
    .await;
}
