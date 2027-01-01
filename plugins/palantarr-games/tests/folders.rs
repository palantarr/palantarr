//! Which platform a library's folder is, and what a scan says of the files
//! it passed over.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::path::Path;

use palantarr_manager::{ScanSummary, Scans};
use palantarr_plugin_palantarr_games::{GameSettings, Games, GamesConfig, PlatformConfig};
use palantarr_sdk::testing::{FakeServer, TempDir};
use serde::Deserialize;

#[derive(Deserialize)]
struct FolderCase {
    folder: String,
    platform: Option<String>,
}

fn platform(id: &str, folder: &str) -> PlatformConfig {
    PlatformConfig {
        id: id.into(),
        name: format!("The {id}"),
        folder: folder.into(),
        extensions: ".rom".into(),
        icon: None,
    }
}

/// The id of the platform `folder` is, among `platforms`.
fn found(platforms: &[PlatformConfig], folder: &str) -> Option<String> {
    let settings = GameSettings { platforms: platforms.to_vec(), ..GameSettings::default() };
    settings.platform_for_folder(folder).map(|p| p.id.clone())
}

#[test]
fn folder_corpus_finds_each_platform_by_its_usual_folder_names() {
    let cases: Vec<FolderCase> = serde_json::from_str(include_str!("folder_corpus.json")).unwrap();
    let platforms = GameSettings::default().platforms;
    let wrong: Vec<_> = cases
        .iter()
        .map(|c| (&c.folder, found(&platforms, &c.folder), &c.platform))
        .filter(|(_, got, want)| got != *want)
        .collect();
    assert!(!cases.is_empty() && wrong.is_empty(), "(folder, found, expected): {wrong:?}");
}

#[test]
fn a_folder_a_configured_platform_claims_is_never_anothers_by_its_usual_names() {
    for claims in [platform("psx", "discs"), platform("mine", "psx"), platform("mine", "P.S.X")] {
        let id = claims.id.clone();
        assert_eq!(found(&[platform("ps1", "ps1"), claims], "psx"), Some(id));
    }
}

#[test]
fn a_configured_platform_of_a_known_id_is_found_by_its_usual_folder_names() {
    // Configured by one of its other names, too.
    for id in ["ps1", "psx"] {
        let own = [platform(id, "My discs")];
        for folder in ["My discs", "ps1", "PlayStation"] {
            assert_eq!(found(&own, folder).as_deref(), Some(id), "{folder}");
        }
        assert_eq!(found(&own, "snes"), None, "no platform that isn't configured");
    }
}

#[test]
fn every_default_platform_has_its_own_folder_extensions_and_icon() {
    let settings = GameSettings::default();
    for p in &settings.platforms {
        assert_eq!(settings.platform_for_folder(&p.folder), Some(p));
        assert_eq!(settings.platform_named(&p.name), p.id);
        assert!(!p.extension_list().is_empty() && p.valid_icon().is_some(), "{p:?}");
    }
    let nes: Vec<_> = settings.platforms_keeping("nes").iter().map(|p| p.id.as_str()).collect();
    assert_eq!(nes, ["nes"]);
}

#[test]
fn an_import_goes_to_the_folder_the_library_already_has() {
    let settings = GameSettings::default();
    let tmp = TempDir::new("games-folder-in");
    let to = || settings.folder_in(tmp.path(), "ps1").unwrap();
    assert_eq!(to(), "ps1", "none yet");
    std::fs::create_dir_all(tmp.path().join("snes")).unwrap();
    std::fs::create_dir_all(tmp.path().join("psx")).unwrap();
    assert_eq!(to(), "psx");
    std::fs::create_dir_all(tmp.path().join("ps1")).unwrap();
    assert_eq!(to(), "ps1", "its own first");
}

/// `files` (their contents their names) scanned as a library with the
/// default platforms: the summary, and each game's title and platform.
async fn scanned(tag: &str, files: &[&str]) -> (ScanSummary, Vec<(String, String)>) {
    let tmp = TempDir::new(tag);
    let lib = tmp.path().join("library");
    for file in files {
        let at = lib.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, file).unwrap();
    }
    let cfg = GamesConfig { library_root: lib.to_string_lossy().into_owned(), ..GamesConfig::default() };
    let plugin = Games::default();
    let mut summary = plugin.scan_library_with(&cfg).await.unwrap();
    // Said by path: compared by what's under the library.
    let root = format!("{}{}", lib.display(), std::path::MAIN_SEPARATOR);
    summary.skipped.iter_mut().for_each(|s| *s = s.replace(&root, ""));
    let kept = plugin.games.list().await.unwrap();
    let mut games: Vec<_> = kept.into_iter().map(|g| (g.about.title, g.platform)).collect();
    games.sort();
    (summary, games)
}

#[tokio::test]
async fn a_scan_says_once_each_folder_it_knew_no_platform_for_and_how_many_files_it_held() {
    FakeServer::serving(async {
        let files =
            ["psx/Star Hopper.chd", "tabletop/a.iso", "tabletop/more/b.iso", "tabletop/cover.png", "pinball/c.zip"];
        let (summary, games) = scanned("unknown-folders", &files).await;
        assert_eq!(games, [("Star Hopper".to_owned(), "ps1".to_owned())]);
        assert_eq!(
            summary.skipped,
            [
                "pinball: no platform's folder, 1 game file(s) in it",
                "tabletop: no platform's folder, 2 game file(s) in it"
            ]
        );
        assert!(summary.failures.is_empty(), "nothing failed: {summary:?}");
    })
    .await;
}

#[tokio::test]
async fn a_scan_says_which_game_files_arent_of_their_platforms_extensions() {
    FakeServer::serving(async {
        let files = ["snes/a.7z", "snes/b.7z", "snes/c.dol", "snes/d.exe", "snes/Star Hopper.sfc"];
        let (summary, games) = scanned("other-extensions", &files).await;
        assert_eq!(games.len(), 1);
        assert_eq!(summary.skipped, ["snes: 4 game file(s) not of SNES's extensions (.7z, .dol, .exe)"]);
    })
    .await;
}

/// By the one platform whose files are called that, as a file's header would
/// say it.
#[tokio::test]
async fn a_file_of_another_platform_in_a_platforms_folder_is_a_game_of_its_own() {
    FakeServer::serving(async {
        let files = ["gb/Moon Digger.gbc", "gb/Star Hopper.gb", "ngp/Tide Pool.ngc", "nes/Orbit.fds", "tabletop/x.gbc"];
        let (summary, games) = scanned("siblings", &files).await;
        let on: Vec<_> = games.iter().map(|(title, p)| (title.as_str(), p.as_str())).collect();
        assert_eq!(on, [("Moon Digger", "gbc"), ("Orbit", "fds"), ("Star Hopper", "gb"), ("Tide Pool", "ngpc")]);
        assert_eq!(summary.skipped, ["tabletop: no platform's folder, 1 game file(s) in it"]);
    })
    .await;
}

#[tokio::test]
async fn a_scan_says_nothing_of_what_isnt_a_game_or_of_firmware() {
    FakeServer::serving(async {
        let files = [
            "snes/gamelist.xml",
            "snes/images/a-thumb.png",
            "snes/notes.txt",
            "screenshots/a.png",
            "bios/scph.bin",
            "megadrive/README.md",
        ];
        let (summary, games) = scanned("junk", &files).await;
        assert_eq!((summary.skipped, games), (vec![], vec![]));
    })
    .await;
}

#[tokio::test]
async fn a_scan_says_how_many_game_files_are_in_no_folder() {
    FakeServer::serving(async {
        let (summary, _) = scanned("loose", &["a.sfc", "b.gba", "notes.txt"]).await;
        assert_eq!(summary.skipped.len(), 1, "{summary:?}");
        assert!(summary.skipped[0].ends_with("2 game file(s) in no platform's folder"), "{summary:?}");
    })
    .await;
}

/// `.md` is a Mega Drive ROM's in its folder, and a text file's elsewhere.
#[tokio::test]
async fn a_mega_drive_rom_named_md_is_a_game_only_in_its_platforms_folder() {
    assert!(!GameSettings::default().extensions().contains(&"md".to_owned()));
    FakeServer::serving(async {
        let (summary, games) = scanned("md", &["genesis/Star Hopper (World).md", "snes/about.md"]).await;
        assert_eq!(games.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>(), ["megadrive"]);
        assert!(!games[0].0.contains("md"), "{games:?}");
        assert!(summary.skipped.is_empty(), "{summary:?}");
    })
    .await;
}

#[test]
fn every_default_extension_is_a_game_files_and_no_part_of_its_title() {
    use palantarr_manager::Imports;
    for ext in GameSettings::default().extensions() {
        assert!(Games::imports(Path::new(&format!("Star Hopper.{ext}"))), ".{ext}");
    }
}

/// Several platforms keep `.chd`: a download of one in no platform's
/// folder is on the first of them, not on PC, which keeps none.
#[tokio::test]
async fn a_download_whose_extension_several_platforms_keep_is_on_one_of_them() {
    use palantarr_manager::Imports;
    FakeServer::serving(async {
        let tmp = TempDir::new("shared-by-platforms");
        let root = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
        let cfg = GamesConfig {
            library_root: root("library"),
            downloads_root: root("downloads"),
            recycle_dir: root("recycle"),
            ..GamesConfig::default()
        };
        let file = tmp.path().join("downloads/Star Hopper (USA).chd");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"a disc").unwrap();
        let done = palantarr_sdk::Download {
            id: "dl-1".into(),
            title: "Star Hopper (USA)".into(),
            status: "completed".into(),
            media_type: Some("game".into()),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let game = Games::default().import_finished(&cfg, &done).await.unwrap().unwrap();
        assert_eq!(game.platform, "ps1");
    })
    .await;
}

/// A `.md` in no platform's folder is a Mega Drive ROM by its header, and
/// a text file without it: a finished download, or one waiting beside the
/// others for a game that's wanted.
#[tokio::test]
async fn a_loose_md_is_a_mega_drive_rom_by_its_header() {
    use palantarr_manager::{Described, Imports};
    use palantarr_plugin_palantarr_games::GameRecord;
    FakeServer::serving(async {
        let tmp = TempDir::new("loose-md");
        let root = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
        let cfg = GamesConfig {
            library_root: root("library"),
            downloads_root: root("downloads"),
            recycle_dir: root("recycle"),
            ..GamesConfig::default()
        };
        let put = |name: &str, bytes: &[u8]| {
            let file = tmp.path().join("downloads").join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, bytes).unwrap();
            file
        };
        let rom = [vec![0; 0x100], b"SEGA MEGA DRIVE (C)MADE 2026.JAN".to_vec()].concat();
        let done = |path: std::path::PathBuf| palantarr_sdk::Download {
            id: "dl-1".into(),
            title: path.file_stem().unwrap().to_string_lossy().into_owned(),
            status: "completed".into(),
            media_type: Some("game".into()),
            path: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let plugin = Games::default();
        let notes = done(put("Moon Digger notes.md", b"# Moon Digger\n\nHow to play it."));
        assert!(plugin.import_finished(&cfg, &notes).await.unwrap().is_none());
        let game = plugin.import_finished(&cfg, &done(put("Star Hopper (World).md", &rom))).await.unwrap().unwrap();
        assert_eq!((game.platform.as_str(), game.about.title.as_str()), ("megadrive", "Star Hopper"));
        assert!(game.file_path.unwrap().starts_with("megadrive/"));

        let wanted = GameRecord {
            id: "orbit".into(),
            about: Described { title: "Orbit Racer".into(), ..Default::default() },
            platform: "megadrive".into(),
            status: "wanted".into(),
            monitored: true,
            ..Default::default()
        };
        plugin.games.put(&wanted).await.unwrap();
        put("Orbit Racer (World).md", &rom);
        let said = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(said.imported_downloads, 1, "{said:?}");
        assert!(plugin.games.get("orbit").await.unwrap().unwrap().is_owned());
        assert!(!format!("{said:?}").contains("notes.md"), "a text file isn't one passed over: {said:?}");
    })
    .await;
}
