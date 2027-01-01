#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::{Described, GradedManager, Identifies, Imports, Keeper, Manager, Reading, Scans, Title};
use std::{path::Path, sync::Arc};

use chrono::NaiveDate;
use palantarr_manager::releases::{judged, verdicts_for as judge_releases};
use palantarr_manager::testing::{Wanted, broker_answering, hold_grab_corpus, indexer_and_client, release};
use palantarr_plugin_palantarr_games::{
    DatIndex, DatRomEntry, GameRecord, GameSettings, Games, GamesConfig, Held, identify::identify_with, parse_dat_xml,
};
use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, CalendarQuery, Download, FillContext, FillData, IdentifyCase, IdentifyItem, ItemRef,
    LibraryQuery, Release, RequestStatus, events,
    runtime::{self, Plugin},
};
use serde::Deserialize;
use serde_json::json;

use palantarr_sdk::testing::TempDir;

#[derive(Deserialize)]
struct CorpusCase {
    name: String,
    xml: String,
    expected: Vec<DatRomEntry>,
}

#[test]
fn dat_corpus_parses_cleanly() {
    let raw = include_str!("dat_corpus.json");
    let cases: Vec<CorpusCase> = serde_json::from_str(raw).expect("valid corpus json");
    assert!(!cases.is_empty());
    for case in cases {
        let parsed = parse_dat_xml(&case.xml);
        assert_eq!(parsed, case.expected, "corpus case failed: {}", case.name);
    }
}

#[derive(Deserialize)]
struct KindCase {
    name: String,
    kind: Option<String>,
}

#[test]
fn file_kind_corpus_says_what_each_file_is_beside_the_game() {
    let cases: Vec<KindCase> = serde_json::from_str(include_str!("file_kind_corpus.json")).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        assert_eq!(palantarr_plugin_palantarr_games::file_kind(&case.name), case.kind.as_deref(), "{}", case.name);
    }
}

#[test]
fn a_games_file_says_its_kind() {
    let game = |path: &str| GameRecord { id: "g".into(), file_path: Some(path.into()), ..Default::default() };
    let update = game("switch/Mario Kart 8 Deluxe (World) (Update) (v2.0.0).nsp").to_item();
    assert_eq!(update.files[0].kind.as_deref(), Some("update"));
    assert_eq!(game("snes/Chrono Trigger (USA).sfc").to_item().files[0].kind, None, "the game itself");
}

/// An identify case, and what its file holds: its bytes, or a zip's
/// entries.
#[derive(Deserialize)]
struct IdentifyCorpusCase {
    #[serde(flatten)]
    case: IdentifyCase,
    #[serde(default)]
    holds: Option<Holds>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Holds {
    Bytes(String),
    Zip(Vec<Zipped>),
}

#[derive(Deserialize)]
struct Zipped {
    name: String,
    bytes: String,
}

impl Holds {
    /// What a file of these bytes holds, as Games reads it.
    fn read(&self) -> Held {
        use palantarr_probe::testing::{In, zip};
        let bytes = match self {
            Holds::Bytes(b) => b.as_bytes().to_vec(),
            Holds::Zip(entries) => {
                zip(&entries.iter().map(|e| In(&e.name, e.bytes.as_bytes(), true)).collect::<Vec<_>>())
            }
        };
        let len = bytes.len() as u64;
        let archive = palantarr_probe::archive_reader(&mut std::io::Cursor::new(&bytes), len).unwrap();
        let hashes = Some(palantarr_manager::hash::hashes(bytes.as_slice()).unwrap());
        Held { hashes, archive: archive.map(|a| a.entries), headed: None }
    }
}

/// Two homebrew games, each listed by its one ROM's bytes.
fn homebrew_entries() -> Vec<DatRomEntry> {
    let games = [
        ("Star Hopper (World) (Homebrew)", "Star Hopper (World).gba", "star-hopper-rom"),
        ("Pixel Gardener (USA) (Homebrew)", "Pixel Gardener (USA).sfc", "pixel-gardener-rom"),
    ];
    games
        .into_iter()
        .map(|(game, rom, bytes)| {
            let h = palantarr_manager::hash::hashes(bytes.as_bytes()).unwrap();
            DatRomEntry {
                game_name: game.into(),
                rom_name: rom.into(),
                size: Some(h.size),
                crc: Some(h.crc32),
                sha1: Some(h.sha1),
                md5: None,
                dat_name: Some("Homebrew DAT".into()),
            }
        })
        .collect()
}

/// A DAT of the homebrew games ([`homebrew_entries`]).
fn homebrew_dat() -> DatIndex {
    let mut dats = DatIndex::default();
    homebrew_entries().into_iter().for_each(|e| dats.insert(e));
    dats
}

/// The homebrew games' DAT ([`homebrew_entries`]) written to `dir`, as
/// Games reads it from its `datDir`.
fn homebrew_dat_dir(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    let games: String = homebrew_entries()
        .iter()
        .map(|e| {
            let (size, crc, sha1) = (e.size.unwrap(), e.crc.as_deref().unwrap(), e.sha1.as_deref().unwrap());
            format!(
                r#"<game name="{}"><rom name="{}" size="{size}" crc="{crc}" sha1="{sha1}"/></game>"#,
                e.game_name, e.rom_name
            )
        })
        .collect();
    let xml = format!("<datafile><header><name>Homebrew DAT</name></header>{games}</datafile>");
    std::fs::write(dir.join("homebrew.dat"), xml).unwrap();
    dir.to_string_lossy().into_owned()
}

/// A library, a downloads folder and the homebrew games' DAT under `tmp`,
/// and Games' settings for them.
fn with_dats(tmp: &TempDir) -> (std::path::PathBuf, std::path::PathBuf, GamesConfig) {
    let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&dl).unwrap();
    let cfg = GamesConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: dl.to_string_lossy().into_owned(),
        own: GameSettings { dat_dir: Some(homebrew_dat_dir(&tmp.path().join("dats"))), ..GameSettings::default() },
        ..GamesConfig::default()
    };
    (lib, dl, cfg)
}

/// A completed download of `file`, its client calling it `title`.
fn finished(title: &str, file: &Path) -> Download {
    Download {
        id: "dl-1".into(),
        title: title.into(),
        status: "completed".into(),
        progress: 100.0,
        media_type: Some("game".into()),
        path: Some(file.to_string_lossy().into_owned()),
        ..Default::default()
    }
}

fn moonlit_harbor() -> GameRecord {
    GameRecord {
        id: "snes-moonlit".into(),
        about: Described {
            title: "Moonlit Harbor".into(),
            year: Some(2021),
            external_ids: [("igdb".to_owned(), "90001".to_owned())].into(),
            ..Default::default()
        },
        platform: "snes".into(),
        status: "owned".into(),
        sha1: Some(palantarr_manager::hash::hashes(&b"moonlit-harbor-rom"[..]).unwrap().sha1),
        file_path: Some("snes/Moonlit Harbor (2021)/Moonlit Harbor.sfc".into()),
        ..Default::default()
    }
}

/// Each case: what's known of a file and what it holds, and what Games
/// must say it is.
#[test]
fn identify_corpus_names_games_and_only_games() {
    let cases: Vec<IdentifyCorpusCase> =
        serde_json::from_str(include_str!("identify_corpus.json")).expect("valid identify corpus json");
    let (dats, library, cfg) = (homebrew_dat(), [moonlit_harbor()], GamesConfig::default());
    let mut wrong = vec![];
    for IdentifyCorpusCase { case, holds } in &cases {
        let held = holds.as_ref().map(Holds::read);
        let answer = palantarr_sdk::IdentifiedItem {
            key: case.facts.key.clone(),
            candidates: identify_with(&case.facts, held.as_ref(), &dats, &library, &cfg).into_iter().collect(),
        };
        if let Err(e) = case.check(&answer) {
            wrong.push(format!(
                "{e}
  answered {:?}",
                answer.candidates
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} cases wrong:
{}",
        wrong.len(),
        cases.len(),
        wrong.join(
            "
"
        )
    );
}

/// `identify` reads the file asked about, and the DATs: here one a DAT
/// lists, named for nothing.
#[tokio::test]
async fn identify_answers_from_the_file_it_reads() {
    FakeServer::serving(async {
        let tmp = TempDir::new("identify");
        let rom = b"star-hopper-rom";
        let h = palantarr_manager::hash::hashes(&rom[..]).unwrap();
        let file = tmp.path().join("a3f9c1e07b2d4e6f8a9b.gba");
        std::fs::write(&file, rom).unwrap();
        let cfg = GamesConfig {
            own: GameSettings { dat_dir: Some(homebrew_dat_dir(&tmp.path().join("dats"))), ..GameSettings::default() },
            ..GamesConfig::default()
        };
        let facts = IdentifyItem {
            key: "1".into(),
            name: "a3f9c1e07b2d4e6f8a9b.gba".into(),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let answer = Games::default().identified_with(&cfg, json!({ "items": [facts] })).await.unwrap();
        let answer = serde_json::to_value(answer).unwrap();
        let best = &answer["items"][0]["candidates"][0];
        assert_eq!(best["title"], "Star Hopper", "{answer}");
        let dat = best["evidence"].as_array().unwrap().iter().find(|e| e["signal"] == "dat").unwrap();
        assert_eq!(dat["detail"], format!("its SHA-1 {} is in Homebrew DAT", h.sha1));
    })
    .await;
}

#[tokio::test]
async fn folder_scan_identifies_games_via_dat_hashes() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan");
        let lib = tmp.path().join("library");
        let dats = tmp.path().join("dats");
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        std::fs::create_dir_all(&dats).unwrap();

        let rom_bytes = b"homebrew-snes-payload";
        let palantarr_manager::hash::Hashes { crc32: crc, sha1, .. } =
            palantarr_manager::hash::hashes(&rom_bytes[..]).unwrap();
        std::fs::write(lib.join("snes/mystery.sfc"), rom_bytes).unwrap();

        let dat_xml = format!(
            r#"<datafile>
          <header><name>SNES Test DAT</name></header>
          <game name="Starlight Odyssey (Homebrew)">
            <rom name="Starlight Odyssey.sfc" size="{}" crc="{crc}" sha1="{sha1}"/>
          </game>
        </datafile>"#,
            rom_bytes.len()
        );
        std::fs::write(dats.join("snes.dat"), dat_xml).unwrap();

        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            own: GameSettings { dat_dir: Some(dats.to_string_lossy().into_owned()), ..GameSettings::default() },
            ..GamesConfig::default()
        };

        let plugin = Games::default();
        let summary = plugin.scan_library_with(&cfg).await.expect("scan succeeds");
        assert_eq!(summary.scanned_files, 1);
        assert_eq!(summary.matched, 1);
        assert_eq!(summary.total, 1);

        let items = plugin.library(LibraryQuery::default()).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Starlight Odyssey (Homebrew)");
        assert!(items[0].available);
        assert_eq!(items[0].fields.get("platform"), Some(&json!("snes")));
        assert_eq!(items[0].fields.get("crc32"), Some(&json!(crc)));
        assert_eq!(items[0].fields.get("sha1"), Some(&json!(sha1)));

        // As it was: not written again.
        let written = palantarr_manager::testing::versions::<GameRecord>().await;
        plugin.scan_library_with(&cfg).await.expect("scan succeeds");
        assert_eq!(palantarr_manager::testing::versions::<GameRecord>().await, written);

        // A second copy: the game stays with its file, and has the copy too.
        std::fs::write(lib.join("snes/copy.sfc"), rom_bytes).unwrap();
        let mut written = Default::default();
        for again in [false, true] {
            let summary = plugin.scan_library_with(&cfg).await.expect("scan succeeds");
            assert_eq!((summary.total, summary.skipped), (1, vec![]));
            let items = plugin.library(LibraryQuery::default()).await.unwrap();
            let files: Vec<_> = items[0].files.iter().map(|f| (f.name.as_str(), f.kind.as_deref())).collect();
            assert_eq!(files, [("snes/mystery.sfc", None), ("snes/copy.sfc", Some("copy"))]);
            let versions = palantarr_manager::testing::versions::<GameRecord>().await;
            assert!(!again || versions == written, "as it was: not written again");
            written = versions;
        }
    })
    .await;
}

/// A library whose files take longer to read than one scan's given: what's
/// read is listed, and the next scans read on.
#[tokio::test]
async fn a_scan_out_of_time_lists_what_it_read_and_the_next_reads_on() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-in-parts");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        for name in ["Beacon", "Comet", "Drift"] {
            std::fs::write(lib.join(format!("snes/{name}.sfc")), name).unwrap();
        }
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            own: GameSettings {
                reading: Reading { reading_for: std::time::Duration::ZERO, ..Reading::default() },
                ..GameSettings::default()
            },
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        for (total, unread) in [(1, 2), (2, 1), (3, 0), (3, 0)] {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.total, summary.unread, &summary.failures), (total, unread, &vec![]));
        }
    })
    .await;
}

/// With only names and headers read, a game is listed without its hashes,
/// and is still the same game when its file moves.
#[tokio::test]
async fn a_quick_scan_reads_no_whole_file_and_still_follows_one_moved() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-quick");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        std::fs::write(lib.join("snes/Beacon.sfc"), "beacon").unwrap();
        let whole = |whole_files| GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            own: GameSettings { reading: Reading { whole_files, ..Reading::default() }, ..GameSettings::default() },
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        plugin.scan_library_with(&whole(false)).await.unwrap();
        let first = plugin.games.list().await.unwrap().remove(0);
        assert_eq!((first.about.title.as_str(), &first.sha1, &first.crc32), ("Beacon", &None, &None));
        assert_eq!(first.size_bytes, Some(6));

        std::fs::rename(lib.join("snes/Beacon.sfc"), lib.join("snes/renamed.sfc")).unwrap();
        plugin.scan_library_with(&whole(false)).await.unwrap();
        let kept = plugin.games.list().await.unwrap();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!((&kept[0].id, kept[0].file_path.as_deref()), (&first.id, Some("snes/renamed.sfc")));

        // Read whole from now on: hashed where it is.
        plugin.scan_library_with(&whole(true)).await.unwrap();
        let kept = plugin.games.list().await.unwrap();
        assert_eq!((kept.len(), kept[0].sha1.is_some()), (1, true));
    })
    .await;
}

#[tokio::test]
async fn a_scan_reads_inside_zips_and_up_the_path_for_what_a_name_doesnt_say() {
    use palantarr_probe::testing::{In, zip};
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-deeper");
        let lib = tmp.path().join("library");
        let dats = tmp.path().join("dats");
        std::fs::create_dir_all(lib.join("snes/Chrono Trigger (USA)")).unwrap();
        std::fs::create_dir_all(&dats).unwrap();

        // A zipped ROM the DAT lists unzipped: known by the CRC its zip keeps.
        let rom_bytes = b"homebrew-snes-payload";
        let palantarr_manager::hash::Hashes { crc32: crc, sha1, .. } =
            palantarr_manager::hash::hashes(&rom_bytes[..]).unwrap();
        std::fs::write(lib.join("snes/pack.zip"), zip(&[In("Starlight Odyssey.sfc", rom_bytes, true)])).unwrap();
        // A name that says nothing: titled by its folder.
        std::fs::write(lib.join("snes/Chrono Trigger (USA)/rom.sfc"), b"another rom").unwrap();
        // An obfuscated zip: titled by the ROM inside.
        std::fs::write(
            lib.join("snes/a1b2c3d4e5f6a7b8c9d0.zip"),
            zip(&[In("Secret of Pioneers (USA).sfc", b"a third rom", false)]),
        )
        .unwrap();
        let dat_xml = format!(
            r#"<datafile><game name="Starlight Odyssey (Homebrew)">
            <rom name="Starlight Odyssey.sfc" size="{}" crc="{crc}" sha1="{sha1}"/></game></datafile>"#,
            rom_bytes.len()
        );
        std::fs::write(dats.join("snes.dat"), dat_xml).unwrap();

        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            own: GameSettings { dat_dir: Some(dats.to_string_lossy().into_owned()), ..GameSettings::default() },
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        let summary = plugin.scan_library_with(&cfg).await.expect("scan succeeds");
        assert_eq!((summary.scanned_files, summary.matched), (3, 1));
        let mut titles: Vec<_> =
            plugin.library(LibraryQuery::default()).await.unwrap().into_iter().map(|i| i.title).collect();
        titles.sort();
        assert_eq!(titles, ["Chrono Trigger (USA)", "Secret of Pioneers (USA)", "Starlight Odyssey (Homebrew)"]);
    })
    .await;
}

#[tokio::test]
async fn a_scan_reads_inside_a_rar_as_inside_a_zip() {
    use palantarr_probe::testing::{In, crc32, rar5};
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-rar");
        let lib = tmp.path().join("library");
        let dats = tmp.path().join("dats");
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        std::fs::create_dir_all(&dats).unwrap();
        // A ROM the DAT lists, in a RAR: known by the CRC its headers keep.
        let rom = b"homebrew-snes-payload, rarred";
        std::fs::write(lib.join("snes/pack.rar"), rar5(&[In("Starlight Odyssey.sfc", rom, false)])).unwrap();
        let dat_xml = format!(
            r#"<datafile><game name="Starlight Odyssey (Homebrew)">
            <rom name="Starlight Odyssey.sfc" size="{}" crc="{:08x}"/></game></datafile>"#,
            rom.len(),
            crc32(rom)
        );
        std::fs::write(dats.join("snes.dat"), dat_xml).unwrap();
        // RARs aren't among SNES's files by default: a library keeping them says so.
        let mut platforms = palantarr_plugin_palantarr_games::default_platforms();
        platforms.iter_mut().filter(|p| p.id == "snes").for_each(|p| p.extensions.push_str(",.rar"));
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            own: GameSettings {
                platforms,
                dat_dir: Some(dats.to_string_lossy().into_owned()),
                ..GameSettings::default()
            },
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        let summary = plugin.scan_library_with(&cfg).await.expect("scan succeeds");
        assert_eq!((summary.scanned_files, summary.matched), (1, 1));
        let titles: Vec<_> =
            plugin.library(LibraryQuery::default()).await.unwrap().into_iter().map(|i| i.title).collect();
        assert_eq!(titles, ["Starlight Odyssey (Homebrew)"]);
    })
    .await;
}

/// A zipped ROM's asset types are read from its zip once, as it's
/// scanned, and kept: a library page lists them without opening the zip
/// (gone since).
#[tokio::test]
async fn a_zipped_roms_types_are_kept_at_scan_so_a_library_page_never_opens_it() {
    use palantarr_probe::testing::{In, zip};
    FakeServer::serving(async {
        let tmp = TempDir::new("types-at-scan");
        let (lib, _, cfg) = with_dats(&tmp);
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        let packed = lib.join("snes/Starlight Odyssey (USA).zip");
        std::fs::write(&packed, zip(&[In("Starlight Odyssey (USA).sfc", b"a rom", true)])).unwrap();
        let plugin = Games::default();
        plugin.scan_library_with(&cfg).await.expect("scan succeeds");
        std::fs::remove_file(&packed).unwrap();

        let items = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
        let types: Vec<_> = items.iter().map(|i| i.asset_types.clone()).collect();
        assert_eq!(types, [["application/x-snes-rom"]]);
    })
    .await;
}

/// A zipped ROM's asset types are read from the download as it's
/// imported, and kept: a library page lists them without opening the zip
/// (gone since).
#[tokio::test]
async fn a_zipped_roms_types_are_kept_at_import_so_a_library_page_never_opens_it() {
    use palantarr_probe::testing::{In, zip};
    FakeServer::serving(async {
        let tmp = TempDir::new("types-at-import");
        let (lib, dl, cfg) = with_dats(&tmp);
        let plugin = Games::default();
        let wanted = GameRecord { platform: "gba".into(), status: "wanted".into(), ..game("Golden Sun", Some(2001)) };
        plugin.games.put(&wanted).await.unwrap();
        let download = dl.join("Golden Sun (USA).zip");
        std::fs::write(&download, zip(&[In("Golden Sun (USA).gba", b"gba-rom-bytes", true)])).unwrap();

        let imported = plugin.import_file_with(&cfg, &download, wanted).await.unwrap();
        std::fs::remove_file(lib.join(imported.file_path.as_deref().expect("placed"))).unwrap();

        let items = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
        let types: Vec<_> = items.iter().map(|i| i.asset_types.clone()).collect();
        assert_eq!(types, [["application/x-gba-rom"]]);
    })
    .await;
}

/// A game's kept asset types are its file's: another manager's export
/// naming another file doesn't keep the old one's.
#[test]
fn a_games_kept_types_go_with_the_file_they_were_read_from() {
    use palantarr_manager::Importable as _;
    let kept = GameRecord {
        file_path: Some("gb/pack.zip".into()),
        asset_types: vec!["application/x-gameboy-rom".into()],
        ..game("Shock Lobster", None)
    };
    let exported = |path: &str| palantarr_sdk::ExportedTitle {
        title: "Shock Lobster".into(),
        file: Some(palantarr_sdk::ExportedFile { path: path.into(), ..Default::default() }),
        ..Default::default()
    };
    let cfg = GamesConfig::default();
    let same = GameRecord::imported(exported("gb/pack.zip"), Some(&kept), "g".into(), &cfg);
    assert_eq!(same.asset_types, ["application/x-gameboy-rom"]);
    let other = GameRecord::imported(exported("gba/Shock Lobster.gba"), Some(&kept), "g".into(), &cfg);
    assert_eq!(other.asset_types, ["application/x-gba-rom"]);
}

/// A ROM in a zip is unpacked on a blocking thread, not the runtime's.
#[test]
fn a_zipped_roms_bytes_are_read_off_the_runtime() {
    use palantarr_probe::testing::{In, zip};
    use std::sync::atomic::Ordering::SeqCst;
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    rt.block_on(FakeServer::serving(async {
        let tmp = TempDir::new("entry-blocking");
        let (lib, _, cfg) = with_dats(&tmp);
        std::fs::create_dir_all(lib.join("gba")).unwrap();
        std::fs::write(lib.join("gba/Golden Sun.zip"), zip(&[In("Golden Sun.gba", b"gba-rom-bytes", true)])).unwrap();
        let owned = GameRecord {
            platform: "gba".into(),
            status: "owned".into(),
            file_path: Some("gba/Golden Sun.zip".into()),
            ..game("Golden Sun", Some(2001))
        };
        let plugin = Games::default();
        plugin.games.put(&owned).await.unwrap();
        let before = started.load(SeqCst);

        let served = palantarr_manager::assets::serve(&plugin, &cfg, "g:0:entry:0", None).await.unwrap();
        assert_eq!(served.bytes, b"gba-rom-bytes");
        assert!(started.load(SeqCst) > before, "the zip was read on the runtime's thread");
    }));
}

#[tokio::test]
async fn wanted_import_and_recycle_full_lifecycle() {
    FakeServer::serving(async {
        let tmp = TempDir::new("lifecycle");
        let lib = tmp.path().join("library");
        let dl = tmp.path().join("downloads");
        let recycle = tmp.path().join("recycle");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&dl).unwrap();

        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            recycle_dir: recycle.to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };

        // 1. Storage check passes on same filesystem.
        let check = palantarr_manager::check_storage(&cfg.library_root, &cfg.downloads_root, &cfg.remote_paths);
        assert!(check.ok, "expected same-fs storage check to pass: {}", check.message);

        let plugin = Games::default();

        // 2. Request a game -> wanted + monitored, visible in queue.
        let outcome = plugin
            .request_game(&ItemRef {
                media_type: "game".into(),
                item_id: "igdb-99".into(),
                variant: Some("gba".into()),
                parts: vec![],
            })
            .await
            .unwrap();
        assert_eq!(outcome.status, RequestStatus::Approved);

        let queue = plugin.handle_capability("queue", json!({})).await.unwrap();
        assert_eq!(queue["items"].as_array().unwrap().len(), 1);
        assert_eq!(queue["items"][0]["id"], "gba-igdb-99");

        // 3. Import a completed download via palantarr-file-ops -> owned.
        let mut rec = plugin.games.get("gba-igdb-99").await.unwrap().unwrap();
        rec.about.title = "Golden Sun".into();
        rec.about.year = Some(2001);
        rec.about.release_date = Some("2026-12-01".into());
        plugin.games.put(&rec).await.unwrap();

        let dl_file = dl.join("golden_sun.gba");
        std::fs::write(&dl_file, b"gba-rom-bytes-12345").unwrap();

        let imported = plugin.import_file_with(&cfg, &dl_file, rec).await.unwrap();
        assert_eq!(imported.status, "owned");
        let rel_path = imported.file_path.as_deref().expect("file_path set");
        assert!(lib.join(rel_path).is_file(), "imported file exists at {rel_path}");
        {
            // Hashed as imported: a scan needn't read it again.
            let _locked = palantarr_manager::testing::Unreadable::file(&lib.join(rel_path));
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(summary.scanned_files, 1);
            assert!(!summary.failures.iter().any(|f| f.starts_with(rel_path)), "{summary:?}");
        }

        // 4. Widget, dataset, and history reflect the imported game.
        let fill = plugin.fill("games-summary", FillContext::default()).await.unwrap();
        match fill {
            FillData::Stat { value, .. } => assert_eq!(value, "1"),
            other => panic!("unexpected fill: {other:?}"),
        }
        let ds = plugin.dataset("games").await.unwrap();
        assert_eq!(ds.rows.len(), 1);
        assert_eq!(ds.rows[0].get("title"), Some(&json!("Golden Sun")));

        let history = plugin.handle_capability("history", json!({ "event_type": "imported" })).await.unwrap();
        assert_eq!(history["items"].as_array().unwrap().len(), 1);

        // 5. Remove with delete_files: true recycles file into recycleDir.
        let removed = plugin.remove_with(&cfg, "gba-igdb-99", true).await.unwrap();
        assert!(removed.deleted_files);
        assert!(!lib.join(rel_path).exists(), "original file moved out of library");
        assert!(Path::new(&removed.recycled[0]).is_file(), "recycled file exists at {:?}", removed.recycled);
        assert!(plugin.games.list().await.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_game_owned_is_available_when_requested_by_its_id_or_the_catalogues() {
    let server = FakeServer::start().await;
    // The catalogue's own id for it is 77, naming the IGDB id it's kept by.
    server.answer_broker(|req| {
        let payload = if req.capability == "catalogue.lookup" && req.payload["id"] == "77" {
            json!({ "item": { "id": "77", "media_type": "game", "title": "Golden Sun",
                              "external_ids": { "igdb": "99" } } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let plugin = Games::default();
            let owned = GameRecord {
                id: "igdb-99".into(),
                about: Described {
                    title: "Golden Sun".into(),
                    external_ids: [("igdb".to_owned(), "99".to_owned())].into(),
                    ..Default::default()
                },
                platform: "gba".into(),
                status: "owned".into(),
                ..Default::default()
            };
            plugin.games.put(&owned).await.unwrap();

            for asked in ["igdb-99", "77"] {
                let outcome = plugin.request(ItemRef::new("game", asked)).await.unwrap();
                assert_eq!(outcome.status, RequestStatus::Available, "{asked}: {outcome:?}");
            }
            let kept = plugin.games.list().await.unwrap();
            assert_eq!(kept.len(), 1, "{kept:#?}");
            assert_eq!(kept[0].asked_as, ["77"]);
            let status = plugin.request_status(vec![ItemRef::new("game", "77")]).await.unwrap();
            assert_eq!(status[0].status, RequestStatus::Available, "{status:?}");
            let refused = plugin.request(ItemRef::new("movie", "igdb-99")).await;
            assert!(refused.is_err(), "another media type's");
        })
        .await;
}

#[tokio::test]
async fn calendar_returns_monitored_wanted_games_in_range() {
    FakeServer::serving(async {
        let plugin = Games::default();
        plugin
            .games
            .put(&GameRecord {
                id: "upcoming-1".into(),
                about: Described {
                    title: "Hollow Knight: Silksong".into(),
                    release_date: Some("2026-12-15".into()),
                    ..Default::default()
                },
                platform: "pc".into(),
                status: "wanted".into(),
                monitored: true,
                updated_at: "2026-11-27T00:00:00Z".into(),
                ..Default::default()
            })
            .await
            .unwrap();

        let entries = plugin
            .calendar(CalendarQuery {
                start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            })
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Hollow Knight: Silksong");
        assert!(entries[0].all_day);
    })
    .await;
}

#[tokio::test]
async fn http_router_serves_manifest_and_docs() {
    let app = runtime::router(Arc::new(Games::default()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let manifest_resp = tokio::net::TcpStream::connect(addr).await.unwrap();
    drop(manifest_resp);
    // Smoke-check doc_file directly via Plugin trait as well.
    let doc = Games::default().doc_file("README.md").expect("README.md present");
    assert!(String::from_utf8_lossy(&doc.body).contains("Palantarr Games"));

    server.abort();
}

/// A game called `title`, of `year` where known.
fn game(title: &str, year: Option<i32>) -> GameRecord {
    GameRecord {
        id: "g".into(),
        about: Described { title: title.into(), year, ..Default::default() },
        ..Default::default()
    }
}

#[tokio::test]
async fn a_game_release_is_grabbed_by_its_magnet_and_never_without_a_source() {
    palantarr_manager::testing::with_quality(async {
        let magnet = Release {
            title: "Some.Game.2001-GROUP".into(),
            magnet_url: Some("magnet:?xt=urn:btih:1".into()),
            ..Default::default()
        };
        let nothing = Release { title: "Some.Game.2001-GROUP".into(), ..Default::default() };
        let judged = judged(&game("Some Game", Some(2001)), &[nothing, magnet]).await.unwrap();
        let said: Vec<_> = judged.iter().map(|j| (j.candidate.source(), j.rejected.as_deref())).collect();
        assert_eq!(said, [(Some("magnet:?xt=urn:btih:1"), None), (None, Some("nothing to fetch"))]);
    })
    .await;
}

#[test]
fn an_owned_game_lists_its_file() {
    let game = GameRecord {
        id: "g".into(),
        status: "owned".into(),
        file_path: Some("snes/Some Game (USA).sfc".into()),
        size_bytes: Some(4),
        ..Default::default()
    };
    let files = game.to_item().files;
    assert_eq!((files[0].name.as_str(), files[0].size_bytes), ("snes/Some Game (USA).sfc", Some(4)));
}

#[test]
fn a_game_release_is_the_highest_score_the_quality_plugin_accepts_the_first_of_equals() {
    let r = |t: &str| Release { title: t.into(), download_url: Some(format!("https://idx/{t}")), ..Default::default() };
    let results = [r("Some Game (Japan).sfc"), r("Some Game (Europe).sfc"), r("Some Game (USA).sfc")];
    let score = |accepted, score| palantarr_sdk::ReleaseScore { accepted, score, ..Default::default() };
    let pick = |scores: &[palantarr_sdk::ReleaseScore]| {
        let judged = judge_releases(&game("Some Game", None), &results, scores);
        judged.into_iter().find(|j| j.rejected.is_none()).map(|j| j.candidate.title)
    };
    assert_eq!(pick(&[score(true, 1), score(true, 5), score(false, 9)]).as_deref(), Some("Some Game (Europe).sfc"));
    assert_eq!(pick(&[score(true, 5), score(true, 5), score(true, 1)]).as_deref(), Some("Some Game (Japan).sfc"));
    assert_eq!(pick(&[score(false, 1), score(false, 1), score(false, 1)]), None);
}

#[tokio::test]
async fn the_scheduled_search_grabs_for_monitored_wanted_games_only() {
    let server = FakeServer::start().await;
    let searched = Arc::new(std::sync::Mutex::new(vec![]));
    let seen = searched.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "indexer.search" => {
                let q = asked.payload["query"].as_str().unwrap_or_default().to_owned();
                seen.lock().unwrap().push(q.clone());
                json!({ "results": [{ "title": format!("{q} (USA).sfc"), "download_url": "https://idx/g", "protocol": "torrent" }] })
            }
            _ => json!({ "id": "taken" }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    let plugin = Games::default();
    server
        .within(async {
            for (id, title, status, monitored) in [
                ("a", "Wanted Game", "wanted", true),
                ("b", "Unmonitored Game", "wanted", false),
                ("c", "Owned Game", "owned", true),
            ] {
                let game = GameRecord {
                    id: id.into(),
                    about: Described { title: title.into(), ..Default::default() },
                    platform: "snes".into(),
                    status: status.into(),
                    monitored,
                    ..Default::default()
                };
                plugin.games.put(&game).await.unwrap();
            }
            let summary = plugin.search_wanted(None).await.unwrap();
            assert_eq!((summary.searched, summary.grabbed), (1, 1));
            let searched = searched.lock().unwrap().clone();
            assert_eq!(searched, ["Wanted Game"]);
            assert_eq!(plugin.games.get("a").await.unwrap().unwrap().status, "downloading");
        })
        .await;
}

/// A game whose releases go by another of its names (the catalogue's) is
/// searched for by those, each once, until one it takes is found.
#[tokio::test]
async fn a_game_its_title_finds_nothing_for_is_searched_for_by_its_other_names() {
    let server = FakeServer::start().await;
    let searched = Arc::new(std::sync::Mutex::new(vec![]));
    let seen = searched.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "indexer.search" => {
                let q = asked.payload["query"].as_str().unwrap_or_default().to_owned();
                seen.lock().unwrap().push(q.clone());
                // Another game's release whatever is asked; the game's only by one of its names.
                let mut results = vec![json!({ "title": "Moon Diver (USA).gb", "download_url": "https://idx/m" })];
                if q == "Hoshi Tobi" {
                    results.push(json!({ "title": "Hoshi Tobi (World).gb", "download_url": "https://idx/h" }));
                }
                json!({ "results": results })
            }
            _ => json!({ "id": "taken" }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let plugin = Games::default();
            let names = ["star hopper", "Hoshi Tobi", "hoshi  tobi", "Stella Salto"];
            let aliases = names.map(palantarr_sdk::TitleAlias::new).to_vec();
            let wanted = GameRecord {
                platform: "gb".into(),
                status: "wanted".into(),
                monitored: true,
                about: Described { aliases, ..game("Star Hopper", None).about },
                ..game("Star Hopper", None)
            };
            plugin.games.put(&wanted).await.unwrap();
            let summary = plugin.search_wanted(None).await.unwrap();
            assert_eq!(summary.grabbed, 1);
            // Its title, then each other name once, stopping at the one found.
            assert_eq!(searched.lock().unwrap().clone(), ["Star Hopper", "Hoshi Tobi"]);
            let kept = plugin.games.get("g").await.unwrap().unwrap();
            assert_eq!(kept.grabs.grabbed, ["Hoshi Tobi (World).gb"]);
        })
        .await;
}

#[tokio::test]
async fn the_scheduled_grab_is_recorded_as_a_picked_one_is_a_failed_hand_off_too() {
    for client in [true, false] {
        let server = FakeServer::start().await;
        server.answer_broker(move |asked| {
            if let Some(q) = palantarr_manager::testing::quality(asked) {
                return Ok(q);
            }
            let payload = match asked.capability.as_str() {
                "indexer.search" => {
                    json!({ "results": [{ "title": "Some.Game.2001.USA-GRP", "download_url": "https://idx/g", "protocol": "torrent" }] })
                }
                _ if client => json!({ "id": "taken" }),
                _ => return Err("no client".into()),
            };
            Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
        });
        let plugin = Games::default();
        server
            .within(async {
                let game = GameRecord {
                    id: "g".into(),
                    about: Described { title: "Some Game".into(), year: Some(2001), ..Default::default() },
                    platform: "snes".into(),
                    status: "wanted".into(),
                    monitored: true,
                    ..Default::default()
                };
                plugin.games.put(&game).await.unwrap();
                let summary = plugin.search_wanted(None).await.unwrap();
                assert_eq!(summary.grabbed, usize::from(client));
                let kept = plugin.games.get("g").await.unwrap().unwrap();
                assert_eq!(kept.status, if client { "downloading" } else { "wanted" });
                let said = plugin.list_history().await.unwrap();
                let last = &said[0];
                assert_eq!(last.title, "Some Game", "{said:?}");
                let details = last.details.as_deref().unwrap_or_default();
                if client {
                    assert_eq!(last.event_type, "grabbed");
                    assert!(details.starts_with("Grabbed Some.Game.2001.USA-GRP (score "), "{details}");
                } else {
                    assert_eq!(last.event_type, "failed");
                    assert!(details.starts_with("Couldn't hand off Some.Game.2001.USA-GRP"), "{details}");
                }
            })
            .await;
    }
}

/// Each case: a wanted game and an indexer result; is it grabbed?
#[test]
fn grab_corpus_takes_only_the_wanted_game() {
    hold_grab_corpus(include_str!("grab_corpus.json"), |wanted: Wanted, release| {
        let results = [Release { download_url: Some("https://idx/r.torrent".into()), ..release }];
        let taken = palantarr_sdk::ReleaseScore { accepted: true, ..Default::default() };
        let mut wanted_game = game(&wanted.title, wanted.year);
        wanted_game.about.aliases = wanted.aliases.into_iter().map(palantarr_sdk::TitleAlias::new).collect();
        judge_releases(&wanted_game, &results, &[taken])[0].rejected.is_none()
    });
}

#[derive(Deserialize)]
struct PlatformCase {
    name: String,
    platform: String,
    release: String,
    refused: bool,
}

/// Each case: a game wanted on a platform, and a release of its title; is it
/// refused as another platform's?
#[test]
fn platform_corpus_refuses_another_platforms_file() {
    let cases: Vec<PlatformCase> = serde_json::from_str(include_str!("platform_corpus.json")).unwrap();
    assert!(!cases.is_empty());
    let wrong: Vec<String> = cases
        .into_iter()
        .filter_map(|case| {
            let wanted = GameRecord { platform: case.platform, ..game("Waternet", None) };
            let offered = Release {
                title: case.release,
                download_url: Some("https://idx/waternet".into()),
                ..Default::default()
            };
            let taken = palantarr_sdk::ReleaseScore { accepted: true, ..Default::default() };
            let rejected = judge_releases(&wanted, &[offered], &[taken])[0].rejected.clone();
            (rejected.is_some() != case.refused).then(|| format!("{}: {rejected:?}", case.name))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_game_search_that_fails_says_why_and_is_recorded_once_in_history() {
    let game = GameRecord {
        id: "g".into(),
        about: Described { title: "Some Game".into(), ..Default::default() },
        platform: "snes".into(),
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    };
    let indexer_failed = json!({ "answers": [], "failures": [{ "plugin": "idx-a", "error": "timed out" }] });
    for (answer, says) in [(Some(indexer_failed), "idx-a: timed out"), (None, "broker down")] {
        FakeServer::serving(async {
            let host = broker_answering(answer).await;
            let plugin = Games::default();
            for _ in 0..2 {
                let grab = plugin.search_and_grab_on(&host, &mut game.clone()).await.unwrap();
                let why = grab.failed.expect("a failure, not nothing found");
                assert!(why.contains(says), "{why}");
            }
            let failed: Vec<_> =
                plugin.list_history().await.unwrap().into_iter().filter(|h| h.event_type == "failed").collect();
            assert_eq!(failed.len(), 1, "{says}: {failed:?}");
            assert_eq!(failed[0].title, "Some Game");
        })
        .await;
    }
}

#[tokio::test]
async fn a_requested_game_the_catalogue_couldnt_be_asked_about_says_why_in_history() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| match palantarr_manager::testing::quality(req) {
        Some(q) => Ok(q),
        None => Err("not granted catalogue.lookup".into()),
    });
    server
        .within(async {
            let plugin = Games::default();
            plugin.request_game(&ItemRef::new("game", "igdb-99")).await.unwrap();
            let history = plugin.list_history().await.unwrap();
            let said = |h: &palantarr_sdk::HistoryEntry| {
                let d = h.details.as_deref().unwrap_or_default();
                h.title == "igdb-99"
                    && d.contains("Couldn't look up igdb-99")
                    && d.contains("not granted catalogue.lookup")
            };
            assert!(history.iter().any(said), "{history:?}");
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_for_a_wanted_game_is_imported_and_its_progress_shown_meanwhile() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("download");
            let lib = tmp.path().join("library");
            let dl = tmp.path().join("downloads");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = GamesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..GamesConfig::default()
            };
            let plugin = Games::default();
            let wanted = |id: &str, title: &str| GameRecord {
                id: id.into(),
                about: Described { title: title.into(), year: Some(2001), ..Default::default() },
                platform: "gba".into(),
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.games.put(&wanted("igdb-99", "Golden Sun")).await.unwrap();
            plugin.games.put(&wanted("igdb-7", "Advance Wars")).await.unwrap();

            // Meanwhile: one download says which game it's for; another, untagged, by its name.
            let tagged = Download {
                id: "abc".into(),
                title: "golden_sun".into(),
                status: "downloading".into(),
                progress: 42.0,
                media_type: Some("game".into()),
                item_id: Some("igdb-99".into()),
                ..Default::default()
            };
            let named = Download {
                id: "def".into(),
                title: "Advance.Wars.2001-GROUP".into(),
                status: "paused".into(),
                progress: 7.0,
                ..Default::default()
            };
            let queue = json!(plugin.queue(&[tagged.clone(), named]).await.unwrap());
            let row = |id: &str| queue["items"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone();
            assert_eq!(
                (row("igdb-99")["status"].clone(), row("igdb-99")["progress"].clone()),
                (json!("downloading"), json!(42.0))
            );
            assert_eq!(
                (row("igdb-7")["status"].clone(), row("igdb-7")["progress"].clone()),
                (json!("paused"), json!(7.0))
            );

            // Another media type's download is not a game.
            let file = dl.join("golden_sun.gba");
            std::fs::write(&file, b"gba-rom-bytes-12345").unwrap();
            let done = Download {
                status: "completed".into(),
                progress: 100.0,
                path: Some(file.to_string_lossy().into_owned()),
                ..tagged
            };
            let elsewhere = Download { media_type: Some("movie".into()), ..done.clone() };
            plugin
                .on_event_with(&cfg, &elsewhere.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client"))
                .await
                .unwrap();
            assert_eq!(plugin.games.get("igdb-99").await.unwrap().unwrap().status, "wanted");

            // Finished: the file it names is imported for that game; a library
            // it can't write to is a failure, not a quiet skip.
            let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            let blocked = dl.join("not-a-folder");
            std::fs::write(&blocked, b"").unwrap();
            let unwritable = GamesConfig { library_root: blocked.to_string_lossy().into_owned(), ..cfg.clone() };
            assert!(plugin.on_event_with(&unwritable, &event).await.is_err());
            plugin.on_event_with(&cfg, &event).await.unwrap();
            let game = plugin.games.get("igdb-99").await.unwrap().unwrap();
            assert_eq!(game.status, "owned");
            assert!(lib.join(game.file_path.unwrap()).is_file());
            // Announced by the media root's names: its sidecar is written beside it.
            palantarr_manager::testing::assert_arrivals_in_media_root(&server, &lib);

            // One its system's gamelist can't list says so, and one with
            // another game in it says which, and keeps its files.
            std::fs::create_dir_all(lib.join("gba")).unwrap();
            let list = lib.join("gba/gamelist.xml");
            let _ = std::fs::remove_file(&list);
            std::fs::create_dir_all(&list).unwrap();
            let both = dl.join("advance_wars");
            std::fs::create_dir_all(&both).unwrap();
            std::fs::write(both.join("Advance Wars (USA).gba"), b"gba-rom-bytes-1234567890").unwrap();
            std::fs::write(both.join("Metroid Fusion (USA).gba"), b"gba-rom").unwrap();
            let done = Download {
                id: "both".into(),
                title: "advance_wars".into(),
                path: Some(both.to_string_lossy().into_owned()),
                item_id: Some("igdb-7".into()),
                ..done
            };
            let event = done.event(events::DOWNLOAD_COMPLETED).stamped("2".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            let history = plugin.list_history().await.unwrap();
            let said = |what: &str| {
                history
                    .iter()
                    .any(|h| h.title == "Advance Wars" && h.details.as_deref().is_some_and(|d| d.contains(what)))
            };
            assert!(said("gamelist") && said("Metroid Fusion (USA).gba"), "{history:?}");
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_that_is_no_game_file_is_not_imported_whatever_it_names() {
    FakeServer::serving(async {
        let tmp = TempDir::new("not-a-game");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&dl).unwrap();
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        let wanted = GameRecord {
            id: "igdb-99".into(),
            about: Described { title: "Golden Sun".into(), year: Some(2001), ..Default::default() },
            platform: "gba".into(),
            status: "wanted".into(),
            monitored: true,
            ..Default::default()
        };
        plugin.games.put(&wanted).await.unwrap();

        // A file of any other kind, named as the game's download: not taken.
        let file = dl.join("golden_sun.txt");
        std::fs::write(&file, b"not a game").unwrap();
        let done = Download {
            id: "abc".into(),
            title: "golden_sun".into(),
            status: "completed".into(),
            media_type: Some("game".into()),
            item_id: Some("igdb-99".into()),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert!(plugin.import_finished(&cfg, &done).await.unwrap().is_none());
        plugin
            .on_event_with(&cfg, &done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client"))
            .await
            .unwrap();
        assert_eq!(plugin.games.get("igdb-99").await.unwrap().unwrap().status, "wanted");
        assert!(file.is_file());
    })
    .await;
}

#[tokio::test]
async fn a_finished_download_outside_the_downloads_folder_is_not_imported() {
    FakeServer::serving(async {
        let tmp = TempDir::new("outside-downloads");
        let (lib, dl, other) = (tmp.path().join("library"), tmp.path().join("downloads"), tmp.path().join("other"));
        for dir in [&lib, &dl, &other] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        let file = other.join("Some.Game.2001.sfc");
        std::fs::write(&file, b"some-game-bytes").unwrap();
        let done = Download {
            id: "abc".into(),
            title: "Some.Game.2001".into(),
            status: "completed".into(),
            media_type: Some("game".into()),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };
        plugin
            .on_event_with(&cfg, &done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client"))
            .await
            .unwrap();
        assert!(plugin.games.list().await.unwrap().is_empty());
        assert!(file.is_file());
    })
    .await;
}

#[tokio::test]
async fn a_game_a_finished_download_names_by_its_release_is_filed_by_its_title() {
    FakeServer::serving(async {
        let tmp = TempDir::new("release-named");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        let release = "Some.Game.2001.MULTi5-GRP";
        let folder = dl.join(release);
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("setup.zip"), b"some-game-bytes").unwrap();
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        let plugin = Games::default();

        // The client calls it by its release name, and says nothing of the game.
        let done = Download {
            id: "abc".into(),
            title: release.into(),
            status: "completed".into(),
            progress: 100.0,
            media_type: Some("game".into()),
            path: Some(folder.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
        plugin.on_event_with(&cfg, &event).await.unwrap();

        let games = plugin.games.list().await.unwrap();
        assert_eq!(
            games.iter().map(|g| (g.about.title.as_str(), g.about.year)).collect::<Vec<_>>(),
            [("Some Game", Some(2001))]
        );
        let file = games[0].file_path.clone().unwrap();
        assert!(file.ends_with("/Some Game (2001)/Some Game.zip"), "{file}");
        assert!(lib.join(file).is_file());
    })
    .await;
}

#[tokio::test]
async fn a_download_another_plugin_started_is_imported_only_when_handed_over() {
    FakeServer::serving(async {
        let tmp = TempDir::new("handed-over");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        let release = "Some.Game.2001.MULTi5-GRP";
        let folder = dl.join(release);
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("setup.zip"), b"some-game-bytes").unwrap();
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        let plugin = Games::default();

        // Its client names a title Games doesn't keep: not Games' to import.
        let done = Download {
            id: "abc".into(),
            title: release.into(),
            status: "completed".into(),
            media_type: Some("game".into()),
            item_id: Some("wish-game-some-game".into()),
            path: Some(folder.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let event = done.clone().event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
        plugin.on_event_with(&cfg, &event).await.unwrap();
        assert!(plugin.games.list().await.unwrap().is_empty());

        // Handed over by the plugin that started it, it is, by its name.
        let handed = Download { item_id: None, ..done };
        let game = plugin.import_finished(&cfg, &handed).await.unwrap().unwrap();
        assert_eq!((game.about.title.as_str(), game.about.year), ("Some Game", Some(2001)));
        assert_eq!(plugin.games.list().await.unwrap().len(), 1);

        // Picked in the Inbox: as picked, on the platform its file is for.
        let rom = dl.join("x81.sfc");
        std::fs::write(&rom, b"homebrew-rom").unwrap();
        let picked = Download {
            id: "inbox".into(),
            title: "x81.sfc".into(),
            status: "completed".into(),
            path: Some(rom.to_string_lossy().into_owned()),
            identified: Some(palantarr_sdk::Candidate {
                media_type: "game".into(),
                title: "Star Hopper".into(),
                year: Some(2019),
                ..Default::default()
            }),
            ..Default::default()
        };
        let game = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
        assert_eq!((game.about.title.as_str(), game.about.year), ("Star Hopper", Some(2019)));
        assert_eq!(game.platform, "snes");
    })
    .await;
}

/// A download Games has no game for is named by what its file is: the DAT
/// listing it, else the game kept that it's a copy of, not its file's name.
#[tokio::test]
async fn a_download_is_the_game_its_dat_entry_or_a_kept_copy_says_not_its_name() {
    FakeServer::serving(async {
        let tmp = TempDir::new("import-identified");
        let (lib, dl, cfg) = with_dats(&tmp);
        let plugin = Games::default();

        // Its SHA-1 is in a DAT: that game, on the platform its file is for.
        let rom = dl.join("a3f9c1e07b2d4e6f8a9b.gba");
        std::fs::write(&rom, b"star-hopper-rom").unwrap();
        let game = plugin.import_finished(&cfg, &finished("a3f9c1e07b2d4e6f8a9b", &rom)).await.unwrap().unwrap();
        assert_eq!((game.about.title.as_str(), game.platform.as_str()), ("Star Hopper", "gba"));
        assert!(lib.join(game.file_path.unwrap()).is_file());

        // A copy of a game kept: that game, not another named for its file.
        plugin.games.put(&moonlit_harbor()).await.unwrap();
        let copy = dl.join("rom.sfc");
        std::fs::write(&copy, b"moonlit-harbor-rom").unwrap();
        let game = plugin.import_finished(&cfg, &finished("rom", &copy)).await.unwrap().unwrap();
        assert_eq!(game.id, "snes-moonlit");
        assert_eq!(plugin.games.list().await.unwrap().len(), 2);
    })
    .await;
}

#[tokio::test]
async fn a_download_import_asks_the_catalogue_and_hints_once() {
    let server = FakeServer::start().await;
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        seen.lock().unwrap().push(req.capability.clone());
        Ok(BrokerResponse::default())
    });
    server
        .within(async {
            let tmp = TempDir::new("asked-once");
            let (_, dl, cfg) = with_dats(&tmp);
            let rom = dl.join("a3f9c1e07b2d4e6f8a9b.gba");
            std::fs::write(&rom, b"star-hopper-rom").unwrap();
            let plugin = Games::default();
            let game = plugin.import_finished(&cfg, &finished("a3f9c1e07b2d4e6f8a9b", &rom)).await.unwrap().unwrap();
            assert_eq!(game.about.title, "Star Hopper");
        })
        .await;
    let mut asked = asked.lock().unwrap().clone();
    let all = asked.len();
    asked.sort();
    asked.dedup();
    assert_eq!(all, asked.len(), "each asked once: {asked:?}");
    assert!(asked.iter().any(|c| c == "identify.hints"), "{asked:?}");
}

/// Fetched for one game, a file the DAT says is another waits for a
/// person; their pick is imported as picked, its history saying what the
/// file disagrees with.
#[tokio::test]
async fn a_download_that_reads_as_another_game_waits_for_a_person_until_they_pick() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("import-held");
            let (lib, dl, cfg) = with_dats(&tmp);
            let plugin = Games::default();
            let wanted = GameRecord {
                id: "gba-golden-sun".into(),
                about: Described { title: "Golden Sun".into(), year: Some(2001), ..Default::default() },
                platform: "gba".into(),
                status: "downloading".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.games.put(&wanted).await.unwrap();
            let file = dl.join("Golden Sun (USA).gba");
            std::fs::write(&file, b"star-hopper-rom").unwrap();
            let d = Download { item_id: Some(wanted.id.clone()), ..finished("Golden.Sun.USA-GRP", &file) };

            // Fetched as Golden Sun, its DAT entry is Star Hopper's: held.
            assert!(plugin.import_finished(&cfg, &d).await.unwrap().is_none());
            assert!(file.exists());
            assert_eq!(plugin.games.get(&wanted.id).await.unwrap().unwrap().status, "downloading");
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!(review.importer, "palantarr-games");
            assert!(review.asks.contains("reads as Star Hopper"), "{review:?}");
            assert!(review.candidates.iter().any(|c| c.title == "Golden Sun"), "{review:?}");
            assert_eq!(plugin.list_history().await.unwrap()[0].event_type, "held");

            // A person's pick is imported as it, the disagreement reported.
            let picked = Download {
                identified: review.candidates.into_iter().find(|c| c.title == "Golden Sun"),
                item_id: None,
                ..d
            };
            let game = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!(game.id, "gba-golden-sun");
            assert!(lib.join(game.file_path.unwrap()).is_file());
            assert!(reviewed.lock().unwrap().is_empty(), "asked once");
            let history = plugin.list_history().await.unwrap();
            let imported = history.iter().find(|h| h.event_type == "imported").unwrap();
            let said = imported.details.as_deref().unwrap_or_default();
            assert!(said.contains("the file disagrees") && said.contains("reads as Star Hopper"), "{history:?}");
        })
        .await;
}

#[tokio::test]
async fn a_person_sees_a_games_releases_judged_and_grabs_the_one_they_pick() {
    let server = FakeServer::start().await;
    let release =
        |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}"), "protocol": "torrent" });
    let found = json!({ "results": [
        release("Other Game (USA).sfc"),
        release("Some Game (Japan).sfc"),
        release("Some Game (USA).sfc"),
        { "title": "Some Game (Europe).sfc", "protocol": "torrent" },
    ] });
    let asked = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        kept.lock().unwrap().push(json!({ "capability": req.capability, "payload": req.payload }));
        let payload = match req.capability.as_str() {
            "indexer.search" => found.clone(),
            _ => json!({ "id": "taken" }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    let host = server.host();
    let plugin = Games::default();
    server
        .within(async {
            let mut game = GameRecord {
                id: "g".into(),
                about: Described { title: "Some Game".into(), ..Default::default() },
                platform: "snes".into(),
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.games.put(&game).await.unwrap();
            plugin.games.block(&mut game, "Some Game (Japan).sfc", "bad dump").await.unwrap();

            let found = plugin.releases_on(&host, "g").await.unwrap();
            let judged: Vec<_> =
                found.releases.iter().map(|j| (j.candidate.title.as_str(), j.rejected.as_deref())).collect();
            assert_eq!(
                judged,
                [
                    ("Some Game (USA).sfc", None),
                    ("Other Game (USA).sfc", Some("not this game")),
                    ("Some Game (Japan).sfc", Some("blocklisted")),
                    ("Some Game (Europe).sfc", Some("nothing to fetch")),
                ]
            );
            let queries: Vec<_> = asked.lock().unwrap().iter().map(|a| a["payload"]["query"].clone()).collect();
            assert_eq!(queries, [json!("Some Game")]);

            // A person may take one the search wouldn't.
            let picked: Release = found.releases[2].candidate.clone();
            assert!(plugin.grab_on(&host, "g", picked.clone()).await.unwrap());
            let game = plugin.games.get("g").await.unwrap().unwrap();
            assert_eq!((game.status.as_str(), game.grabs.grabbed.clone()), ("downloading", vec![picked.title.clone()]));
            let submitted: Vec<_> = asked
                .lock()
                .unwrap()
                .iter()
                .filter(|a| a["capability"] == "download.submit")
                .map(|a| a["payload"]["name"].clone())
                .collect();
            assert_eq!(submitted, [json!(picked.title)]);
            let grabbed: Vec<_> =
                plugin.list_history().await.unwrap().into_iter().filter(|h| h.event_type == "grabbed").collect();
            assert_eq!(grabbed.len(), 1, "{grabbed:?}");
            assert_eq!(grabbed[0].title, "Some Game");
        })
        .await;
}

#[tokio::test]
async fn picking_a_release_needs_someone_who_manages_plugins() {
    let plugin = Games::default();
    // Not called for anyone: refused, not let through.
    for (method, path) in [("GET", "releases"), ("POST", "grab"), ("POST", "import"), ("POST", "blocklist")] {
        let r = plugin
            .app(palantarr_sdk::AppRequest {
                method: method.into(),
                path: path.into(),
                query: Default::default(),
                body: None,
            })
            .await;
        assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::Forbidden(_))), "{path}: {r:?}");
    }
    let r = plugin.handle_capability("library.import", json!({})).await;
    assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::Forbidden(_))), "{r:?}");
}

#[tokio::test]
async fn the_feed_grabs_the_releases_wanted_games_take_and_nothing_else() {
    let server = FakeServer::start().await;
    let feed =
        json!([release("Other Game (USA).sfc"), release("Some Game (USA).sfc"), release("Owned Game (USA).sfc"),]);
    let (asked, submitted) = indexer_and_client(&server, feed, |_| None);
    let plugin = Games::default();
    server
        .within(async {
            for (id, title, status) in [("a", "Some Game", "wanted"), ("b", "Owned Game", "owned")] {
                let game = GameRecord {
                    id: id.into(),
                    about: Described { title: title.into(), ..Default::default() },
                    platform: "snes".into(),
                    status: status.into(),
                    monitored: true,
                    ..Default::default()
                };
                plugin.games.put(&game).await.unwrap();
            }

            let synced = plugin.rss_sync().await.unwrap();
            assert_eq!((synced.releases, synced.grabbed), (3, 1));
            assert_eq!(*submitted.lock().unwrap(), ["Some Game (USA).sfc"]);
            assert_eq!(*asked.lock().unwrap(), [""], "one feed, no terms");
            assert_eq!(plugin.games.get("a").await.unwrap().unwrap().status, "downloading");
            let said = plugin.list_history().await.unwrap();
            let details = said[0].details.as_deref().unwrap_or_default();
            assert!(details.starts_with("Grabbed Some Game (USA).sfc (from the feed, score "), "{details}");
        })
        .await;
}

#[tokio::test]
async fn a_game_below_its_cutoff_is_upgraded_and_one_at_it_is_not() {
    let server = FakeServer::start().await;
    let cutoff = palantarr_manager::testing::CUTOFF;
    let found = json!([
        release("Some Game (USA) [HDTV 720p].iso"),
        release(&format!("Some Game (USA) [{cutoff}].iso")),
        release(&format!("Other Game (USA) [{cutoff}].iso")),
    ]);
    let (asked, submitted) = indexer_and_client(&server, found, |_| None);
    server
        .within(async {
            let tmp = TempDir::new("cutoff");
            let (lib, dl, recycle) =
                (tmp.path().join("library"), tmp.path().join("downloads"), tmp.path().join("recycle"));
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = GamesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                recycle_dir: recycle.to_string_lossy().into_owned(),
                rename_template: "{platform}/{title} [{quality}].{ext}".into(),
                ..GamesConfig::default()
            };
            let plugin = Games::default();
            let wanted = |id: &str, title: &str| GameRecord {
                id: id.into(),
                about: Described { title: title.into(), ..Default::default() },
                platform: "pc".into(),
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            let download = |name: &str| {
                let file = dl.join(name);
                std::fs::write(&file, name.as_bytes()).unwrap();
                file
            };

            // Below the cutoff: on hand, and still wanted for a better one.
            let below = download("Some Game (USA) [HDTV 720p].iso");
            let some = plugin.import_file_with(&cfg, &below, wanted("a", "Some Game")).await.unwrap();
            assert_eq!((some.status.as_str(), some.quality.as_deref()), ("cutoff_unmet", Some("HDTV 720p")));
            assert_eq!(some.quality_profile, "default", "as the quality plugin names it");
            let old = lib.join(some.file_path.clone().unwrap());
            // At it: owned, and left be.
            let at = download(&format!("Other Game (USA) [{cutoff}].iso"));
            let other = plugin.import_file_with(&cfg, &at, wanted("b", "Other Game")).await.unwrap();
            assert_eq!(other.status, "owned");

            let summary = plugin.search_wanted(None).await.unwrap();
            assert_eq!((summary.searched, summary.grabbed), (1, 1));
            assert_eq!(*asked.lock().unwrap(), ["Some Game"]);
            let upgrade = format!("Some Game (USA) [{cutoff}].iso");
            assert_eq!(*submitted.lock().unwrap(), std::slice::from_ref(&upgrade), "only a better one");

            // The upgrade arrives: owned, the file it replaces recycled.
            let kept = plugin.games.get("a").await.unwrap().unwrap();
            let now = plugin.import_file_with(&cfg, &download(&upgrade), kept).await.unwrap();
            assert_eq!(now.status, "owned");
            assert!(!old.exists(), "the replaced file is left at {old:?}");
            assert!(recycle.exists());
        })
        .await;
}

/// What a games manager exports: one owned with its file, one wanted.
fn exported_games() -> serde_json::Value {
    json!({ "titles": [
        { "title": "Chrono Trigger", "year": 1995, "monitored": false, "external_ids": { "igdb": "1020" },
          "profile": "Games", "genres": ["RPG"], "tags": ["favorites"], "fields": { "platform": "SNES" },
          "file": { "path": "snes/Chrono Trigger (1995)/Chrono Trigger.sfc", "size_bytes": 4194304 } },
        { "title": "Golden Sun", "year": 2001, "monitored": true, "external_ids": { "igdb": "1234" },
          "fields": { "released_on": ["GBA"] }, "released": "2001-08-01" }
    ] })
}

#[tokio::test]
async fn another_managers_games_import_with_a_dry_run_and_again_unchanged() {
    palantarr_manager::testing::with_quality(async {
        let answer = json!({ "answers": [{ "plugin": "games-manager", "payload": exported_games() }], "failures": [] });
        let host = broker_answering(Some(answer)).await;
        let plugin = Games::default();
        let cfg = GamesConfig::default();
        let dry = palantarr_sdk::LibraryImportRequest { dry_run: true, ..Default::default() };

        // 1. A dry run says what it would do and changes nothing.
        let preview = plugin.import_on(&host, &cfg, &dry).await.expect("dry run");
        assert_eq!((preview.from.as_str(), preview.total, preview.created), ("games-manager", 2, 2));
        let given: Vec<(&str, &str)> = preview.titles.iter().map(|t| (t.id.as_str(), t.profile.as_str())).collect();
        assert_eq!(given, [("snes-igdb-1020", "Games"), ("gba-igdb-1234", "default")]);
        assert!(plugin.games.list().await.unwrap().is_empty(), "a dry run writes nothing");

        // 2. The import files each under its platform, owned or wanted.
        let apply = palantarr_sdk::LibraryImportRequest { dry_run: false, ..dry };
        let applied = plugin.import_on(&host, &cfg, &apply).await.expect("import");
        assert_eq!((applied.created, applied.updated), (2, 0));
        let owned = plugin.games.get("snes-igdb-1020").await.unwrap().expect("imported");
        assert_eq!((owned.status.as_str(), owned.platform.as_str()), ("owned", "snes"));
        assert_eq!(owned.file_path.as_deref(), Some("snes/Chrono Trigger (1995)/Chrono Trigger.sfc"));
        assert_eq!((owned.size_bytes, owned.quality_profile.as_str()), (Some(4194304), "Games"));
        assert_eq!(owned.about.genres, ["RPG"]);
        let wanted = plugin.games.get("gba-igdb-1234").await.unwrap().expect("imported");
        assert_eq!((wanted.status.as_str(), wanted.platform.as_str()), ("wanted", "gba"));
        assert_eq!(wanted.about.release_date.as_deref(), Some("2001-08-01"));

        // 3. Again: unchanged, nothing doubled.
        let rerun = plugin.import_on(&host, &cfg, &apply).await.expect("rerun");
        assert_eq!((rerun.created, rerun.updated, rerun.unchanged), (0, 0, 2));
        assert_eq!(plugin.games.list().await.unwrap().len(), 2);
    })
    .await;
}

/// The DAT files are read on a blocking thread, not the runtime's: here
/// with no game to scan, nothing else is read.
#[test]
fn a_scan_reads_its_dat_files_off_the_runtime() {
    let (rt, started) = palantarr_manager::testing::counting_blocking();
    rt.block_on(FakeServer::serving(async {
        let tmp = TempDir::new("scan-blocking");
        let dats = tmp.path().join("dats");
        std::fs::create_dir_all(&dats).unwrap();
        std::fs::write(dats.join("snes.dat"), "<datafile></datafile>").unwrap();
        // An empty library: one to scan, with nothing in it.
        std::fs::create_dir_all(tmp.path().join("library")).unwrap();
        let cfg = GamesConfig {
            library_root: tmp.path().join("library").to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            own: GameSettings { dat_dir: Some(dats.to_string_lossy().into_owned()), ..GameSettings::default() },
            ..GamesConfig::default()
        };
        let summary = Games::default().scan_library_with(&cfg).await.expect("scan succeeds");
        assert_eq!(summary.scanned_files, 0);
    }));
    assert!(started.load(std::sync::atomic::Ordering::SeqCst) > 0);
}

#[test]
fn a_scan_job_says_what_the_scan_did_and_fails_with_what_failed() {
    use palantarr_plugin_palantarr_games::ScanSummary;
    let done = ScanSummary { scanned_files: 3, matched: 2, imported_downloads: 1, total: 2, ..Default::default() };
    let job = done.outcome(&Games::SCANNING);
    assert!(job.ok, "{job:?}");
    assert_eq!(job.message, "Scanned 3 file(s), 2 DAT match(es), 1 import(s); 2 total game(s).");
    let failed = ScanSummary { failures: vec!["x: permission denied".into()], ..done }.outcome(&Games::SCANNING);
    assert!(!failed.ok && failed.message.ends_with("1 failed: x: permission denied."), "{failed:?}");
}

#[tokio::test]
async fn a_rom_is_hashed_again_only_when_its_file_changed() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-rehash");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        let rom = lib.join("snes/Starlight Odyssey (Homebrew).sfc");
        std::fs::write(&rom, b"a rom").unwrap();
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        let plugin = Games::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let first = plugin.games.list().await.unwrap();

        // As it was, it isn't read: held where nothing can read it, the scan
        // still knows it.
        {
            let _locked = palantarr_manager::testing::Unreadable::file(&rom);
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert!(summary.failures.is_empty(), "{summary:?}");
        }
        assert_eq!(plugin.games.list().await.unwrap(), first);

        // Changed, its size the same: read again.
        let was = std::fs::metadata(&rom).unwrap().modified().unwrap();
        std::fs::write(&rom, b"b rom").unwrap();
        let file = std::fs::File::options().write(true).open(&rom).unwrap();
        file.set_modified(was + std::time::Duration::from_secs(60)).unwrap();
        drop(file);
        plugin.scan_library_with(&cfg).await.unwrap();
        let games = plugin.games.list().await.unwrap();
        let sha1 = palantarr_manager::hash::hashes(&b"b rom"[..]).unwrap().sha1;
        assert_eq!(games.iter().map(|g| g.sha1.clone()).collect::<Vec<_>>(), [Some(sha1)]);
    })
    .await;
}

#[tokio::test]
async fn a_rom_that_cant_be_read_is_counted_and_a_failure_of_the_scan() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-unreadable");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(lib.join("snes")).unwrap();
        let rom = lib.join("snes/Locked Away (Homebrew).sfc");
        std::fs::write(&rom, b"a rom").unwrap();
        std::fs::write(lib.join("snes/Readable (Homebrew).sfc"), b"another rom").unwrap();
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        let _locked = palantarr_manager::testing::Unreadable::file(&rom);
        let summary = Games::default().scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.scanned_files, summary.total), (2, 1), "{summary:?}");
        assert_eq!(summary.failures.len(), 1, "{summary:?}");
        assert!(summary.failures[0].contains("Locked Away"), "{summary:?}");
    })
    .await;
}

/// Known for a game's only by its header, it can't be passed over as no
/// game's when that can't be read.
#[tokio::test]
async fn a_download_whose_header_cant_be_read_is_a_failure_of_the_scan() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-unread-header");
        let (lib, downloads) = (tmp.path().join("library"), tmp.path().join("downloads"));
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&downloads).unwrap();
        let rom = downloads.join("Locked Away.md");
        std::fs::write(&rom, b"a rom").unwrap();
        let cfg = GamesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: downloads.to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..GamesConfig::default()
        };
        assert!(Games::default().scan_library_with(&cfg).await.unwrap().failures.is_empty());
        let _locked = palantarr_manager::testing::Unreadable::file(&rom);
        let summary = Games::default().scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.failures.len(), 1, "{summary:?}");
        assert!(summary.failures[0].contains("Locked Away"), "{summary:?}");
    })
    .await;
}

#[tokio::test]
async fn a_dat_that_cant_be_read_is_a_failure_of_the_scan() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-dat-unreadable");
        let (lib, _, cfg) = with_dats(&tmp);
        let dats = tmp.path().join("dats");
        std::fs::write(dats.join("broken.dat"), "not a dat <").unwrap();
        std::fs::write(dats.join("locked.dat"), "<datafile></datafile>").unwrap();
        std::fs::create_dir_all(lib.join("gba")).unwrap();
        std::fs::write(lib.join("gba/Star Hopper.gba"), b"star-hopper-rom").unwrap();
        let _locked = palantarr_manager::testing::Unreadable::file(&dats.join("locked.dat"));
        let summary = Games::default().scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.matched, 1, "the DAT it could read still matches: {summary:?}");
        assert_eq!(summary.failures.len(), 2, "{summary:?}");
        assert!(summary.failures[0].contains("broken.dat"), "{summary:?}");
        assert!(summary.failures[1].contains("locked.dat"), "{summary:?}");
    })
    .await;
}

/// Settings for a library and downloads folder under `tmp`, and no DATs.
fn folders(tmp: &TempDir) -> GamesConfig {
    let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
    std::fs::create_dir_all(lib.join("gba")).unwrap();
    std::fs::create_dir_all(&dl).unwrap();
    GamesConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: dl.to_string_lossy().into_owned(),
        recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
        ..GamesConfig::default()
    }
}

/// The ids Games keeps its one game by, each way it came in.
async fn ids_kept(plugin: &Games) -> Vec<String> {
    plugin.games.list().await.unwrap().into_iter().map(|g| g.id).collect()
}

/// A game requested, scanned, grabbed or imported from another manager is
/// kept by one id: the same game, known as well, lands on the same record.
#[tokio::test]
async fn a_game_is_kept_by_one_id_however_it_comes_in() {
    let mut ids = vec![];

    // Requested, the catalogue naming it.
    let server = FakeServer::start().await;
    server.answer_broker(|req| {
        let payload = if req.capability == "catalogue.lookup" {
            json!({ "item": { "id": "c-1", "media_type": "game", "title": "Star Hopper" } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    let requested = server
        .within(async {
            let plugin = Games::default();
            let asked = ItemRef { variant: Some("gba".into()), ..ItemRef::new("game", "c-1") };
            plugin.request_game(&asked).await.unwrap();
            ids_kept(&plugin).await
        })
        .await;
    ids.push(("requested", requested));

    // Scanned in the library.
    let scanned = FakeServer::serving(async {
        let tmp = TempDir::new("one-id-scan");
        let cfg = folders(&tmp);
        std::fs::write(tmp.path().join("library/gba/Star Hopper.gba"), b"a rom").unwrap();
        let plugin = Games::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        ids_kept(&plugin).await
    })
    .await;
    ids.push(("scanned", scanned));

    // Grabbed: a finished download for no game kept.
    let grabbed = FakeServer::serving(async {
        let tmp = TempDir::new("one-id-grab");
        let cfg = folders(&tmp);
        let file = tmp.path().join("downloads/Star Hopper.gba");
        std::fs::write(&file, b"a rom").unwrap();
        let event = finished("Star Hopper", &file).event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
        let plugin = Games::default();
        plugin.on_event_with(&cfg, &event).await.unwrap();
        ids_kept(&plugin).await
    })
    .await;
    ids.push(("grabbed", grabbed));

    // Imported from another manager.
    let imported = palantarr_manager::testing::with_quality(async {
        let export = json!({ "titles": [{ "title": "Star Hopper", "fields": { "platform": "GBA" } }] });
        let answer = json!({ "answers": [{ "plugin": "games-manager", "payload": export }], "failures": [] });
        let host = broker_answering(Some(answer)).await;
        let plugin = Games::default();
        let apply = palantarr_sdk::LibraryImportRequest::default();
        plugin.import_on(&host, &GamesConfig::default(), &apply).await.unwrap();
        ids_kept(&plugin).await
    })
    .await;
    ids.push(("imported", imported));

    for (how, kept) in &ids {
        assert_eq!(kept, &["gba-star-hopper"], "{how}: {ids:?}");
    }
}

/// Where Star Hopper's file is placed in the library, and its bytes.
const STAR_HOPPER: (&str, &[u8]) = ("gba/Star Hopper (2021)/Star Hopper.gba", b"star-hopper-rom");

/// Star Hopper requested by its IGDB id: wanted, its release grabbed.
fn star_hopper_requested() -> GameRecord {
    let mut rec = GameRecord {
        id: "gba-igdb-7".into(),
        about: Described {
            title: "Star Hopper".into(),
            year: Some(2021),
            external_ids: [("igdb".to_owned(), "7".to_owned())].into(),
            ..Default::default()
        },
        platform: "gba".into(),
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    };
    rec.grabs.grabbed("Star Hopper (v1.3).gba");
    rec
}

/// The one game kept, holding Star Hopper's file: the requested one, its
/// ids, the release its file came from, and the scanned one's id among
/// those it's asked by.
async fn one_star_hopper(plugin: &Games) {
    let kept = plugin.games.list().await.unwrap();
    assert_eq!(kept.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["gba-igdb-7"], "{kept:#?}");
    let one = &kept[0];
    assert_eq!(one.file_path.as_deref(), Some(STAR_HOPPER.0));
    assert_eq!(one.about.external_ids.get("igdb").map(String::as_str), Some("7"));
    assert_eq!(one.grabs.imported_name(), Some("Star Hopper (v1.3).gba"));
    assert!(one.asked_as.iter().any(|a| a == "gba-star-hopper-2021"), "{one:#?}");
}

/// A file the library holds already, under the game a scan named it, then
/// requested by its catalogue's id and downloaded again onto the same
/// path, is one game: the requested one, scanned again or not.
#[tokio::test]
async fn a_file_a_game_already_holds_is_never_a_second_game() {
    FakeServer::serving(async {
        let tmp = TempDir::new("one-file-one-game");
        let cfg = folders(&tmp);
        let lib = Path::new(&cfg.library_root);
        let (placed, rom) = STAR_HOPPER;
        std::fs::create_dir_all(lib.join(placed).parent().unwrap()).unwrap();
        std::fs::write(lib.join(placed), rom).unwrap();
        let plugin = Games::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(ids_kept(&plugin).await, ["gba-star-hopper-2021"]);

        plugin.games.put(&star_hopper_requested()).await.unwrap();
        let file = tmp.path().join("downloads/Star Hopper (v1.3).gba");
        std::fs::write(&file, rom).unwrap();
        let d = Download { item_id: Some("gba-igdb-7".into()), ..finished("Star Hopper (v1.3)", &file) };
        plugin.on_event_with(&cfg, &d.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client")).await.unwrap();
        one_star_hopper(&plugin).await;

        plugin.scan_library_with(&cfg).await.unwrap();
        one_star_hopper(&plugin).await;
    })
    .await;
}

/// Two games already kept for one file (as an import onto a file a scan
/// had named made them) are one again after a scan: the one with ids,
/// keeping them and its file's release.
#[tokio::test]
async fn two_games_kept_for_one_file_are_one_after_a_scan() {
    FakeServer::serving(async {
        let tmp = TempDir::new("one-file-healed");
        let cfg = folders(&tmp);
        let lib = Path::new(&cfg.library_root);
        let (placed, rom) = STAR_HOPPER;
        std::fs::create_dir_all(lib.join(placed).parent().unwrap()).unwrap();
        std::fs::write(lib.join(placed), rom).unwrap();
        let hashes = palantarr_manager::hash::hashes(rom).unwrap();
        let holding = |rec: GameRecord| GameRecord {
            status: "owned".into(),
            file_path: Some(placed.into()),
            sha1: Some(hashes.sha1.clone()),
            crc32: Some(hashes.crc32.clone()),
            size_bytes: Some(hashes.size),
            ..rec
        };
        let mut requested = holding(star_hopper_requested());
        requested.grabs.arrived(None);
        let scanned = holding(GameRecord {
            id: "gba-star-hopper-2021".into(),
            about: Described { title: "Star Hopper".into(), year: Some(2021), ..Default::default() },
            platform: "gba".into(),
            ..Default::default()
        });
        let plugin = Games::default();
        plugin.games.put(&scanned).await.unwrap();
        plugin.games.put(&requested).await.unwrap();

        plugin.scan_library_with(&cfg).await.unwrap();
        one_star_hopper(&plugin).await;
    })
    .await;
}

/// The Game Boy and Game Boy Color are platforms by default, each known by
/// its own extension and in EmulationStation's folder for it.
#[test]
fn the_game_boy_and_game_boy_color_are_platforms_by_default() {
    let settings = GameSettings::default();
    for ext in ["gb", "gbc"] {
        let keeping: Vec<_> =
            settings.platforms_keeping(ext).iter().map(|p| (p.id.as_str(), p.folder.as_str())).collect();
        assert_eq!(keeping, [(ext, ext)]);
    }
}

/// A requested game's platform is the one configured by the catalogue's
/// name for it (or the variant asked for), else that name as an id.
#[tokio::test]
async fn a_requested_game_is_on_the_platform_its_catalogue_names() {
    let cases = [
        (Some("Game Boy"), None, "gb"),
        (Some("Game Boy Color"), None, "gbc"),
        (Some("Game Boy Advance"), None, "gba"),
        (None, Some("game-boy-color"), "gbc"),
        (None, Some("gbc"), "gbc"),
        (Some("Table Top"), None, "table-top"),
    ];
    for (named, variant, platform) in cases {
        let server = FakeServer::start().await;
        server.answer_broker(move |req| {
            if let Some(q) = palantarr_manager::testing::quality(req) {
                return Ok(q);
            }
            let payload = if req.capability == "catalogue.lookup" {
                let fields = named.map_or(json!({}), |n| json!({ "released_on": [n] }));
                json!({ "item": { "id": "c-1", "media_type": "game", "title": "Star Hopper", "fields": fields } })
            } else {
                json!({ "items": [] })
            };
            Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
        });
        let kept = server
            .within(async {
                let plugin = Games::default();
                let asked = ItemRef { variant: variant.map(str::to_owned), ..ItemRef::new("game", "c-1") };
                plugin.request_game(&asked).await.unwrap();
                plugin.games.list().await.unwrap()
            })
            .await;
        let got: Vec<_> = kept.iter().map(|g| g.platform.as_str()).collect();
        assert_eq!(got, [platform], "{named:?} {variant:?}");
    }
}

/// A game kept by hand or a scan with its region in its title is the one
/// asked for by the catalogue's, not a second game; of two regions, the one
/// that's here.
#[tokio::test]
async fn a_game_kept_with_its_region_is_the_one_requested() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        let payload = if req.capability == "catalogue.lookup" {
            json!({ "item": { "id": "c-1", "media_type": "game", "title": "Star Hopper" } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    let kept = |id: &str, title: &str, file: Option<&str>| GameRecord {
        id: id.into(),
        about: palantarr_manager::Described { title: title.into(), ..Default::default() },
        platform: "gba".into(),
        status: if file.is_some() { "owned" } else { "wanted" }.into(),
        file_path: file.map(str::to_owned),
        ..Default::default()
    };
    server
        .within(async {
            let plugin = Games::default();
            plugin.games.put(&kept("japan", "Star Hopper (Japan)", None)).await.unwrap();
            plugin.games.put(&kept("usa", "Star Hopper (USA)", Some("gba/Star Hopper (USA).gba"))).await.unwrap();
            let asked = ItemRef { variant: Some("gba".into()), ..ItemRef::new("game", "c-1") };
            let outcome = plugin.request_game(&asked).await.unwrap();
            assert_eq!(outcome.status, palantarr_sdk::RequestStatus::Available, "{outcome:?}");
            assert_eq!(plugin.games.list().await.unwrap().len(), 2, "a second Star Hopper");
        })
        .await;
}

/// Two games kept that the one asked for may be by its name: the one whose
/// id it'd have is it, and what's kept of that isn't written over.
#[tokio::test]
async fn a_request_never_writes_over_the_game_kept_by_its_id() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| {
        let payload = if req.capability == "catalogue.lookup" {
            json!({ "item": { "id": "c-1", "media_type": "game", "title": "Star Hopper", "year": 2021 } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    let kept = |id: &str, title: &str, year: Option<i32>, file: &str| GameRecord {
        id: id.into(),
        about: palantarr_manager::Described { title: title.into(), year, ..Default::default() },
        platform: "gba".into(),
        status: "owned".into(),
        file_path: Some(file.into()),
        ..Default::default()
    };
    server
        .within(async {
            let plugin = Games::default();
            let first =
                kept("gba-star-hopper-2021", "Star Hopper", Some(2021), "gba/Star Hopper (2021)/Star Hopper.gba");
            plugin.games.put(&first).await.unwrap();
            let other = kept("japan", "Star Hopper (Japan)", None, "gba/Star Hopper (Japan).gba");
            plugin.games.put(&other).await.unwrap();
            let asked = ItemRef { variant: Some("gba".into()), ..ItemRef::new("game", "c-1") };
            let outcome = plugin.request_game(&asked).await.unwrap();
            assert_eq!(outcome.status, palantarr_sdk::RequestStatus::Available, "{outcome:?}");
            let now = plugin.games.get(&first.id).await.unwrap().unwrap();
            assert_eq!((now.file_path, now.asked_as), (first.file_path, vec!["c-1".to_owned()]));
        })
        .await;
}

#[tokio::test]
async fn a_requested_game_keeps_the_catalogues_tags_and_the_library_shows_them() {
    use palantarr_sdk::runtime::Plugin as _;

    let server = FakeServer::start().await;
    let tags = json!({
        "studio": ["Northlight"],
        "publisher": ["Northlight", "Channel Nine"],
        "collection": ["Orbit Line"]
    });
    let fields = tags.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        let payload = if req.capability == "catalogue.lookup" {
            json!({ "item": { "id": "c-1", "media_type": "game", "title": "Orbit Line", "fields": fields } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let plugin = Games::default();
            plugin.request_game(&ItemRef::new("game", "c-1")).await.unwrap();
            let item = plugin.games.list().await.unwrap()[0].to_item();
            let declared: Vec<String> = plugin.manifest().media_types[0].fields.iter().map(|f| f.id.clone()).collect();
            for (prefix, names) in tags.as_object().unwrap() {
                assert_eq!(item.fields.get(prefix), Some(names), "{prefix}: {:?}", item.fields);
                assert!(declared.contains(prefix), "{prefix} declared");
            }
        })
        .await;
}

#[tokio::test]
async fn a_reported_game_never_gets_the_same_release_again() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        Ok(BrokerResponse { answers: vec![], failures: vec![] })
    });
    let plugin = Games::default();
    server
        .within(async {
            let mut grabs = palantarr_manager::Grabs::default();
            grabs.grabbed("Starlight.Odyssey.USA.SNES-GRP");
            grabs.arrived(None);
            let owned =
                GameRecord { status: "owned".into(), monitored: true, grabs, ..game("Starlight Odyssey", None) };
            plugin.games.put(&owned).await.unwrap();
            let report = json!({ "media_type": "game", "item_id": "g", "message": "crashes on boot" });
            let handled = plugin.handle_capability("problem.report", report).await.unwrap();
            assert_eq!(handled["handled"], true, "{handled}");
            assert_eq!(handled["action"], "search_triggered", "{handled}");
            let kept = plugin.games.get("g").await.unwrap().unwrap();
            assert!(kept.grabs.blocks("Starlight.Odyssey.USA.SNES-GRP"), "{:?}", kept.grabs);

            let elsewhere = json!({ "media_type": "game", "item_id": "unkept", "message": "crashes" });
            let handled = plugin.handle_capability("problem.report", elsewhere).await.unwrap();
            assert_eq!(handled["handled"], false, "{handled}");
        })
        .await;
}

#[tokio::test]
async fn a_new_library_file_it_isnt_sure_of_waits_for_a_person_once_until_they_pick() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("games-scan-held");
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(lib.join("ps1")).unwrap();
            // A disc image can't be looked into: its name alone says little.
            let unsure = lib.join("ps1/Alpha.iso");
            std::fs::write(&unsure, b"disc").unwrap();
            let cfg = GamesConfig { library_root: lib.to_string_lossy().into_owned(), ..GamesConfig::default() };
            let plugin = Games::default();

            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.held, summary.total), (1, 0), "{summary:?}");
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!((review.importer.as_str(), Path::new(&review.path)), ("palantarr-games", unsure.as_path()));

            // Waiting, it isn't asked about again.
            let again = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((again.held, again.total), (1, 0), "{again:?}");
            assert!(reviewed.lock().unwrap().is_empty());

            // A person's pick is filed as picked, on the platform whose
            // folder it was in, nothing lost.
            let picked = Download {
                id: "inbox-1".into(),
                title: "Alpha.iso".into(),
                status: "completed".into(),
                media_type: Some("game".into()),
                path: Some(review.path.clone()),
                identified: review.candidates.into_iter().find(|c| c.title == "Alpha"),
                ..Default::default()
            };
            let game = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!((game.about.title.as_str(), game.platform.as_str()), ("Alpha", "ps1"));
            let filed = lib.join(game.file_path.as_deref().unwrap());
            assert_eq!(std::fs::read(&filed).unwrap(), b"disc");
            assert!(!unsure.exists() || unsure == filed, "no second copy left behind");

            let after = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((after.held, after.total), (0, 1), "{after:?}");
            assert!(reviewed.lock().unwrap().is_empty());
        })
        .await;
}

#[tokio::test]
async fn its_jobs_are_run_by_id_and_one_it_doesnt_schedule_is_unsupported() {
    use palantarr_sdk::runtime::{Plugin as _, PluginError};
    FakeServer::serving(async {
        let plugin = Games::default();
        let other = plugin.run_job("search-missing").await;
        assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
        // Nothing wanted: the feed isn't read, and nothing is searched for.
        let synced = plugin.run_job("rss-sync").await.unwrap();
        assert_eq!((synced.ok, synced.message.as_str()), (true, "0 release(s) in the feed, grabbed 0."));
        let searched = plugin.run_job("wanted-search").await.unwrap();
        assert_eq!(searched.message, "Searched 0 wanted/cutoff-unmet game(s), grabbed 0, skipped 0.");
        let retried = plugin.run_job("search-retry").await.unwrap();
        assert_eq!(retried.message, "Searched 0 wanted/cutoff-unmet game(s), grabbed 0, skipped 0.", "none due");
        let scanned = plugin.run_job("scan").await.unwrap();
        assert!(scanned.message.starts_with("Scanned 0 "), "{scanned:?}");
    })
    .await;
}

// --- EmulationStation's layout ---

#[derive(Deserialize)]
struct GamelistCase {
    case: String,
    gamelist: String,
    rom: String,
    game: Option<ListedGame>,
}

#[derive(Deserialize, Debug, PartialEq)]
struct ListedGame {
    name: Option<String>,
    year: Option<i32>,
    art: Option<String>,
}

#[test]
fn gamelist_corpus_names_each_rom_its_year_and_art() {
    use palantarr_plugin_palantarr_games::gamelist;
    let cases: Vec<GamelistCase> = serde_json::from_str(include_str!("gamelist_corpus.json")).unwrap();
    for c in cases {
        let listed = gamelist::games(&c.gamelist);
        let game = listed.into_iter().find(|g| g.path.eq_ignore_ascii_case(&c.rom)).map(|g| ListedGame {
            name: g.name,
            year: g.year,
            art: g.art,
        });
        assert_eq!(game, c.game, "{}", c.case);
    }
}

/// A PNG's signature, and a few more: a game's box art.
const BOX_ART: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, b'b', b'o', b'x'];

fn es_config(tmp: &TempDir) -> GamesConfig {
    let lib = tmp.path().join("library");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(tmp.path().join("downloads")).unwrap();
    GamesConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
        recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
        ..GamesConfig::default()
    }
}

#[tokio::test]
async fn a_scanned_rom_is_named_and_pictured_as_its_gamelist_says() {
    FakeServer::serving(async {
        let tmp = TempDir::new("es-scan");
        let cfg = es_config(&tmp);
        let snes = Path::new(&cfg.library_root).join("snes");
        std::fs::create_dir_all(snes.join("images")).unwrap();
        std::fs::write(snes.join("ct_usa.sfc"), b"snes-rom").unwrap();
        std::fs::write(snes.join("images/ct_usa-thumb.png"), BOX_ART).unwrap();
        std::fs::write(
            snes.join("gamelist.xml"),
            "<gameList><game><path>./ct_usa.sfc</path><name>Chrono Trigger</name>\
             <thumbnail>./images/ct_usa-thumb.png</thumbnail><releasedate>19950311T000000</releasedate></game></gameList>",
        )
        .unwrap();
        // Its media and list aren't games.
        let plugin = Games::default();
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.scanned_files, 1, "{summary:?}");
        let items = plugin.library(LibraryQuery::default()).await.unwrap();
        assert_eq!(items[0].title, "Chrono Trigger");
        assert_eq!(items[0].fields.get("year"), Some(&json!(1995)));
        assert_eq!(items[0].image.as_deref(), Some("plugin-image:art/snes/images/ct_usa-thumb.png"));
    })
    .await;
}

/// A game no catalogue has art of: the art its release's indexer gives is
/// written where its system's frontends look, and named in its gamelist.
#[tokio::test]
async fn an_imported_game_has_the_art_its_release_names() {
    use palantarr_sdk::{BrokerAnswer, BrokerResponse, FileRelease};
    let server = FakeServer::start().await;
    server.image("shop", "chrono", "image/png", BOX_ART);
    server.answer_broker(|asked| {
        let of_ours = asked.payload["items"][0]["external_ids"]["shop"] == "chrono";
        let art =
            BrokerAnswer { plugin: "shop".into(), payload: json!([{ "roles": { "cover": "plugin-image:chrono" } }]) };
        Ok(BrokerResponse {
            answers: (asked.capability == "artwork" && of_ours).then_some(art).into_iter().collect(),
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("es-fetched");
            let cfg = es_config(&tmp);
            let name = "Chrono Trigger (USA).sfc";
            let download = Path::new(&cfg.downloads_root).join(name);
            std::fs::write(&download, b"snes-rom").unwrap();
            let mut rec = GameRecord {
                id: "snes-chrono".into(),
                about: Described { title: "Chrono Trigger".into(), year: Some(1995), ..Default::default() },
                platform: "snes".into(),
                ..Default::default()
            };
            rec.grabs.grabbed_from(FileRelease {
                external_ids: [("shop".to_owned(), "chrono".to_owned())].into(),
                ..FileRelease::named(name)
            });

            let game = Games::default().import_file_with(&cfg, &download, rec).await.unwrap();

            let file = game.file_path.unwrap();
            let stem = Path::new(&file).file_stem().unwrap().to_string_lossy().into_owned();
            assert_eq!(game.about.art, Some(format!("snes/images/{stem}-thumb.png")), "{file}");
            let snes = Path::new(&cfg.library_root).join("snes");
            assert_eq!(std::fs::read(snes.join(format!("images/{stem}-thumb.png"))).unwrap(), BOX_ART);
            let list = std::fs::read_to_string(snes.join("gamelist.xml")).unwrap();
            assert!(list.contains(&format!("<image>./images/{stem}-thumb.png</image>")), "{list}");
        })
        .await;
}

#[tokio::test]
async fn a_scanned_roms_art_in_images_is_its_without_a_gamelist() {
    FakeServer::serving(async {
        let tmp = TempDir::new("es-images");
        let cfg = es_config(&tmp);
        let snes = Path::new(&cfg.library_root).join("snes");
        std::fs::create_dir_all(snes.join("images")).unwrap();
        std::fs::write(snes.join("Chrono Trigger (USA).sfc"), b"snes-rom").unwrap();
        std::fs::write(snes.join("images/Chrono Trigger (USA)-image.png"), BOX_ART).unwrap();
        let plugin = Games::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let items = plugin.library(LibraryQuery::default()).await.unwrap();
        assert_eq!(items[0].image.as_deref(), Some("plugin-image:art/snes/images/Chrono Trigger (USA)-image.png"));
    })
    .await;
}

#[tokio::test]
async fn an_imported_game_is_added_to_its_systems_gamelist_keeping_whats_there() {
    FakeServer::serving(async {
        let tmp = TempDir::new("es-import");
        let cfg = es_config(&tmp);
        let gba = Path::new(&cfg.library_root).join("gba");
        std::fs::create_dir_all(&gba).unwrap();
        let theirs = "<?xml version=\"1.0\"?>\n<gameList>\n\t<game>\n\t\t<path>./Other.gba</path>\n\t\t<name>Other</name>\n\t\t<favorite>true</favorite>\n\t</game>\n</gameList>\n";
        std::fs::write(gba.join("gamelist.xml"), theirs).unwrap();
        let dl_file = Path::new(&cfg.downloads_root).join("golden_sun.gba");
        std::fs::write(&dl_file, b"gba-rom-bytes").unwrap();
        let rec = GameRecord {
            id: "gba-igdb-99".into(),
            about: Described { title: "Golden Sun".into(), year: Some(2001), ..Default::default() },
            platform: "gba".into(),
            status: "wanted".into(),
            monitored: true,
            ..Default::default()
        };
        let plugin = Games::default();
        let imported = plugin.import_file_with(&cfg, &dl_file, rec).await.unwrap();
        let rel = imported.file_path.unwrap();
        let rom = rel.strip_prefix("gba/").expect("in its system's folder");

        let xml = std::fs::read_to_string(gba.join("gamelist.xml")).unwrap();
        assert!(xml.starts_with(&theirs[..theirs.rfind("</gameList>").unwrap()]), "theirs kept:\n{xml}");
        let listed = palantarr_plugin_palantarr_games::gamelist::games(&xml);
        let names: Vec<_> = listed.iter().map(|g| (g.path.as_str(), g.name.as_deref(), g.year)).collect();
        assert_eq!(names, [("Other.gba", Some("Other"), None), (rom, Some("Golden Sun"), Some(2001))]);
    })
    .await;
}

/// Shock Lobster as the catalogue knows it: IGDB's 220781, a Game Boy
/// game of 2021.
fn shock_lobster_catalogued() -> serde_json::Value {
    json!({ "id": "220781", "media_type": "game", "title": "Shock Lobster", "year": 2021,
            "external_ids": { "igdb": "220781" }, "fields": { "released_on": ["Game Boy"] } })
}

/// A catalogue knowing Shock Lobster (by its id, and by its name while
/// `answering`), the quality plugin answering; what was asked of the
/// broker, by capability, kept in `asked`.
fn shock_lobster_catalogue(
    server: &FakeServer,
    answering: Arc<std::sync::atomic::AtomicBool>,
    asked: Arc<std::sync::Mutex<Vec<String>>>,
) {
    server.answer_broker(move |req| {
        asked.lock().unwrap().push(req.capability.clone());
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        let payload = match req.capability.as_str() {
            "catalogue.lookup" if req.payload["id"] == "220781" => json!({ "item": shock_lobster_catalogued() }),
            "catalogue.search" if !answering.load(std::sync::atomic::Ordering::SeqCst) => {
                return Err("catalogue down".into());
            }
            "catalogue.search" => json!({ "items": [shock_lobster_catalogued()] }),
            _ => json!({ "items": [] }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
}

/// Shock Lobster kept on `platform` as a scan without the catalogue names
/// it (`id`, no catalogue ids), its file in the library.
fn shock_lobster_owned(id: &str, platform: &str, year: Option<i32>) -> GameRecord {
    GameRecord {
        id: id.into(),
        about: Described { title: "Shock Lobster".into(), year, ..Default::default() },
        platform: platform.into(),
        status: "owned".into(),
        file_path: Some(format!("{platform}/Shock Lobster (2021)/Shock Lobster.{platform}")),
        ..Default::default()
    }
}

/// A file a scan finds is looked up in the catalogue by what it carries
/// (its title and year, from its path) and kept with the catalogue's ids;
/// one the catalogue couldn't be asked about is asked again by a later
/// scan.
#[tokio::test]
async fn a_found_file_is_identified_by_the_catalogue() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for answering in [true, false] {
        let server = FakeServer::start().await;
        let up = Arc::new(AtomicBool::new(answering));
        shock_lobster_catalogue(&server, up.clone(), Arc::default());
        server
            .within(async {
                let tmp = TempDir::new("found-identified");
                let cfg = folders(&tmp);
                let dir = Path::new(&cfg.library_root).join("gb/Shock Lobster (2021)");
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("Shock Lobster.gb"), b"shock-lobster-rom").unwrap();
                let plugin = Games::default();
                plugin.scan_library_with(&cfg).await.unwrap();
                if !answering {
                    let kept = plugin.games.list().await.unwrap();
                    assert!(kept[0].about.external_ids.is_empty(), "{kept:#?}");
                    up.store(true, Ordering::SeqCst);
                    plugin.scan_library_with(&cfg).await.unwrap();
                }
                let kept = plugin.games.list().await.unwrap();
                assert_eq!(kept.len(), 1, "{answering}: {kept:#?}");
                let ids = &kept[0].about.external_ids;
                assert_eq!(ids.get("igdb").map(String::as_str), Some("220781"), "{answering}: {kept:#?}");
                assert_eq!(kept[0].about.year, Some(2021));
                if answering {
                    assert_eq!(kept[0].id, "gb-igdb-220781", "kept by its catalogue id, as a request keeps it");
                }
            })
            .await;
    }
}

/// A game the library holds under a record without ids (a scan's), asked
/// for by its catalogue id, is that game: it gains the catalogue's ids, and
/// the request is answered as owned, nothing fetched. Another platform's
/// game of the same name is another game.
#[tokio::test]
async fn a_title_already_owned_is_not_fetched_again_when_requested() {
    let server = FakeServer::start().await;
    let asked = Arc::new(std::sync::Mutex::new(vec![]));
    shock_lobster_catalogue(&server, Arc::new(true.into()), asked.clone());
    server
        .within(async {
            let plugin = Games::default();
            plugin.games.put(&shock_lobster_owned("gbc-shock-lobster-2021", "gbc", Some(2021))).await.unwrap();
            let search = || plugin.search(palantarr_sdk::SearchQuery { q: "Shock Lobster".into(), media_type: None });
            assert!(!search().await.unwrap()[0].in_library, "another platform's");
            plugin.games.put(&shock_lobster_owned("gb-shock-lobster-2021", "gb", Some(2021))).await.unwrap();
            assert!(search().await.unwrap()[0].in_library, "as the request says");

            let outcome = plugin.request(ItemRef::new("game", "220781")).await.unwrap();
            assert_eq!(outcome.status, RequestStatus::Available, "{outcome:?}");

            let kept = plugin.games.list().await.unwrap();
            assert_eq!(ids_kept(&plugin).await, ["gb-shock-lobster-2021", "gbc-shock-lobster-2021"]);
            let gb = &kept[0];
            assert_eq!(gb.about.external_ids.get("igdb").map(String::as_str), Some("220781"), "{gb:#?}");
            assert_eq!(gb.asked_as, ["220781"]);
            assert!(kept[1].about.external_ids.is_empty(), "another platform's: {kept:#?}");
            let asked = asked.lock().unwrap().clone();
            assert!(!asked.iter().any(|c| c.starts_with("indexer") || c.starts_with("download")), "{asked:?}");
            let status = plugin.request_status(vec![ItemRef::new("game", "220781")]).await.unwrap();
            assert_eq!(status[0].status, RequestStatus::Available, "{status:?}");
        })
        .await;
}

/// Two games without ids the catalogue's title could be (one without a
/// year, one of its year) aren't guessed between: the request is for a
/// game of its own, and neither gains the ids.
#[tokio::test]
async fn two_candidates_by_name_are_not_guessed() {
    let server = FakeServer::start().await;
    shock_lobster_catalogue(&server, Arc::new(true.into()), Arc::default());
    server
        .within(async {
            let plugin = Games::default();
            plugin.games.put(&shock_lobster_owned("gb-shock-lobster", "gb", None)).await.unwrap();
            plugin.games.put(&shock_lobster_owned("gb-shock-lobster-2021", "gb", Some(2021))).await.unwrap();

            let outcome = plugin.request(ItemRef::new("game", "220781")).await.unwrap();
            assert_ne!(outcome.status, RequestStatus::Available, "{outcome:?}");

            let kept = plugin.games.list().await.unwrap();
            let ids: Vec<_> = kept.iter().map(|g| g.id.as_str()).collect();
            assert_eq!(ids, ["gb-igdb-220781", "gb-shock-lobster", "gb-shock-lobster-2021"], "{kept:#?}");
            assert!(kept[1..].iter().all(|g| g.about.external_ids.is_empty()), "{kept:#?}");
        })
        .await;
}

/// A game the library holds under a scan's record, the catalogue knowing
/// nothing of it, asked for by its name on its platform, is that game:
/// answered as owned, still holding its file, nothing fetched again.
/// Another platform's of that name is another game.
#[tokio::test]
async fn a_game_owned_asked_for_by_its_name_is_not_fetched_again() {
    let server = FakeServer::start().await;
    let asked = Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    server.answer_broker(move |req| {
        seen.lock().unwrap().push(req.capability.clone());
        Ok(palantarr_manager::testing::quality(req).unwrap_or_default())
    });
    server
        .within(async {
            let tmp = TempDir::new("owned-by-name");
            let cfg = folders(&tmp);
            for (platform, ext) in [("gb", "gb"), ("gbc", "gbc")] {
                let dir = Path::new(&cfg.library_root).join(platform).join("uCity");
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!("uCity.{ext}")), format!("ucity-{ext}-rom")).unwrap();
            }
            let plugin = Games::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let scanned = plugin.games.list().await.unwrap();
            assert_eq!(ids_kept(&plugin).await, ["gb-ucity", "gbc-ucity"]);

            let item = ItemRef { variant: Some("game-boy-color".into()), ..ItemRef::new("game", "uCity") };
            let outcome = plugin.request(item.clone()).await.unwrap();
            assert_eq!(outcome.status, RequestStatus::Available, "{outcome:?}");

            let kept = plugin.games.list().await.unwrap();
            assert_eq!(ids_kept(&plugin).await, ["gb-ucity", "gbc-ucity"]);
            assert_eq!(kept[0], scanned[0], "another platform's");
            let gbc = &kept[1];
            assert_eq!((gbc.status.as_str(), gbc.file_path.as_deref()), ("owned", scanned[1].file_path.as_deref()));
            assert!(gbc.to_item().available, "{gbc:#?}");
            assert_eq!(gbc.asked_as, ["uCity"]);
            let asked = asked.lock().unwrap().clone();
            assert!(!asked.iter().any(|c| c.starts_with("indexer") || c.starts_with("download")), "{asked:?}");
            let status = plugin.request_status(vec![item]).await.unwrap();
            assert_eq!(status[0].status, RequestStatus::Available, "{status:?}");
        })
        .await;
}
