//! A game of several files, scanned, imported and removed as one: a disc's
//! sheet and its data, several discs, updates and add-ons, copies.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::path::{Path, PathBuf};

use palantarr_manager::testing::{replacing::Shelf, with_quality};
use palantarr_manager::{Described, Imports, Keeper, Scans};
use palantarr_plugin_palantarr_games::{GameRecord, Games, GamesConfig};
use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, Download, LibraryQuery, ReleaseScore, ReleaseScoreRequest, runtime::Plugin,
};

fn config(shelf: &Shelf) -> GamesConfig {
    GamesConfig {
        library_root: shelf.library(),
        downloads_root: shelf.downloads(),
        recycle_dir: shelf.recycle(),
        ..GamesConfig::default()
    }
}

/// Writes each of `files` (its path and what it holds) under `root`.
fn put(root: &str, files: &[(&str, &str)]) {
    for (path, holds) in files {
        let at = Path::new(root).join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, holds).unwrap();
    }
}

/// The files there under `root`, sorted.
fn there(root: &str) -> Vec<String> {
    let files = palantarr_file_ops::files_under(Path::new(root), 9);
    let rel = |f: &PathBuf| f.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
    files.iter().map(rel).filter(|f| !f.ends_with("gamelist.xml")).collect()
}

/// Each game listed: its title, and its files, each `kind:path` where it's
/// of a kind.
async fn listed(plugin: &Games) -> Vec<(String, Vec<String>)> {
    let items = plugin.library(LibraryQuery::default()).await.unwrap();
    items.into_iter().map(|i| (i.title, i.files.iter().map(said).collect())).collect()
}

fn said(f: &palantarr_sdk::ItemFile) -> String {
    f.kind.as_ref().map_or_else(|| f.name.clone(), |k| format!("{k}:{}", f.name))
}

fn game(title: &str, files: &[&str]) -> (String, Vec<String>) {
    (title.to_owned(), files.iter().map(|f| (*f).to_owned()).collect())
}

const CUE: &str = "FILE \"Orbit Racer.bin\" BINARY\n  TRACK 01 MODE2/2352\n";

#[tokio::test]
async fn a_disc_added_a_sheet_is_the_same_game_opened_by_it() {
    with_quality(async {
        let shelf = Shelf::new("sheet");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        put(&shelf.library(), &[("ps1/Orbit Racer.bin", "disc")]);
        plugin.scan_library_with(&cfg).await.unwrap();
        let first = plugin.games.list().await.unwrap().remove(0);

        put(&shelf.library(), &[("ps1/Orbit Racer.cue", CUE)]);
        for _ in 0..2 {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.total, summary.skipped), (1, vec![]));
            assert_eq!(
                listed(&plugin).await,
                [game("Orbit Racer", &["ps1/Orbit Racer.cue", "data:ps1/Orbit Racer.bin"])]
            );
        }
        let now = plugin.games.list().await.unwrap().remove(0);
        assert_eq!((now.id, now.sha1), (first.id, first.sha1), "known by its disc, not by its sheet's text");
    })
    .await;
}

/// Two discs of other games whose sheets say the same.
#[tokio::test]
async fn two_sheets_of_the_same_text_are_two_games() {
    with_quality(async {
        let shelf = Shelf::new("same-text");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        let cue = "FILE \"image.bin\" BINARY\n  TRACK 01 MODE1/2352\n";
        for (title, disc) in [("Moon Digger", "one"), ("Orbit Racer", "two")] {
            let at = |name: &str| format!("ps1/{title}/{name}");
            put(&shelf.library(), &[(&at(&format!("{title}.cue")), cue), (&at("image.bin"), disc)]);
        }
        plugin.scan_library_with(&cfg).await.unwrap();
        let mut titles: Vec<_> = listed(&plugin).await.into_iter().map(|(t, files)| (t, files.len())).collect();
        titles.sort();
        assert_eq!(titles, [("Moon Digger".to_owned(), 2), ("Orbit Racer".to_owned(), 2)]);
    })
    .await;
}

#[tokio::test]
async fn a_game_removed_takes_all_its_files() {
    with_quality(async {
        let shelf = Shelf::new("removed");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        put(
            &shelf.library(),
            &[
                ("ps1/Orbit Racer (Disc 1).chd", "one"),
                ("ps1/Orbit Racer (Disc 2).chd", "two"),
                ("ps1/Moon Digger.chd", "x"),
            ],
        );
        plugin.scan_library_with(&cfg).await.unwrap();
        let id = plugin.games.list().await.unwrap().into_iter().find(|g| g.about.title == "Orbit Racer").unwrap().id;
        plugin.games.remove(plugin.history(), cfg.shelves(), &id, true).await.unwrap();
        assert_eq!(there(&shelf.library()), ["ps1/Moon Digger.chd"]);
        assert_eq!(there(&shelf.recycle()), ["ps1/Orbit Racer (Disc 1).chd", "ps1/Orbit Racer (Disc 2).chd"]);
    })
    .await;
}

fn wanted(platform: &str) -> GameRecord {
    GameRecord {
        id: "a".into(),
        about: Described { title: "Orbit Racer".into(), year: Some(1998), ..Default::default() },
        platform: platform.into(),
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    }
}

/// A finished download at `path`, for the game `a`.
fn finished(shelf: &Shelf, path: &str) -> Download {
    let path = Path::new(&shelf.downloads()).join(path).to_string_lossy().into_owned();
    Download { path: Some(path), item_id: Some("a".into()), title: "Orbit Racer".into(), ..Default::default() }
}

#[tokio::test]
async fn a_downloaded_disc_comes_whole_and_an_upgrade_recycles_all_of_it() {
    with_quality(async {
        let shelf = Shelf::new("disc-import");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        plugin.games.put(&wanted("ps1")).await.unwrap();
        put(
            &shelf.downloads(),
            &[("one/Orbit Racer.cue", CUE), ("one/Orbit Racer.bin", "a disc's data"), ("one/read.nfo", "x")],
        );
        plugin.import_finished(&cfg, &finished(&shelf, "one")).await.unwrap().unwrap();
        let folder = "ps1/Orbit Racer (1998)/Orbit Racer";
        assert_eq!(there(&shelf.library()), [format!("{folder}.bin"), format!("{folder}.cue")]);
        assert_eq!(
            listed(&plugin).await,
            [game("Orbit Racer", &[&format!("{folder}.cue"), &format!("data:{folder}.bin")])]
        );

        put(&shelf.downloads(), &[("two/Orbit Racer (USA).chd", "another")]);
        plugin.import_finished(&cfg, &finished(&shelf, "two")).await.unwrap().unwrap();
        assert_eq!(there(&shelf.library()), [format!("{folder}.chd")]);
        assert_eq!(there(&shelf.recycle()), [format!("{folder}.bin"), format!("{folder}.cue")]);
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &[&format!("{folder}.chd")])]);
    })
    .await;
}

#[tokio::test]
async fn discs_waiting_in_the_downloads_folder_come_together() {
    with_quality(async {
        let shelf = Shelf::new("discs-import");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        plugin.games.put(&wanted("ps1")).await.unwrap();
        let discs = [
            ("Orbit Racer (Disc 1)/Orbit Racer (Disc 1).chd", "1"),
            ("Orbit Racer (Disc 2)/Orbit Racer (Disc 2).chd", "2"),
        ];
        put(&shelf.downloads(), &discs);
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.imported_downloads, summary.failures), (1, vec![]));
        let at = |n: u8| format!("ps1/Orbit Racer (1998)/Orbit Racer (Disc {n})/Orbit Racer (Disc {n}).chd");
        assert_eq!(there(&shelf.library()), [at(1), at(2)]);
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &[&at(1), &format!("disc:{}", at(2))])]);
        // Scanned again, still one.
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &[&at(1), &format!("disc:{}", at(2))])]);
    })
    .await;
}

#[tokio::test]
async fn an_update_downloaded_goes_beside_the_game_and_replaces_nothing() {
    with_quality(async {
        let shelf = Shelf::new("update-import");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        plugin.games.put(&wanted("switch")).await.unwrap();
        put(
            &shelf.downloads(),
            &[("one/Orbit Racer.nsp", "game"), ("two/Orbit Racer (Update).nsp", "a larger update")],
        );
        plugin.import_finished(&cfg, &finished(&shelf, "one")).await.unwrap().unwrap();
        plugin.import_finished(&cfg, &finished(&shelf, "two")).await.unwrap().unwrap();
        let folder = "switch/Orbit Racer (1998)";
        let files = [&*format!("{folder}/Orbit Racer.nsp"), &format!("update:{folder}/Orbit Racer (Update).nsp")];
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &files)]);
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &files)]);
        assert_eq!(there(&shelf.recycle()), Vec::<String>::new());
    })
    .await;
}

/// Scores each release by the first of `liked` in its name.
fn liking(server: &FakeServer, liked: &'static [&'static str]) {
    server.answer_broker(move |asked| {
        if asked.capability != palantarr_sdk::service::RELEASE_SCORE {
            return Ok(BrokerResponse::default());
        }
        let asked: ReleaseScoreRequest = serde_json::from_value(asked.payload.clone()).unwrap();
        let score = |name: &str| liked.iter().rev().position(|l| name.contains(l)).map_or(0, |i| i as i32 + 1);
        let scores = asked.releases.iter().map(|r| ReleaseScore {
            accepted: true,
            score: score(&r.release.title),
            quality: String::new(),
            reasons: vec![],
        });
        let answer =
            serde_json::json!({ "profile": "games", "cutoff_met": true, "scores": scores.collect::<Vec<_>>() });
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "quality".into(), payload: answer }],
            failures: vec![],
        })
    });
}

#[tokio::test]
async fn of_a_games_copies_the_one_its_profile_likes_is_kept_and_a_persons_pick_stays() {
    let server = FakeServer::start().await;
    liking(&server, &["USA", "Europe"]);
    let shelf = Shelf::new("copies");
    let (plugin, cfg) = (Games::default(), config(&shelf));
    let copies = ["Orbit Racer (Brazil) [T-Pt].sfc", "Orbit Racer (Europe).sfc", "Orbit Racer (USA).sfc"];
    let list: String =
        copies.iter().map(|c| format!("<game><path>./{c}</path><name>Orbit Racer</name></game>")).collect();
    put(&shelf.library(), &[("snes/gamelist.xml", &format!("<gameList>{list}</gameList>"))]);
    for c in copies {
        put(&shelf.library(), &[(&format!("snes/{c}"), c)]);
    }
    let files = |kept: usize, others: [usize; 2]| {
        let copy = |i: usize| format!("copy:snes/{}", copies[i]);
        vec![format!("snes/{}", copies[kept]), copy(others[0]), copy(others[1])]
    };
    server
        .within(async {
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(listed(&plugin).await, [("Orbit Racer".to_owned(), files(2, [1, 0]))]);
        })
        .await;
    liking(&server, &["Europe"]);
    server
        .within(async {
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(listed(&plugin).await, [("Orbit Racer".to_owned(), files(1, [2, 0]))]);
            let mut rec = plugin.games.list().await.unwrap().remove(0);
            rec.grabs.picked = true;
            plugin.games.put(&rec).await.unwrap();
        })
        .await;
    liking(&server, &["USA"]);
    server
        .within(async {
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(listed(&plugin).await, [("Orbit Racer".to_owned(), files(1, [2, 0]))], "picked");
        })
        .await;
}

#[tokio::test]
async fn an_update_waiting_for_a_game_here_goes_beside_it_once() {
    with_quality(async {
        let shelf = Shelf::new("update-waiting");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        put(&shelf.library(), &[("switch/Orbit Racer/Orbit Racer.nsp", "game")]);
        put(
            &shelf.downloads(),
            &[
                ("Orbit Racer (Update).nsp", "update"),
                ("Orbit Racer [v65536].nsp", "a later one"),
                ("Moon Digger (Update).nsp", "of no game here"),
            ],
        );
        let files = [
            "switch/Orbit Racer/Orbit Racer.nsp",
            "update:switch/Orbit Racer/Orbit Racer (Update).nsp",
            "update:switch/Orbit Racer/Orbit Racer [v65536].nsp",
        ];
        for imported in [2, 0] {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(summary.imported_downloads, imported, "{summary:?}");
            assert!(
                summary.skipped.iter().any(|s| s.contains("Moon Digger") && s.contains("isn't here")),
                "{summary:?}"
            );
            assert_eq!(listed(&plugin).await, [game("Orbit Racer", &files)]);
        }
        // One deleted since isn't brought back.
        std::fs::remove_file(Path::new(&shelf.library()).join("switch/Orbit Racer/Orbit Racer (Update).nsp")).unwrap();
        assert_eq!(plugin.scan_library_with(&cfg).await.unwrap().imported_downloads, 0);
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &[files[0], files[2]])]);
    })
    .await;
}

/// An update of a sequel that isn't here starts with this game's title too.
#[tokio::test]
async fn an_update_that_may_be_another_games_is_not_put_beside_this_one() {
    with_quality(async {
        let shelf = Shelf::new("update-sequel");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        put(&shelf.library(), &[("switch/Orbit Racer/Orbit Racer.nsp", "game")]);
        put(&shelf.downloads(), &[("Orbit Racer 2 (Update).nsp", "update")]);
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.imported_downloads, 0);
        assert!(
            summary.held == 1 || summary.skipped.iter().any(|s| s.contains("it may be Orbit Racer")),
            "{summary:?}"
        );
        assert_eq!(listed(&plugin).await, [game("Orbit Racer", &["switch/Orbit Racer/Orbit Racer.nsp"])]);
    })
    .await;
}

#[tokio::test]
async fn another_copy_chosen_is_opened_whole_and_scans_leave_it() {
    with_quality(async {
        let shelf = Shelf::new("choose");
        let (plugin, cfg) = (Games::default(), config(&shelf));
        let (chd, cue, bin) =
            ("ps1/Orbit Racer (Europe).chd", "ps1/Orbit Racer (USA).cue", "ps1/Orbit Racer (USA).bin");
        let sheet = "FILE \"Orbit Racer (USA).bin\" BINARY\n  TRACK 01 MODE2/2352\n";
        let named = |path: &str| {
            format!("<game><path>.{}</path><name>Orbit Racer</name></game>", path.trim_start_matches("ps1"))
        };
        let list = format!("<gameList>{}{}</gameList>", named(chd), named(cue));
        put(&shelf.library(), &[("ps1/gamelist.xml", list.as_str())]);
        put(&shelf.library(), &[(chd, "one"), (cue, sheet), (bin, "the other")]);
        plugin.scan_library_with(&cfg).await.unwrap();
        let id = plugin.games.list().await.unwrap().remove(0).id;
        let was = |kinds: [&str; 3]| [game("Orbit Racer", &kinds)];
        let (copy_cue, copy_bin) = (format!("copy:{cue}"), format!("copy:{bin}"));
        assert_eq!(listed(&plugin).await, was([chd, &copy_cue, &copy_bin]), "a copy's data is of that copy");

        let copies = plugin.copies(&cfg, &id).await.unwrap();
        let said: Vec<_> = copies.iter().map(|c| (c.path.as_str(), c.with.clone())).collect();
        assert_eq!(said, [(cue, vec![bin.to_owned()])]);
        assert_eq!(copies[0].size_bytes, Some((sheet.len() + "the other".len()) as u64));

        let no = plugin.choose_copy(&cfg, &id, "ps1/Moon Digger.chd").await.unwrap_err();
        assert!(no.to_string().contains("no copy"), "{no}");
        plugin.choose_copy(&cfg, &id, cue).await.unwrap();
        let (data, copy) = (format!("data:{bin}"), format!("copy:{chd}"));
        for _ in 0..2 {
            assert_eq!(listed(&plugin).await, was([cue, &data, &copy]));
            assert_eq!(plugin.scan_library_with(&cfg).await.unwrap().total, 1);
        }
        let now = plugin.games.list().await.unwrap().remove(0);
        assert_eq!((now.id.as_str(), now.size_bytes), (id.as_str(), Some(9)), "read by the scan as its own disc");
        assert!(now.sha1.is_some() && now.grabs.picked);
        assert!(plugin.history().list().await.unwrap().iter().any(|h| h.event_type == "picked"));

        // One gone since is said, and changes nothing.
        std::fs::remove_file(Path::new(&shelf.library()).join(chd)).unwrap();
        let gone = plugin.choose_copy(&cfg, &id, chd).await.unwrap_err();
        assert!(gone.to_string().contains("isn't there any more"), "{gone}");
        assert_eq!(plugin.games.list().await.unwrap().remove(0).file_path.as_deref(), Some(cue));
    })
    .await;
}

/// The library listed all the same, one of its copies kept; what wasn't
/// compared is said, and nothing failed.
#[tokio::test]
async fn copies_no_plugin_may_compare_are_said_and_fail_no_scan() {
    for refused in [true, false] {
        let server = FakeServer::start().await;
        if refused {
            server.refuse_broker("release.score");
        }
        let scanned = async {
            let shelf = Shelf::new("uncompared");
            let copies = ["Orbit Racer (Europe).sfc", "Orbit Racer (USA).sfc"];
            let named: String =
                copies.iter().map(|c| format!("<game><path>./{c}</path><name>Orbit Racer</name></game>")).collect();
            put(&shelf.library(), &[("snes/gamelist.xml", &format!("<gameList>{named}</gameList>"))]);
            for c in copies {
                put(&shelf.library(), &[(&format!("snes/{c}"), c)]);
            }
            let plugin = Games::default();
            (plugin.scan_library_with(&config(&shelf)).await.unwrap(), listed(&plugin).await.len())
        };
        let (summary, games) = server.within(scanned).await;
        assert_eq!((games, &summary.failures), (1, &vec![]), "{summary:?}");
        let said: Vec<_> = summary.skipped.iter().filter(|s| s.contains("release.score")).collect();
        assert_eq!(said.len(), 1, "once: {summary:?}");
    }
}
