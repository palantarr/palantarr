#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A file imported where one is already, on the default template.

use std::path::PathBuf;

use palantarr_manager::testing::{
    broken, covers, rename,
    replacing::{self, Shelf},
    reviewing, with_quality,
};
use palantarr_manager::{Described, Imports, ScanSummary, Scans};
use palantarr_plugin_palantarr_tv::{EpisodeRecord, SeasonRecord, SeriesRecord, Tv, TvConfig};
use palantarr_probe::testing::{mkv, mkv_track};
use palantarr_sdk::{Candidate, Download, runtime::PluginError};

fn config(shelf: &Shelf) -> TvConfig {
    TvConfig {
        library_root: shelf.library(),
        downloads_root: shelf.downloads(),
        recycle_dir: shelf.recycle(),
        ..TvConfig::default()
    }
}

fn wanted(id: &str) -> SeriesRecord {
    let about = Described { title: "Kestrel".into(), year: Some(1998), ..Default::default() };
    SeriesRecord { id: id.into(), about, monitored: true, ..Default::default() }
}

/// Imports `file` for the series `id`: where it went.
async fn import(cfg: &TvConfig, id: &str, file: PathBuf) -> Result<String, PluginError> {
    let plugin = Tv::default();
    if plugin.series.get(id).await?.is_none() {
        plugin.series.put(&wanted(id)).await?;
    }
    Ok(plugin.import_download_with(cfg, &file, Some(id)).await?.destination_paths.remove(0))
}

/// Wants the title `a`, and scans.
async fn scan(cfg: &TvConfig) -> ScanSummary {
    let plugin = Tv::default();
    if plugin.series.get("a").await.unwrap().is_none() {
        plugin.series.put(&wanted("a")).await.unwrap();
    }
    plugin.scan_library_with(cfg).await.unwrap()
}

const OLD: &str = "Kestrel.S01E01.720p.HDTV.x264-ONE.mkv";
const NEW: &str = "Kestrel.S01E01.1080p.WEB-DL.H264-TWO.mkv";
/// Below the cutoff, as what's worse than it is.
const BETTER: &str = "Kestrel.S01E01.720p.WEB-DL.x264-ONE.mkv";
const WORSE: [&str; 2] = ["Kestrel.S01E01.480p.DVDRip.x264-TWO.mkv", "Kestrel.S01E01.HDTV.720p.x264-TWO.mkv"];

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
async fn two_series_of_one_name_do_not_replace_each_other() {
    with_quality(async {
        let shelf = Shelf::new("one-name");
        let cfg = config(&shelf);
        let (a, b) = (async |f| import(&cfg, "a", f).await, async |f| import(&cfg, "b", f).await);
        replacing::another_titles_file_stays(&shelf, (OLD, a), (NEW, b)).await;
    })
    .await;
}

/// A file of two episodes is the second's too: an upgrade of the first
/// alone doesn't take it.
#[tokio::test]
async fn an_upgrade_of_one_episode_leaves_a_file_of_two() {
    with_quality(async {
        let shelf = Shelf::new("double");
        let cfg = config(&shelf);
        let import = async |f| import(&cfg, "a", f).await;
        let double = "Kestrel.S01E01E02.720p.HDTV.x264-ONE.mkv";
        replacing::another_titles_file_stays(&shelf, (double, import), (NEW, import)).await;
    })
    .await;
}

/// One of a pack's episodes that can't be imported doesn't lose the
/// others: they're kept, and the pack isn't done with.
#[tokio::test]
async fn an_episode_refused_leaves_the_rest_of_its_pack_imported() {
    with_quality(async {
        let shelf = Shelf::new("pack");
        let cfg = config(&shelf);
        import(&cfg, "a", shelf.download("Kestrel.S01E01E02.720p.HDTV.x264-ONE.mkv")).await.unwrap();
        let pack = PathBuf::from(shelf.downloads()).join("Kestrel.S01.1080p.WEB-DL.H264-TWO");
        std::fs::create_dir_all(&pack).unwrap();
        for e in [1, 2, 3] {
            let name = format!("Kestrel.S01E0{e}.1080p.WEB-DL.H264-TWO.mkv");
            std::fs::write(pack.join(&name), &name).unwrap();
        }
        let refused = import(&cfg, "a", pack.clone()).await.unwrap_err().to_string();
        assert!(refused.contains("is the file of Kestrel S01E02"), "{refused}");
        let kept = Tv::default().series.get("a").await.unwrap().unwrap();
        assert_eq!(kept.episodes_have(), 3, "{:?}", kept.seasons);

        // The second has its own file now, so the double is the first's alone.
        import(&cfg, "a", pack).await.unwrap();
        assert_eq!(shelf.recycled(), ["Kestrel.S01E01E02.720p.HDTV.x264-ONE.mkv"]);
        assert_eq!(shelf.shelved().len(), 3);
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

/// The files of the download folder `pack`, each of its `names` its bytes.
fn pack(shelf: &Shelf, pack: &str, names: &[&str]) {
    let dir = PathBuf::from(shelf.downloads()).join(pack);
    std::fs::create_dir_all(&dir).unwrap();
    for name in names {
        std::fs::write(dir.join(name), name).unwrap();
    }
}

#[tokio::test]
async fn a_scan_takes_only_a_packs_better_episodes() {
    with_quality(async {
        let shelf = Shelf::new("scan-pack");
        let cfg = config(&shelf);
        let held = ["Kestrel.S01E01.720p.WEB-DL.x264-ONE.mkv", "Kestrel.S01E02.480p.DVDRip.x264-ONE.mkv"];
        for name in held {
            import(&cfg, "a", shelf.download(name)).await.unwrap();
        }
        let two = [1, 2, 3].map(|e| format!("Kestrel.S01E0{e}.HDTV.720p.x264-TWO.mkv"));
        pack(&shelf, "Kestrel.S01.HDTV.720p.x264-TWO", &two.each_ref().map(String::as_str));
        for _ in 0..3 {
            let said = scan(&cfg).await;
            assert!(said.failures.is_empty(), "{said:?}");
            assert_eq!(shelf.shelved(), [held[0], &two[1], &two[2]]);
            assert_eq!(shelf.recycled(), [held[1]]);
        }
    })
    .await;
}

/// A file of two episodes is taken for the one missing; the one held
/// keeps its better file.
#[tokio::test]
async fn a_scan_takes_a_file_of_two_for_the_episode_missing() {
    with_quality(async {
        let shelf = Shelf::new("scan-double");
        let cfg = config(&shelf);
        import(&cfg, "a", shelf.download(BETTER)).await.unwrap();
        let double = "Kestrel.S01E01E02.HDTV.720p.x264-TWO.mkv";
        shelf.download(double);
        for _ in 0..3 {
            let said = scan(&cfg).await;
            assert!(said.failures.is_empty(), "{said:?}");
            assert_eq!(shelf.shelved(), [BETTER, double]);
            assert!(shelf.recycled().is_empty(), "{:?}", shelf.recycled());
        }
        let kept = Tv::default().series.get("a").await.unwrap().unwrap();
        let has: Vec<_> = kept.seasons[0].episodes.iter().map(|e| e.quality.as_deref().unwrap()).collect();
        assert_eq!(has, ["WEB-DL 720p", "HDTV 720p"]);
    })
    .await;
}

/// A video file's headers, its picture `width` by `height`, `name` after.
fn video(name: &str, width: u16, height: u16) -> Vec<u8> {
    let track = mkv_track(1, "V_MPEG4/ISO/AVC", None, Some((width, height)));
    [mkv(1000.0, &[track], false), name.as_bytes().to_vec()].concat()
}

/// The default template leaves the quality out of a file's name, and its
/// headers say only its resolution: what it was imported as is kept, so a
/// scan doesn't take the same download, or one like it, over it.
#[tokio::test]
async fn a_scan_keeps_what_a_file_was_imported_as() {
    with_quality(async {
        let shelf = Shelf::new("scan-recorded");
        let cfg = config(&shelf);
        let names = ["Kestrel.S01E01.720p.WEB-DL.x264-ONE.mkv", "Kestrel.S01E01.720p.WEB-DL.x264-TWO.mkv"];
        for name in names {
            std::fs::write(PathBuf::from(shelf.downloads()).join(name), video(name, 1280, 720)).unwrap();
        }
        for n in 0..3 {
            let said = scan(&cfg).await;
            assert_eq!(said.imported_downloads, usize::from(n == 0), "{said:?}");
            let kept = Tv::default().series.get("a").await.unwrap().unwrap();
            assert_eq!(kept.episode(1, 1).unwrap().quality.as_deref(), Some("WEB-DL 720p"));
            assert!(!PathBuf::from(shelf.recycle()).exists());
        }
    })
    .await;
}

/// A file is what its headers say, whatever its name does.
#[tokio::test]
async fn a_scan_takes_no_file_on_its_names_word() {
    with_quality(async {
        let shelf = Shelf::new("scan-liar");
        let cfg = config(&shelf);
        let write = |name: &str, width, height| {
            let file = PathBuf::from(shelf.downloads()).join(name);
            std::fs::write(&file, video(name, width, height)).unwrap();
            file
        };
        import(&cfg, "a", write("Kestrel.S01E01.720p.WEB-DL.x264-ONE.mkv", 1280, 720)).await.unwrap();
        write("Kestrel.S01E01.1080p.WEB-DL.x264-TWO.mkv", 640, 480);
        let said = scan(&cfg).await;
        assert_eq!(said.imported_downloads, 0, "{said:?}");
        assert!(!PathBuf::from(shelf.recycle()).exists());
    })
    .await;
}

/// Episodes that go by the day they aired, not known yet.
#[tokio::test]
async fn a_daily_episode_of_two_files_settles_on_the_better() {
    with_quality(async {
        let shelf = Shelf::new("scan-daily");
        let cfg = config(&shelf);
        let better = "Kestrel.2024.05.06.720p.WEB-DL.x264-ONE.mkv";
        let other_day = "Kestrel.2024.05.07.HDTV.720p.x264-TWO.mkv";
        for name in [better, "Kestrel.2024.05.06.HDTV.720p.x264-TWO.mkv", other_day] {
            shelf.download(name);
        }
        for _ in 0..3 {
            let said = scan(&cfg).await;
            assert!(said.failures.is_empty(), "{said:?}");
            assert_eq!(shelf.shelved(), [better, other_day]);
            assert!(shelf.recycled().is_empty());
        }
    })
    .await;
}

/// What a client finished goes in, though it's worse than what's held: the
/// better one is in the recycle folder, and a scan finds it again while
/// it's in the downloads folder.
#[tokio::test]
async fn a_finished_download_goes_in_whatever_it_replaces() {
    with_quality(async {
        let shelf = Shelf::new("finished-worse");
        let cfg = config(&shelf);
        import(&cfg, "a", shelf.download(BETTER)).await.unwrap();
        let path = shelf.download(WORSE[1]).to_string_lossy().into_owned();
        let d = Download { item_id: Some("a".into()), path: Some(path), ..Default::default() };
        Tv::default().import_finished(&cfg, &d).await.unwrap().unwrap();
        assert_eq!((shelf.shelved(), shelf.recycled()), (vec![WORSE[1].into()], vec![BETTER.into()]));
        scan(&cfg).await;
        assert_eq!(shelf.shelved(), [BETTER]);
    })
    .await;
}

#[tokio::test]
async fn a_remake_waiting_is_not_the_first_series() {
    with_quality(async {
        let shelf = Shelf::new("remake");
        shelf.download("Kestrel.2011.S01E01.720p.WEB-DL.x264-ONE.mkv");
        let said = scan(&config(&shelf)).await;
        assert_eq!(said.imported_downloads, 0, "{said:?}");
    })
    .await;
}

#[tokio::test]
async fn two_series_of_one_name_are_kept_apart_by_their_folders_year() {
    with_quality(async {
        let shelf = Shelf::new("two-folders");
        for folder in ["Kestrel (1998)", "Kestrel (2011)"] {
            let season = std::path::Path::new(&shelf.library()).join(folder).join("Season 01");
            std::fs::create_dir_all(&season).unwrap();
            std::fs::write(season.join("Kestrel - S01E01.mkv"), folder).unwrap();
        }
        let plugin = Tv::default();
        plugin.scan_library_with(&config(&shelf)).await.unwrap();
        let mut kept: Vec<_> =
            plugin.series.list().await.unwrap().into_iter().map(|s| (s.about.year, s.folder_path.unwrap())).collect();
        kept.sort();
        assert_eq!(kept, [(Some(1998), "Kestrel (1998)".into()), (Some(2011), "Kestrel (2011)".into())]);
    })
    .await;
}

#[tokio::test]
async fn a_series_folder_stays_its_own_whatever_year_its_catalogue_gives() {
    with_quality(async {
        let shelf = Shelf::new("other-year");
        let season = std::path::Path::new(&shelf.library()).join("Kestrel (1999)").join("Season 01");
        std::fs::create_dir_all(&season).unwrap();
        std::fs::write(season.join("Kestrel - S01E01.mkv"), "one").unwrap();
        let plugin = Tv::default();
        plugin.series.put(&SeriesRecord { folder_path: Some("Kestrel (1999)".into()), ..wanted("a") }).await.unwrap();
        plugin.scan_library_with(&config(&shelf)).await.unwrap();
        let kept: Vec<_> = plugin.series.list().await.unwrap().into_iter().map(|s| s.id).collect();
        assert_eq!(kept, ["a"]);
    })
    .await;
}

/// As the other managers: the record stays with the file it has.
#[tokio::test]
async fn a_second_file_of_an_episode_is_said_and_the_first_kept() {
    with_quality(async {
        let shelf = Shelf::new("second-file");
        let cfg = config(&shelf);
        import(&cfg, "a", shelf.download(NEW)).await.unwrap();
        let plugin = Tv::default();
        let kept = async || plugin.series.get("a").await.unwrap().unwrap().episode(1, 1).unwrap().file_path.clone();
        let first = kept().await.unwrap();
        let second = first.replace(".mkv", " b.mkv");
        std::fs::write(std::path::Path::new(&shelf.library()).join(&second), "worse").unwrap();
        for _ in 0..2 {
            let said = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(kept().await.as_ref(), Some(&first));
            assert!(said.skipped.iter().any(|s| s.starts_with(&second) && s.contains("another copy")), "{said:?}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_worse_file_a_person_picks_stays() {
    with_quality(async {
        let shelf = Shelf::new("picked");
        let cfg = config(&shelf);
        let plugin = Tv::default();
        plugin.series.put(&wanted("a")).await.unwrap();
        let picked =
            Candidate { media_type: "series".into(), title: "Kestrel".into(), year: Some(1998), ..Default::default() };
        let import = async |d: Download| {
            plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
        };
        replacing::a_persons_pick_stays(&shelf, BETTER, WORSE[0], picked, import, async || scan(&cfg).await).await;
    })
    .await;
}

/// An episode imported to the place an episode whose file is gone is still
/// kept at, another series' or its own series' other one: the file is its
/// alone, and the other is an episode without one.
#[tokio::test]
async fn an_episode_imported_where_anothers_was_is_its_own() {
    with_quality(async {
        let shelf = Shelf::new("anothers-place");
        let cfg = config(&shelf);
        let place = import(&cfg, "a", shelf.download(OLD)).await.unwrap();
        std::fs::remove_file(PathBuf::from(shelf.library()).join(&place)).unwrap();
        let kept_there = |season_number, episode_number| {
            let file_path = Some(place.clone());
            let e = EpisodeRecord { season_number, episode_number, has_file: true, file_path, ..Default::default() };
            SeasonRecord { season_number, episodes: vec![e], ..Default::default() }
        };
        let plugin = Tv::default();
        let mut own = plugin.series.get("a").await.unwrap().unwrap();
        own.seasons.push(kept_there(2, 5));
        plugin.series.put(&own).await.unwrap();
        let about = Described { title: "Night Ferry".into(), ..Default::default() };
        let other = SeriesRecord { about, seasons: vec![kept_there(1, 1)], ..wanted("other") };
        plugin.series.put(&other).await.unwrap();

        assert_eq!(import(&cfg, "a", shelf.download(NEW)).await.unwrap(), place);
        let at = async |id: &str, season, number| {
            let series = plugin.series.get(id).await.unwrap().expect("still a series");
            let episode = series.episode(season, number).expect("still an episode");
            assert_eq!(episode.has_file, episode.file_path.is_some());
            episode.file_path.clone()
        };
        assert_eq!(at("a", 1, 1).await, Some(place.clone()));
        assert_eq!(at("a", 2, 5).await, None, "its own series' other episode");
        assert_eq!(at("other", 1, 1).await, None, "another series'");
        let said = palantarr_manager::Collection::<palantarr_sdk::HistoryEntry>::default().list().await.unwrap();
        let lost = said.iter().filter(|h| h.details.as_deref().is_some_and(|d| d.contains("Its file is gone")));
        assert_eq!(lost.count(), 2, "{said:?}");
    })
    .await;
}

/// An episode's file deleted by hand: missing, neither searched for nor
/// imported from what's waiting until it's asked for; the season's other
/// episode as it was.
#[tokio::test]
async fn an_episode_deleted_is_missing_and_not_fetched_again() {
    with_quality(async {
        let shelf = Shelf::new("episode-deleted");
        let (plugin, cfg) = (Tv::default(), config(&shelf));
        let place = import(&cfg, "a", shelf.download(OLD)).await.unwrap();
        import(&cfg, "a", shelf.download("Kestrel.S01E02.720p.HDTV.x264-ONE.mkv")).await.unwrap();
        std::fs::remove_file(PathBuf::from(shelf.library()).join(&place)).unwrap();
        let today = chrono::Utc::now().date_naive();
        let kept = async || plugin.series.get("a").await.unwrap().unwrap();
        for found in [1, 0] {
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.missing, summary.imported_downloads), (found, 0), "{summary:?}");
            let series = kept().await;
            let first = series.episode(1, 1).unwrap();
            assert_eq!((first.has_file, first.missing_from.as_ref(), first.monitored), (false, Some(&place), true));
            assert!(series.episode(1, 2).unwrap().has_file);
            assert!(series.seasons[0].missing_monitored(today).is_empty(), "searched for again");
            assert_eq!(series.missing_episodes(), 1, "but shown missing");
        }

        let asked = palantarr_sdk::ItemRef {
            media_type: palantarr_plugin_palantarr_tv::MEDIA_TYPE.into(),
            item_id: "a".into(),
            parts: vec!["s1e1".into()],
            ..Default::default()
        };
        plugin.request_series(&asked).await.unwrap();
        assert_eq!(kept().await.seasons[0].missing_monitored(today), [1]);
        plugin.scan_library_with(&cfg).await.unwrap();
        assert!(kept().await.episode(1, 1).unwrap().has_file);
    })
    .await;
}

/// Of two series of one name, a download saying no year is a person's to
/// pick.
#[tokio::test]
async fn an_episode_either_of_two_series_may_have_is_a_persons_to_pick() {
    let (server, reviewed) = reviewing().await;
    let task = async {
        let shelf = Shelf::new("either-series");
        let (plugin, cfg) = (Tv::default(), config(&shelf));
        plugin.series.put(&wanted("a")).await.unwrap();
        let about = Described { title: "Kestrel".into(), year: Some(2011), ..Default::default() };
        plugin.series.put(&SeriesRecord { about, ..wanted("b") }).await.unwrap();
        let file = shelf.download(OLD);
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.held, summary.imported_downloads), (1, 0), "{summary:?}");
        let asked = reviewed.lock().unwrap()[0].candidates.clone();
        let said: Vec<_> = asked.iter().map(|c| (c.year, c.parts.clone())).collect();
        assert_eq!(said, [(Some(1998), vec!["s1e1".to_owned()]), (Some(2011), vec!["s1e1".to_owned()])]);

        let d = Download {
            path: Some(file.to_string_lossy().into_owned()),
            status: "completed".into(),
            identified: Some(asked[1].clone()),
            ..Default::default()
        };
        assert_eq!(plugin.import_finished(&cfg, &d).await.unwrap().unwrap().series_id, "b");
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(plugin.series.get("a").await.unwrap().unwrap().episodes_have(), 0, "one file, imported for both");
        assert_eq!(reviewed.lock().unwrap().len(), 1, "asked again of what was answered");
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

/// A series with every episode known so far may have another: a download
/// saying no year isn't taken for the other series of its name.
#[tokio::test]
async fn a_series_up_to_date_may_still_be_whose_an_episode_is() {
    with_quality(async {
        let shelf = Shelf::new("up-to-date");
        let (plugin, cfg) = (Tv::default(), config(&shelf));
        import(&cfg, "a", shelf.download(OLD)).await.unwrap();
        let about = Described { title: "Kestrel".into(), year: Some(2011), ..Default::default() };
        plugin.series.put(&SeriesRecord { about, ..wanted("b") }).await.unwrap();
        shelf.download("Kestrel.S01E02.720p.HDTV.x264-ONE.mkv");
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert!(summary.skipped.iter().any(|s| s.contains("Kestrel (1998) or Kestrel (2011)")), "{summary:?}");
        assert_eq!(plugin.series.get("b").await.unwrap().unwrap().episodes_have(), 0);
    })
    .await;
}

/// A series whose first episode's file is `path`.
fn holding(id: &str, path: &str) -> SeriesRecord {
    let episode =
        EpisodeRecord { episode_number: 1, has_file: true, file_path: Some(path.into()), ..Default::default() };
    let season = SeasonRecord { season_number: 1, episodes: vec![episode], ..Default::default() };
    SeriesRecord { seasons: vec![season], ..wanted(id) }
}

#[tokio::test]
async fn an_episode_renamed_in_case_is_still_its_own() {
    with_quality(async {
        let shelf = Shelf::new("renamed-in-case");
        let (plugin, cfg) = (Tv::default(), config(&shelf));
        let folder = PathBuf::from(shelf.library()).join("Kestrel (1998)/Season 01");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Kestrel - S01E01.mkv"), "one").unwrap();
        plugin.series.put(&holding("a", "Kestrel (1998)/Season 01/Kestrel - S01E01.mkv")).await.unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        rename(&folder.join("Kestrel - S01E01.mkv"), &folder.join("kestrel - s01e01.mkv")).unwrap();
        for _ in 0..2 {
            let said = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((said.missing, said.skipped), (0, vec![]));
            let kept = plugin.series.list().await.unwrap();
            let files: Vec<_> = kept.iter().flat_map(|s| s.episode_files().map(|(_, _, f)| f)).collect();
            assert_eq!((kept.len(), files), (1, vec!["Kestrel (1998)/Season 01/kestrel - s01e01.mkv"]));
        }
    })
    .await;
}

#[tokio::test]
async fn a_file_another_series_holds_is_never_recycled() {
    with_quality(async {
        let titles = ["a", "b"].map(|id| holding(id, "Kestrel.mkv"));
        replacing::a_file_another_title_holds_is_never_recycled(&Shelf::new("held"), titles, "KESTREL.mkv").await;
    })
    .await;
}

#[tokio::test]
async fn a_file_that_cant_be_whole_is_marked_and_left() {
    with_quality(async {
        let shelf = Shelf::new("broken");
        let (plugin, cfg) = (Tv::default(), config(&shelf));
        let files = ["Kestrel (1998)/Season 01/Kestrel - S01E01.mkv", "Ferry (1998)/Season 01/Ferry - S01E01.mkv"];
        for title in [holding("a", files[0]), holding("b", files[1])] {
            plugin.series.put(&title).await.unwrap();
        }
        broken::a_file_that_cant_be_whole_is_marked_and_left(&plugin, &cfg, files).await;
    })
    .await;
}

#[tokio::test]
async fn a_scanned_series_with_no_poster_is_asked_for_once() {
    let shelf = Shelf::new("covers");
    let files = ["Kestrel (1998)/Season 01/Kestrel - S01E01.mkv", "Kestrel (1998)/poster.jpg"];
    covers::a_scanned_title_with_no_cover_is_asked_for_once(&Tv::default(), &config(&shelf), files).await;
}

#[tokio::test]
async fn what_stops_a_series_poster_is_in_its_history() {
    let shelf = Shelf::new("covers-stopped");
    let file = "Kestrel (1998)/Season 01/Kestrel - S01E01.mkv";
    covers::what_stops_a_cover_is_in_its_titles_history(&Tv::default(), &config(&shelf), file).await;
}
