#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use chrono::NaiveDate;
use palantarr_manager::testing::{broker_answering, hold_grab_corpus};
use palantarr_manager::{Described, Imports, Keeper, Manager, RssSyncSummary, Scans};
use palantarr_plugin_palantarr_tv::{
    EpisodeRecord, SeasonRecord, SeriesRecord, Tv, TvConfig, TvSettings, judge_releases,
    matching::{WantedTarget, fit},
};
use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{
    AppRequest, CalendarQuery, Download, FillContext, FillData, ItemRef, LibraryQuery, Release, RequestStatus, events,
    runtime::{self, Plugin},
};
use serde::Deserialize;
use serde_json::{Value, json};

use palantarr_sdk::testing::TempDir;

#[tokio::test]
async fn folder_scan_populates_hierarchical_parts_and_external_ids() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan");
        let lib = tmp.path().join("library");
        let show_dir = lib.join("Andor (2022) {tvdb-393199} {tmdb-83867}").join("Season 01");
        std::fs::create_dir_all(&show_dir).unwrap();
        std::fs::write(show_dir.join("Andor.S01E01.Kassa.1080p.WEB-DL.HEVC.mkv"), b"ep1-video-bytes").unwrap();
        std::fs::write(show_dir.join("Andor.S01E02-E03.Reckoning.1080p.WEB-DL.HEVC.mkv"), b"ep23-video-bytes").unwrap();

        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..TvConfig::default()
        };

        let plugin = Tv::default();
        let summary = plugin.scan_library_with(&cfg).await.expect("scan succeeds");
        assert_eq!(summary.scanned_files, 2);
        assert_eq!(summary.matched, 3);
        assert_eq!(summary.total, 1);

        let items = plugin.library(LibraryQuery::default()).await.unwrap();
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.id, "393199");
        assert_eq!(item.title, "Andor");
        assert!(item.available);
        assert_eq!(item.external_ids.get("tvdb").map(String::as_str), Some("393199"));
        assert_eq!(item.external_ids.get("tmdb").map(String::as_str), Some("83867"));
        assert_eq!(item.fields.get("episodes_have"), Some(&json!(3)));
        assert_eq!(item.fields.get("episode_progress"), Some(&json!("3/3 (100%)")));

        // Hierarchical parts: Season 1 -> Episodes 1, 2, 3
        assert_eq!(item.parts.len(), 1);
        assert_eq!(item.parts[0].id, "s1");
        assert_eq!(item.parts[0].kind.as_deref(), Some("season"));
        assert!(item.parts[0].available);
        assert_eq!(item.parts[0].parts.len(), 3);
        assert_eq!(item.parts[0].parts[0].id, "s1e1");
        assert_eq!(item.parts[0].parts[2].id, "s1e3");
        assert!(item.parts[0].parts.iter().all(|p| p.available));
    })
    .await;
}

/// A JPEG's first bytes, and a few more.
const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, b' ', b'a'];

#[tokio::test]
async fn a_series_folders_poster_is_its_image() {
    FakeServer::serving(async {
        let tmp = TempDir::new("art-scan");
        let lib = tmp.path().join("library");
        let show = lib.join("Andor (2022) {tvdb-393199}");
        std::fs::create_dir_all(show.join("Season 01")).unwrap();
        std::fs::write(show.join("Season 01/Andor.S01E01.Kassa.1080p.WEB-DL.mkv"), b"ep1").unwrap();
        std::fs::write(show.join("folder.jpg"), JPEG).unwrap();
        let cfg = TvConfig { library_root: lib.to_string_lossy().into_owned(), ..TvConfig::default() };
        let plugin = Tv::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let items = plugin.library(LibraryQuery::default()).await.unwrap();
        assert_eq!(items[0].image.as_deref(), Some("plugin-image:art/Andor (2022) {tvdb-393199}/folder.jpg"));
        std::fs::remove_file(show.join("folder.jpg")).unwrap();
        plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(plugin.library(LibraryQuery::default()).await.unwrap()[0].image, None, "gone, it's gone");
    })
    .await;
}

#[tokio::test]
async fn a_seasons_poster_and_an_episodes_thumb_are_their_parts_images() {
    FakeServer::serving(async {
        let tmp = TempDir::new("art-parts");
        let lib = tmp.path().join("library");
        let show = lib.join("Andor (2022) {tvdb-393199}");
        for dir in ["Season 01", "Season 02", "Season 03"] {
            std::fs::create_dir_all(show.join(dir)).unwrap();
        }
        std::fs::write(show.join("Season 01/Andor.S01E01.Kassa.1080p.WEB-DL.mkv"), b"ep1").unwrap();
        std::fs::write(show.join("Season 01/Andor.S01E02.That.Would.Be.Me.1080p.WEB-DL.mkv"), b"ep2").unwrap();
        std::fs::write(show.join("Season 02/Andor.S02E01.One.Year.Later.1080p.WEB-DL.mkv"), b"ep3").unwrap();
        std::fs::write(show.join("Season 03/Andor.S03E01.Later.1080p.WEB-DL.mkv"), b"ep4").unwrap();
        // Media servers' names: a season's poster in the series'
        // folder or its own, an episode's thumb beside it.
        std::fs::write(show.join("season01-poster.jpg"), JPEG).unwrap();
        std::fs::write(show.join("Season 02/poster.jpg"), JPEG).unwrap();
        std::fs::write(show.join("Season 01/Andor.S01E01.Kassa.1080p.WEB-DL-thumb.jpg"), JPEG).unwrap();
        let cfg = TvConfig { library_root: lib.to_string_lossy().into_owned(), ..TvConfig::default() };
        let plugin = Tv::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let item = plugin.library(LibraryQuery::default()).await.unwrap().remove(0);
        let image = |season: usize| item.parts[season].image.as_deref();
        let folder = "plugin-image:art/Andor (2022) {tvdb-393199}";
        assert_eq!(image(0), Some(format!("{folder}/season01-poster.jpg").as_str()));
        assert_eq!(image(1), Some(format!("{folder}/Season 02/poster.jpg").as_str()));
        assert_eq!(image(2), None, "none of its own: none");
        let episodes = &item.parts[0].parts;
        let thumb = format!("{folder}/Season 01/Andor.S01E01.Kassa.1080p.WEB-DL-thumb.jpg");
        assert_eq!(episodes[0].image.as_deref(), Some(thumb.as_str()));
        assert_eq!(episodes[1].image, None);
    })
    .await;
}

/// A series no catalogue has art of gets its release's, asked for by the
/// ids the release goes by.
#[tokio::test]
async fn a_series_art_is_asked_for_by_its_releases_ids_too() {
    let server = FakeServer::start().await;
    let brokered: Arc<Mutex<Vec<palantarr_sdk::BrokerRequest>>> = Arc::default();
    let heard = brokered.clone();
    server.answer_broker(move |asked| {
        heard.lock().unwrap().push(asked.clone());
        Ok(palantarr_sdk::BrokerResponse::default())
    });
    server
        .within(async {
            let tmp = TempDir::new("tv-release-art");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            plugin.request_series(&ItemRef::new("series", "371980")).await.unwrap();
            severance_known(&plugin).await;
            let mut rec = plugin.series.get("371980").await.unwrap().unwrap();
            rec.grabs.grabbed_from(palantarr_sdk::FileRelease {
                external_ids: [("shop".to_owned(), "pack".to_owned())].into(),
                ..palantarr_sdk::FileRelease::named("Severance.S01")
            });
            plugin.series.put(&rec).await.unwrap();

            let imported = plugin.import_download_with(&cfg, &season_pack(&dl), Some("371980")).await.unwrap();
            assert_eq!(imported.imported_files, 2);
        })
        .await;
    let brokered = brokered.lock().unwrap();
    let art = brokered.iter().find(|a| a.capability == "artwork").expect("its art asked for");
    assert_eq!(art.payload["items"][0]["external_ids"]["shop"], "pack", "{:?}", art.payload);
}

#[tokio::test]
async fn request_season_pack_import_calendar_and_recycle_lifecycle() {
    let server = FakeServer::start().await;
    // A catalogue with a series' poster and backdrop.
    server.answer_broker(|asked| {
        let payload = json!([{ "roles": { "cover": "plugin-image:s/poster", "backdrop": "plugin-image:s/backdrop" } }]);
        Ok(match asked.capability.as_str() {
            "artwork" => palantarr_sdk::BrokerResponse {
                answers: vec![palantarr_sdk::BrokerAnswer { plugin: "catalogue".into(), payload }],
                failures: vec![],
            },
            _ => palantarr_sdk::BrokerResponse::default(),
        })
    });
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, b' ', b'b'];
    server.image("catalogue", "s/poster", "image/png", png);
    server.image("catalogue", "s/backdrop", "image/png", png);
    server
        .within(async {
            let tmp = TempDir::new("lifecycle");
            let lib = tmp.path().join("library");
            let dl = tmp.path().join("downloads");
            let recycle = tmp.path().join("recycle");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();

            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                recycle_dir: recycle.to_string_lossy().into_owned(),
                ..TvConfig::default()
            };

            // 1. Storage check passes on same filesystem.
            let check = palantarr_manager::check_storage(&cfg.library_root, &cfg.downloads_root, &cfg.remote_paths);
            assert!(check.ok, "expected same-fs check to pass: {}", check.message);

            let plugin = Tv::default();

            // 2. Request only Season 1 of a series.
            let outcome = plugin
                .request_series(&ItemRef {
                    media_type: "series".into(),
                    item_id: "371980".into(),
                    variant: Some("uhd-4k".into()),
                    parts: vec!["s1".into()],
                })
                .await
                .unwrap();
            assert_eq!(outcome.status, RequestStatus::Approved);

            severance_known(&plugin).await;

            // 3. Calendar returns upcoming monitored episodes.
            let cal = plugin
                .calendar(CalendarQuery {
                    start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                    end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                })
                .await
                .unwrap();
            assert_eq!(cal.len(), 2);
            assert_eq!(cal[0].label, "Series premiere");
            assert_eq!(cal[1].label, "Airs");

            // 4. Queue shows series with missing episodes.
            let queue = plugin.handle_capability("queue", json!({})).await.unwrap();
            assert_eq!(queue["items"].as_array().unwrap().len(), 1);

            // 5. Import a completed season-pack directory containing both
            // episodes (plus a sample file), into the series' folder, its
            // poster there already.
            std::fs::create_dir_all(lib.join("Severance (2022)")).unwrap();
            std::fs::write(lib.join("Severance (2022)/poster.jpg"), JPEG).unwrap();
            let pack_dir = season_pack(&dl);
            let imported = plugin.import_download_with(&cfg, &pack_dir, Some("371980")).await.unwrap();
            assert_eq!(imported.imported_files, 2);
            assert_eq!(imported.imported_episodes, vec!["S01E01", "S01E02"]);
            for rel in &imported.destination_paths {
                assert!(lib.join(rel).is_file(), "expected imported episode at {rel}");
            }
            // What's written beside them comes from what it announces: each
            // episode's title; no cover linked elsewhere.
            let sent = server.events().into_iter().rfind(|e| e.kind == "media.available").unwrap();
            let titles: Vec<_> = sent.payload["files"].as_array().unwrap().iter().map(|f| f["title"].clone()).collect();
            assert_eq!(titles, [json!("Good News About Hell"), json!("Half Loop")]);
            assert_eq!(sent.payload["files"][0]["kind"], "episode");
            assert!(sent.payload.get("artwork").is_none_or(|a| a.as_array().is_some_and(Vec::is_empty)));

            let series = plugin.series.get("371980").await.unwrap().unwrap();
            assert_eq!(
                palantarr_manager::Title::to_item(&series).image.as_deref(),
                Some("plugin-image:art/Severance (2022)/poster.jpg")
            );
            // Its fanart fetched from the catalogue; its poster, there, kept.
            assert_eq!(std::fs::read(lib.join("Severance (2022)/fanart.png")).unwrap(), png);
            assert_eq!(std::fs::read(lib.join("Severance (2022)/poster.jpg")).unwrap(), JPEG);
            assert!(!lib.join("Severance (2022)/poster.png").exists());

            // 6. Status, widget fill, dataset, and history reflect the imported season.
            assert_season_imported(&plugin).await;

            // 7. Remove with delete_files: true recycles both files into recycleDir.
            let removed = plugin.remove_series_with(&cfg, "371980", None, true).await.unwrap();
            assert!(removed.deleted_files);
            assert_eq!(removed.recycled.len(), 2);
            for p in &removed.recycled {
                assert!(Path::new(p).is_file());
            }
            for rel in &imported.destination_paths {
                assert!(!lib.join(rel).exists());
            }
            assert!(plugin.series.list().await.unwrap().is_empty());
        })
        .await;
}

/// Enriches the requested series with what is known of it: its title,
/// and season 1's two monitored episodes with upcoming air dates.
async fn severance_known(plugin: &Tv) {
    let mut rec = plugin.series.get("371980").await.unwrap().unwrap();
    rec.about.title = "Severance".into();
    rec.about.year = Some(2022);
    rec.network = Some("Apple TV+".into());
    rec.about.external_ids.insert("tvdb".into(), "371980".into());
    rec.seasons = vec![SeasonRecord {
        season_number: 1,
        monitored: true,
        episodes: vec![
            EpisodeRecord {
                season_number: 1,
                episode_number: 1,
                title: Some("Good News About Hell".into()),
                air_date: Some("2026-12-05".into()),
                monitored: true,
                ..Default::default()
            },
            EpisodeRecord {
                season_number: 1,
                episode_number: 2,
                title: Some("Half Loop".into()),
                air_date: Some("2026-12-12".into()),
                monitored: true,
                ..Default::default()
            },
        ],
        art: None,
    }];
    plugin.series.put(&rec).await.unwrap();
}

/// A completed season-pack download in `downloads`: both episodes, plus a
/// sample file. Its folder.
fn season_pack(downloads: &Path) -> PathBuf {
    let pack_dir = downloads.join("Severance.S01.2160p.WEB-DL.HEVC-GRP");
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(pack_dir.join("Severance.S01E01.2160p.WEB-DL.HEVC.mkv"), b"ep1-4k-bytes").unwrap();
    std::fs::write(pack_dir.join("Severance.S01E02.2160p.WEB-DL.HEVC.mkv"), b"ep2-4k-bytes").unwrap();
    std::fs::write(pack_dir.join("sample-severance.mkv"), b"tiny-sample").unwrap();
    pack_dir
}

/// Status, widget fill, dataset and history once the season is imported.
async fn assert_season_imported(plugin: &Tv) {
    let statuses = plugin.request_status(vec![ItemRef::new("series", "371980")]).await.unwrap();
    assert!(statuses[0].announces, "a manager says what arrives");
    assert_eq!(statuses[0].status, RequestStatus::Available);
    assert_eq!(statuses[0].progress, Some(100.0));

    let fill = plugin.fill("tv-summary", FillContext::default()).await.unwrap();
    match fill {
        FillData::Stat { value, link, .. } => {
            assert_eq!(value, "1");
            let library = "#view?reads=library&type=series";
            assert_eq!(link.as_deref(), Some(library), "the widget opens its type's library");
        }
        other => panic!("unexpected fill: {other:?}"),
    }

    let ds = plugin.dataset("series").await.unwrap();
    assert_eq!(ds.rows.len(), 1);
    assert_eq!(ds.rows[0].get("episodes_have"), Some(&json!(2)));
    assert_eq!(ds.rows[0].get("missing_episodes"), Some(&json!(0)));

    let history = plugin.handle_capability("history", json!({ "event_type": "imported" })).await.unwrap();
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
}

/// What a series manager exports: one series, one season, an episode on
/// disk and one missing.
fn exported_series() -> Value {
    json!({ "titles": [{
        "title": "Night Shift", "year": 2008, "status": "ended", "monitored": true,
        "external_ids": { "tvdb": "81189", "tmdb": "1396", "imdb": "t0903747" },
        "profile": "Ultra-HD", "tags": ["favorites", "4k"], "folder": "/tv/Night Shift",
        "fields": { "network": "Channel 9", "certification": "TV-MA" },
        "parts": [{ "kind": "season", "number": 1, "monitored": true, "parts": [
            { "kind": "episode", "number": 2, "title": "Second", "released": "2008-01-27", "monitored": true },
            { "kind": "episode", "number": 1, "title": "Pilot", "released": "2008-01-20", "monitored": true,
              "file": { "path": "Season 01/S01E01.mkv", "quality": "WEBDL-1080p", "size_bytes": 700 } }
        ] }]
    }] })
}

#[tokio::test]
async fn another_managers_series_import_with_a_dry_run_and_again_unchanged() {
    palantarr_manager::testing::with_quality(async {
        let answer =
            json!({ "answers": [{ "plugin": "series-manager", "payload": exported_series() }], "failures": [] });
        let host = broker_answering(Some(answer)).await;
        let plugin = Tv::default();
        let cfg = TvConfig::default();
        let dry = palantarr_sdk::LibraryImportRequest { dry_run: true, ..Default::default() };

        // 1. A dry run says what it would do and changes nothing.
        let preview = plugin.import_on(&host, &cfg, &dry).await.expect("dry run");
        assert_eq!((preview.from.as_str(), preview.created), ("series-manager", 1));
        let t = &preview.titles[0];
        assert_eq!((t.profile.as_str(), t.parts, t.parts_on_disk), ("Ultra-HD", 2, 1));
        assert!(plugin.series.list().await.unwrap().is_empty(), "a dry run writes nothing");

        // 2. The import keeps the series, its season and both episodes.
        let apply = palantarr_sdk::LibraryImportRequest { dry_run: false, ..dry };
        let applied = plugin.import_on(&host, &cfg, &apply).await.expect("import");
        assert_eq!((applied.created, applied.updated, applied.unchanged), (1, 0, 0));
        let saved = plugin.series.get("81189").await.unwrap().expect("saved by its tvdb id");
        assert_eq!((saved.about.title.as_str(), saved.status.as_str()), ("Night Shift", "ended"));
        assert_eq!(saved.tags, vec!["4k", "favorites"]);
        assert_eq!((saved.network.as_deref(), saved.certification.as_deref()), (Some("Channel 9"), Some("TV-MA")));
        assert_eq!((saved.episodes_have(), saved.episodes_total(), saved.missing_episodes()), (1, 2, 1));
        // Its folder in TV's library, by the other manager's folder's name:
        // that manager's path is its own machine's.
        assert_eq!(saved.folder_path.as_deref(), Some("Night Shift"));

        // 3. Again: unchanged, nothing doubled.
        let rerun = plugin.import_on(&host, &cfg, &apply).await.expect("rerun");
        assert_eq!((rerun.created, rerun.updated, rerun.unchanged), (0, 0, 1));
        assert_eq!(plugin.series.list().await.unwrap().len(), 1);
    })
    .await;
}

#[tokio::test]
async fn http_router_serves_manifest_and_docs() {
    let app = runtime::router(Arc::new(Tv::default()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let _conn = tokio::net::TcpStream::connect(addr).await.unwrap();
    let doc = Tv::default().doc_file("README.md").expect("README.md present");
    assert!(String::from_utf8_lossy(&doc.body).contains("Palantarr TV"));

    server.abort();
}

#[test]
fn series_record_defaults_serialize_cleanly() {
    let rec = SeriesRecord {
        id: "1".into(),
        about: Described { title: "Test".into(), ..Default::default() },
        status: "continuing".into(),
        monitored: true,
        updated_at: "2026-11-27T00:00:00Z".into(),
        ..Default::default()
    };
    let val: Value = serde_json::to_value(&rec).unwrap();
    assert_eq!(val["title"], "Test");
}

#[derive(Deserialize)]
struct GrabWanted {
    title: String,
    year: Option<i32>,
    season: u32,
    /// The season's episodes by their absolute numbers, where known.
    #[serde(default)]
    absolute: BTreeMap<u32, u32>,
    /// The series' other names, as its catalogue gives them.
    #[serde(default)]
    aliases: Vec<String>,
    /// Its catalogue ids.
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
}

/// Each case: a wanted season and an indexer result of acceptable quality;
/// is it grabbed?
#[test]
fn grab_corpus_takes_only_the_wanted_series() {
    hold_grab_corpus(include_str!("grab_corpus.json"), |wanted: GrabWanted, release| {
        let target = WantedTarget {
            series_title: wanted.title,
            year: wanted.year,
            season: wanted.season,
            missing_episodes: vec![],
            missing_air_dates: Default::default(),
            absolute: wanted.absolute,
            aliases: wanted.aliases,
            external_ids: wanted.external_ids,
            ..Default::default()
        };
        let candidate = Release {
            download_url: Some("https://idx/r.nzb".into()),
            protocol: "nzb".into(),
            size_bytes: 2_000_000_000,
            seeders: None,
            ..release
        };
        fit(&candidate, &target, &Default::default()).is_some()
    });
}

#[test]
fn the_best_is_the_highest_accepted_score_then_the_most_episodes() {
    let release = |title: &str| Release {
        title: title.into(),
        download_url: Some(format!("https://idx/{title}.nzb")),
        protocol: "nzb".into(),
        ..Default::default()
    };
    let series =
        SeriesRecord { about: Described { title: "Andor".into(), ..Default::default() }, ..Default::default() };
    let target =
        WantedTarget { series_title: "Andor".into(), season: 1, missing_episodes: vec![1, 2], ..Default::default() };
    let found = ["Andor.S01E01.1080p-GRP", "Andor.S01E01E02.1080p-GRP", "Andor.S01E02.2160p-GRP", "Other.S01E01-GRP"]
        .map(release);
    let score = |accepted, score| palantarr_sdk::ReleaseScore { accepted, score, ..Default::default() };
    let best = |scores: &[palantarr_sdk::ReleaseScore]| {
        let judged = judge_releases(&series, &target, "S01", &found, &[], scores);
        judged.into_iter().find(|j| j.rejected.is_none()).map(|j| j.candidate.title)
    };
    let refused = score(false, 1);
    let picked = best(&[score(true, 10), score(true, 10), score(false, 99), score(true, 50)]);
    assert_eq!(picked.as_deref(), Some("Andor.S01E01E02.1080p-GRP"), "another series isn't, whatever its score");
    assert_eq!(best(&[refused.clone(), refused.clone(), refused.clone(), refused]), None);
}

#[tokio::test]
async fn a_season_search_that_fails_is_recorded_once_in_history_not_reported_as_nothing_found() {
    let series = SeriesRecord {
        id: "s".into(),
        about: Described { title: "Some Show".into(), ..Default::default() },
        status: "continuing".into(),
        monitored: true,
        quality_profile: "hd-1080p".into(),
        seasons: vec![SeasonRecord { season_number: 1, monitored: true, episodes: vec![], art: None }],
        updated_at: "2026-12-01T00:00:00Z".into(),
        ..Default::default()
    };
    let indexer_failed = json!({ "answers": [], "failures": [{ "plugin": "idx-a", "error": "timed out" }] });
    for (answer, says) in [(Some(indexer_failed), "idx-a: timed out"), (None, "broker down")] {
        FakeServer::serving(async {
            let host = broker_answering(answer).await;
            let plugin = Tv::default();
            plugin.series.put(&series).await.unwrap();
            for _ in 0..2 {
                let summary = plugin.search_and_grab_series_on(&host, "s", None, false).await.unwrap();
                assert!(summary.grabbed.is_empty());
                assert!(summary.failures.iter().any(|f| f.contains(says)), "{says}: {:?}", summary.failures);
            }
            let failed: Vec<_> =
                plugin.list_history().await.unwrap().into_iter().filter(|h| h.event_type == "failed").collect();
            assert_eq!(failed.len(), 1, "{says}: {failed:?}");
            assert_eq!(failed[0].title, "Some Show");
            let details = failed[0].details.as_deref().unwrap_or_default();
            assert!(details.starts_with("S01: ") && details.contains(says), "{details}");
        })
        .await;
    }
}

#[tokio::test]
async fn admin_work_needs_someone_who_manages_plugins() {
    let plugin = Tv::default();
    // Not called for anyone: refused, not let through.
    for (method, path) in [("POST", "import"), ("GET", "releases"), ("POST", "grab")] {
        let r = plugin
            .app(AppRequest { method: method.into(), path: path.into(), query: BTreeMap::new(), body: None })
            .await;
        assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::Forbidden(_))), "{path}: {r:?}");
    }
    let r = plugin.handle_capability("library.import", json!({})).await;
    assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::Forbidden(_))), "{r:?}");
}

#[tokio::test]
async fn a_download_another_plugin_started_is_imported_only_when_handed_over() {
    FakeServer::serving(async {
        let tmp = TempDir::new("handed-over");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        let pack = dl.join("Severance.S01.1080p.WEB-DL-GRP");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("Severance.S01E01.1080p.WEB-DL.mkv"), b"ep1").unwrap();
        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let episode = |n| EpisodeRecord { season_number: 1, episode_number: n, monitored: true, ..Default::default() };
        plugin
            .series
            .put(&SeriesRecord {
                id: "371980".into(),
                about: Described { title: "Severance".into(), ..Default::default() },
                monitored: true,
                seasons: vec![SeasonRecord {
                    season_number: 1,
                    monitored: true,
                    episodes: vec![episode(1)],
                    art: None,
                }],
                ..Default::default()
            })
            .await
            .unwrap();

        // Its client names a title TV doesn't keep: not TV's to import.
        let done = Download {
            id: "abc".into(),
            title: "Severance.S01.1080p.WEB-DL-GRP".into(),
            status: "completed".into(),
            media_type: Some("series".into()),
            item_id: Some("wish-series-severance".into()),
            path: Some(pack.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let event = done.clone().event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
        plugin.on_event_with(&cfg, &event).await.unwrap();
        assert_eq!(plugin.series.get("371980").await.unwrap().unwrap().missing_episodes(), 1);

        // Handed over by the plugin that started it, it is, by its name.
        let handed = Download { item_id: None, ..done };
        let filed = plugin.import_finished(&cfg, &handed).await.unwrap().unwrap();
        assert_eq!((filed.series_id.as_str(), filed.series_title.as_str()), ("371980", "Severance"));
        assert_eq!(plugin.series.get("371980").await.unwrap().unwrap().missing_episodes(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_file_handed_over_as_identified_is_filed_under_that_series_not_its_name() {
    FakeServer::serving(async {
        let tmp = TempDir::new("identified");
        let (lib, inbox) = (tmp.path().join("library"), tmp.path().join("inbox"));
        std::fs::create_dir_all(&inbox).unwrap();
        let file = inbox.join("Lumon.S01E01.1080p.WEB-DL.mkv");
        std::fs::write(&file, b"ep1").unwrap();
        let cfg = TvConfig { library_root: lib.to_string_lossy().into_owned(), ..TvConfig::default() };
        let plugin = Tv::default();
        let episode = |n| EpisodeRecord { season_number: 1, episode_number: n, monitored: true, ..Default::default() };
        plugin
            .series
            .put(&SeriesRecord {
                id: "371980".into(),
                about: Described {
                    title: "Severance".into(),
                    external_ids: BTreeMap::from([("tvdb".into(), "371980".into())]),
                    ..Default::default()
                },
                monitored: true,
                seasons: vec![SeasonRecord {
                    season_number: 1,
                    monitored: true,
                    episodes: vec![episode(1)],
                    art: None,
                }],
                ..Default::default()
            })
            .await
            .unwrap();
        let picked = palantarr_sdk::Candidate {
            media_type: "series".into(),
            title: "Severance".into(),
            external_ids: BTreeMap::from([("tvdb".into(), "371980".into())]),
            parts: vec!["s1e1".into()],
            confidence: 40,
            ..Default::default()
        };
        let handed = Download {
            id: "inbox".into(),
            title: "Lumon.S01E01.1080p.WEB-DL.mkv".into(),
            status: "completed".into(),
            path: Some(file.to_string_lossy().into_owned()),
            identified: Some(picked),
            ..Default::default()
        };
        let filed = plugin.import_finished(&cfg, &handed).await.unwrap().unwrap();
        assert_eq!((filed.series_id.as_str(), filed.series_title.as_str()), ("371980", "Severance"));
        assert_eq!(plugin.series.get("371980").await.unwrap().unwrap().missing_episodes(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_finished_season_download_is_imported_and_its_progress_shown_meanwhile() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("download");
            let lib = tmp.path().join("library");
            let dl = tmp.path().join("downloads");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            let episode =
                |n| EpisodeRecord { season_number: 1, episode_number: n, monitored: true, ..Default::default() };
            let wanted = |id: &str, title: &str| SeriesRecord {
                id: id.into(),
                about: Described { title: title.into(), ..Default::default() },
                monitored: true,
                seasons: vec![SeasonRecord {
                    season_number: 1,
                    monitored: true,
                    episodes: vec![episode(1), episode(2)],
                    art: None,
                }],
                ..Default::default()
            };
            let mut severance = wanted("371980", "Severance");
            severance.grabs.grabbed("Severance.S01.2160p.WEB-DL.HEVC-GRP");
            plugin.series.put(&severance).await.unwrap();
            plugin.series.put(&wanted("81189", "Breaking Bad")).await.unwrap();

            // Meanwhile: one download says which series it's for; another, untagged, by its name.
            let tagged = Download {
                id: "abc".into(),
                title: "Severance.S01.2160p.WEB-DL.HEVC-GRP".into(),
                status: "downloading".into(),
                progress: 42.0,
                media_type: Some("series".into()),
                item_id: Some("371980".into()),
                ..Default::default()
            };
            let named = Download {
                id: "def".into(),
                title: "Breaking.Bad.S01.1080p.BluRay-GRP".into(),
                status: "stalled".into(),
                progress: 7.0,
                ..Default::default()
            };
            let queue = json!(plugin.queue_from(&[tagged.clone(), named]).await.unwrap());
            let row = |id: &str| queue["items"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone();
            assert_eq!(
                (row("371980")["status"].clone(), row("371980")["progress"].clone()),
                (json!("downloading"), json!(42.0))
            );
            assert_eq!(
                (row("81189")["status"].clone(), row("81189")["progress"].clone()),
                (json!("stalled"), json!(7.0))
            );

            // Finished: the folder it names is imported for that series.
            let pack = dl.join("Severance.S01.2160p.WEB-DL.HEVC-GRP");
            std::fs::create_dir_all(&pack).unwrap();
            std::fs::write(pack.join("Severance.S01E01.2160p.WEB-DL.HEVC.mkv"), b"ep1").unwrap();
            std::fs::write(pack.join("Severance.S01E02.2160p.WEB-DL.HEVC.mkv"), b"ep2").unwrap();
            let done = Download {
                status: "completed".into(),
                progress: 100.0,
                path: Some(pack.to_string_lossy().into_owned()),
                ..tagged
            };
            let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            // A library it can't write to is a failure, not a quiet skip.
            let blocked = dl.join("not-a-folder");
            std::fs::write(&blocked, b"").unwrap();
            let unwritable = TvConfig { library_root: blocked.to_string_lossy().into_owned(), ..cfg.clone() };
            assert!(plugin.on_event_with(&unwritable, &event).await.is_err());
            plugin.on_event_with(&cfg, &event).await.unwrap();
            let series = plugin.series.get("371980").await.unwrap().unwrap();
            assert_eq!(series.missing_episodes(), 0, "{series:?}");
            // Its item lists each episode's file, with the release it came from.
            let files = palantarr_manager::Title::to_item(&series).files;
            assert_eq!(files.iter().map(|f| f.parts.clone()).collect::<Vec<_>>(), [["s1e1"], ["s1e2"]]);
            assert!(files.iter().all(|f| f.size_bytes == Some(3)), "{files:?}");
            let from = files[0].release.as_ref().unwrap();
            assert_eq!(from.name, "Severance.S01.2160p.WEB-DL.HEVC-GRP");
            assert!(from.imported_at.is_some());
            // Announced by the media root's names: its sidecars are written beside it.
            palantarr_manager::testing::assert_arrivals_in_media_root(&server, &lib);
        })
        .await;
}

#[test]
fn a_file_holding_several_episodes_is_listed_once_with_each() {
    let ep = |n: u32, path: Option<&str>| EpisodeRecord {
        season_number: 1,
        episode_number: n,
        has_file: path.is_some(),
        file_path: path.map(Into::into),
        size_bytes: path.map(|_| 9),
        ..Default::default()
    };
    let series = SeriesRecord {
        id: "s".into(),
        seasons: vec![SeasonRecord {
            season_number: 1,
            monitored: true,
            episodes: vec![ep(1, Some("S/S01E01-E02.mkv")), ep(2, Some("S/S01E01-E02.mkv")), ep(3, None)],
            art: None,
        }],
        ..Default::default()
    };
    let files = palantarr_manager::Title::to_item(&series).files;
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!((files[0].name.as_str(), files[0].size_bytes), ("S/S01E01-E02.mkv", Some(9)));
    assert_eq!(files[0].parts, ["s1e1", "s1e2"]);
    assert_eq!(files[0].release, None, "not known: not grabbed here");
}

#[tokio::test]
async fn an_episode_below_the_cutoff_is_searched_again_until_it_is_met() {
    palantarr_manager::testing::with_quality(async {
    let cutoff = palantarr_manager::testing::CUTOFF;
    let has = |n: u32, quality: &str| EpisodeRecord {
        season_number: 1,
        episode_number: n,
        monitored: true,
        has_file: true,
        quality: Some(quality.into()),
        ..Default::default()
    };
    let series = |episodes| SeriesRecord {
        id: "s".into(),
        about: Described { title: "Some Show".into(), ..Default::default() },
        status: "continuing".into(),
        monitored: true,
        quality_profile: "hd-1080p".into(),
        seasons: vec![SeasonRecord { season_number: 1, monitored: true, episodes, art: None }],
        updated_at: "2026-12-01T00:00:00Z".into(),
        ..Default::default()
    };
    let release = |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}.nzb"), "protocol": "nzb", "size_bytes": 1 });
    let found = json!({ "answers": [{ "plugin": "idx", "payload": { "results": [
        release("Some.Show.S01E01.720p.HDTV.x264-GRP"),
        release("Some.Show.S01E02.2160p.WEB-DL.H264-GRP"),
        release("Some.Show.S01E01.1080p.WEB-DL.H264-GRP"),
    ] } }] });
    let host = broker_answering(Some(found)).await;
    let plugin = Tv::default();

    // E01 is below the cutoff, E02 meets it: only E01 is wanted, and only
    // by a better release than the one it has.
    plugin.series.put(&series(vec![has(1, "HDTV 720p"), has(2, cutoff)])).await.unwrap();
    let summary = plugin.search_and_grab_series_on(&host, "s", None, true).await.unwrap();
    assert_eq!(summary.searched_seasons, 1);
    let titles: Vec<_> = summary.grabbed.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(titles, ["Some.Show.S01E01.1080p.WEB-DL.H264-GRP"]);

    // Every episode at the cutoff: nothing to search for.
    plugin.series.put(&series(vec![has(1, cutoff), has(2, "Bluray 1080p")])).await.unwrap();
    let summary = plugin.search_and_grab_series_on(&host, "s", None, true).await.unwrap();
    assert_eq!((summary.searched_seasons, summary.grabbed.len()), (0, 0));
    })
    .await;
}

/// Searches season 1 of a series whose E01 has `have`, the indexers
/// offering `offered`, under a profile that ranks qualities its own way
/// (HDTV over WEB-DL over Bluray, its cutoff HDTV): the titles it grabs.
async fn grabbed_under_a_profile_of_its_own(have: &str, offered: &[&str]) -> Vec<String> {
    let own = |name: &str| ["Bluray", "WEB-DL", "HDTV"].iter().position(|q| name.contains(q)).map_or(0, |i| i + 1);
    let results: Vec<_> = offered
        .iter()
        .map(|t| json!({ "title": t, "download_url": format!("https://idx/{t}.nzb"), "protocol": "nzb", "size_bytes": 1 }))
        .collect();
    let server = FakeServer::start().await;
    server.answer_broker(move |asked| {
        let payload = match asked.capability.as_str() {
            "indexer.search" => json!({ "results": results }),
            "release.score" => {
                let req: palantarr_sdk::ReleaseScoreRequest = serde_json::from_value(asked.payload.clone()).unwrap();
                let have = req.have.as_deref().map(own);
                let scores: Vec<_> = req
                    .releases
                    .iter()
                    .map(|r| {
                        let score = own(&r.release.title);
                        let accepted = have.is_none_or(|h| score > h);
                        palantarr_sdk::ReleaseScore { accepted, score: score as i32, ..Default::default() }
                    })
                    .collect();
                json!({ "profile": "own", "cutoff_met": have.is_some_and(|h| h >= 3), "scores": scores })
            }
            other => return Err(format!("{other} isn't faked")),
        };
        Ok(serde_json::from_value(json!({ "answers": [{ "plugin": "p", "payload": payload }] })).unwrap())
    });
    let host = server.host();
    let have = have.to_owned();
    server
        .within(async move {
            let plugin = Tv::default();
            let e01 = EpisodeRecord {
                season_number: 1,
                episode_number: 1,
                monitored: true,
                has_file: true,
                quality: Some(have),
                ..Default::default()
            };
            plugin
                .series
                .put(&SeriesRecord {
                    id: "s".into(),
                    about: Described { title: "Some Show".into(), ..Default::default() },
                    status: "continuing".into(),
                    monitored: true,
                    quality_profile: "own".into(),
                    seasons: vec![SeasonRecord { season_number: 1, monitored: true, episodes: vec![e01], art: None }],
                    updated_at: "2026-12-01T00:00:00Z".into(),
                    ..Default::default()
                })
                .await
                .unwrap();
            let summary = plugin.search_and_grab_series_on(&host, "s", None, true).await.unwrap();
            summary.grabbed.into_iter().map(|g| g.title).collect()
        })
        .await
}

#[tokio::test]
async fn an_episode_its_profile_puts_below_the_cutoff_is_upgraded_by_the_profiles_verdict() {
    // Bluray 1080p is below this profile's cutoff, and HDTV 720p better.
    let grabbed = grabbed_under_a_profile_of_its_own("Bluray 1080p", &["Some.Show.S01E01.720p.HDTV.x264-GRP"]).await;
    assert_eq!(grabbed, ["Some.Show.S01E01.720p.HDTV.x264-GRP"]);
}

#[tokio::test]
async fn a_release_its_profile_scores_no_higher_than_the_file_is_not_an_upgrade() {
    // A Bluray parses as a higher quality than WEB-DL; this profile says lower.
    let grabbed = grabbed_under_a_profile_of_its_own("WEB-DL 1080p", &["Some.Show.S01E01.1080p.BluRay.x264-GRP"]).await;
    assert!(grabbed.is_empty(), "{grabbed:?}");
}

#[tokio::test]
async fn an_upgrade_recycles_the_episode_file_it_replaces() {
    FakeServer::serving(async {
        let tmp = TempDir::new("upgrade");
        let (lib, dl, recycle) = (tmp.path().join("library"), tmp.path().join("downloads"), tmp.path().join("recycle"));
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&dl).unwrap();
        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            recycle_dir: recycle.to_string_lossy().into_owned(),
            // Named by quality, so the better file lands beside the old one.
            rename_template: "{series}/S{season:02}E{episode:02} {quality}.{ext}".into(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        plugin
            .series
            .put(&SeriesRecord {
                id: "371980".into(),
                about: Described { title: "Severance".into(), ..Default::default() },
                monitored: true,
                ..Default::default()
            })
            .await
            .unwrap();
        let import = |name: &str| {
            let file = dl.join(name);
            std::fs::write(&file, name.as_bytes()).unwrap();
            file
        };

        let first =
            plugin.import_download_with(&cfg, &import("Severance.S01E01.720p.HDTV.x264.mkv"), Some("371980")).await;
        let old = lib.join(&first.unwrap().destination_paths[0]);
        let now = plugin
            .import_download_with(&cfg, &import("Severance.S01E01.1080p.WEB-DL.H264.mkv"), Some("371980"))
            .await
            .unwrap();

        assert!(lib.join(&now.destination_paths[0]).is_file());
        assert!(!old.exists(), "the replaced file is left at {old:?}");
    })
    .await;
}

#[tokio::test]
async fn episodes_imported_at_once_are_all_kept() {
    FakeServer::serving(async {
        let tmp = TempDir::new("at-once");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        std::fs::create_dir_all(&lib).unwrap();
        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let rec = SeriesRecord {
            id: "371980".into(),
            about: Described { title: "Severance".into(), ..Default::default() },
            monitored: true,
            ..Default::default()
        };
        plugin.series.put(&rec).await.unwrap();
        let downloads: Vec<_> = (1..=6)
            .map(|e| {
                let dir = dl.join(format!("Severance.S01E0{e}.720p.HDTV.x264"));
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!("Severance.S01E0{e}.720p.HDTV.x264.mkv")), [e; 64]).unwrap();
                dir
            })
            .collect();

        // Each finishes as its own event, handled side by side.
        let imports = downloads.iter().map(|d| plugin.import_download_with(&cfg, d, Some("371980")));
        for imported in futures::future::join_all(imports).await {
            imported.unwrap();
        }
        let kept = plugin.series.get("371980").await.unwrap().unwrap();
        assert_eq!(kept.episodes_have(), 6, "{:?}", kept.seasons);
    })
    .await;
}

#[tokio::test]
async fn rss_sync_grabs_from_the_feed_what_a_season_wants() {
    let release = |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}.nzb"), "protocol": "nzb", "size_bytes": 1 });
    let feed = json!({ "results": [
        release("Other.Show.S01E01.1080p.WEB-DL.H264-GRP"),
        release("Some.Show.S01E01.720p.HDTV.x264-GRP"),
        release("Some.Show.S01E01.1080p.WEB-DL.H264-GRP"),
    ] });
    let server = FakeServer::start().await;
    let submitted = Arc::new(Mutex::new(Vec::<Value>::new()));
    let kept = submitted.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "indexer.search" => {
                assert_eq!(asked.payload["query"].as_str().unwrap_or(""), "", "RSS sync reads the feed");
                feed.clone()
            }
            _ => {
                kept.lock().unwrap().push(asked.payload.clone());
                json!({ "id": "1" })
            }
        };
        Ok(serde_json::from_value(json!({ "answers": [{ "plugin": "p", "payload": payload }] })).unwrap())
    });
    let host = server.host();
    server
        .within(async {
            let plugin = Tv::default();
            let wanted = EpisodeRecord { season_number: 1, episode_number: 1, monitored: true, ..Default::default() };
            plugin
                .series
                .put(&SeriesRecord {
                    id: "s".into(),
                    about: Described { title: "Some Show".into(), ..Default::default() },
                    status: "continuing".into(),
                    monitored: true,
                    quality_profile: "hd-1080p".into(),
                    seasons: vec![SeasonRecord {
                        season_number: 1,
                        monitored: true,
                        episodes: vec![wanted],
                        art: None,
                    }],
                    updated_at: "2026-12-01T00:00:00Z".into(),
                    ..Default::default()
                })
                .await
                .unwrap();

            let summary = plugin.rss_sync_on(&host).await.unwrap();
            assert_eq!(summary, RssSyncSummary { releases: 3, grabbed: 1, ..Default::default() });
            let urls: Vec<_> = submitted.lock().unwrap().iter().map(|p| p["url"].clone()).collect();
            assert_eq!(urls, [json!("https://idx/Some.Show.S01E01.1080p.WEB-DL.H264-GRP.nzb")]);
            assert!(plugin.series.get("s").await.unwrap().unwrap().downloading);
            // Recorded under the series, as a picked one is.
            let said = plugin.list_history().await.unwrap();
            assert_eq!((said[0].event_type.as_str(), said[0].title.as_str()), ("grabbed", "Some Show"), "{said:?}");
            let details = said[0].details.as_deref().unwrap_or_default();
            assert!(details.starts_with("Grabbed Some.Show.S01E01.1080p.WEB-DL.H264-GRP (S01, score "), "{details}");
        })
        .await;
}

async fn identified(plugin: &Tv, facts: &palantarr_sdk::IdentifyItem) -> palantarr_sdk::IdentifiedItem {
    let answer = plugin.handle_capability("identify", json!({ "items": [facts] })).await.unwrap();
    let mut answer: palantarr_sdk::Identified = serde_json::from_value(answer).unwrap();
    assert_eq!(answer.items.len(), 1);
    answer.items.remove(0)
}

/// A season of `titles` (none for an untitled episode), numbered from 1.
fn season_of(season_number: u32, titles: &[Option<&str>]) -> SeasonRecord {
    let episodes = (1..)
        .zip(titles)
        .map(|(n, t)| EpisodeRecord {
            season_number,
            episode_number: n,
            title: t.map(str::to_owned),
            ..Default::default()
        })
        .collect();
    SeasonRecord { season_number, monitored: true, episodes, art: None }
}

/// A series of the library: `seasons`, as its catalogue gave them.
fn kept_series(id: &str, title: &str, year: i32, tvdb: &str, seasons: Vec<SeasonRecord>) -> SeriesRecord {
    SeriesRecord {
        id: id.into(),
        about: Described {
            title: title.into(),
            year: Some(year),
            external_ids: BTreeMap::from([("tvdb".into(), tvdb.into())]),
            ..Default::default()
        },
        status: "ended".into(),
        seasons,
        ..Default::default()
    }
}

/// The library the identify cases are held to: Breaking Bad (2008), its
/// seasons unknown; Pioneer One (2010), one season and a special; Some
/// Show (2001), two seasons of three; Hoshi no Kanata (2025), known also
/// as Beyond the Stars, its seasons unknown; Kaze no Michi (2024), two
/// seasons its catalogue numbers through itself, one number (a recap
/// left out of its seasons) skipped.
fn identify_library() -> Vec<SeriesRecord> {
    let pioneer_one = vec![
        season_of(0, &[Some("Behind the Scenes")]),
        season_of(1, &[Some("Earthfall"), None, Some("Alone in the Night"), None, None, None]),
    ];
    let some_show = vec![
        season_of(1, &[Some("Arrival"), Some("Departure"), Some("Return")]),
        season_of(2, &[Some("Second Wind"), Some("Long Night"), Some("Last Light")]),
    ];
    let mut kaze_no_michi = vec![season_of(1, &[None, None, None]), season_of(2, &[None, None])];
    for (e, n) in kaze_no_michi.iter_mut().flat_map(|s| &mut s.episodes).zip([1, 2, 3, 5, 6]) {
        e.absolute = Some(n);
    }
    vec![
        kept_series("bb", "Breaking Bad", 2008, "81189", vec![]),
        kept_series("p1", "Pioneer One", 2010, "170551", pioneer_one),
        kept_series("ss", "Some Show", 2001, "999001", some_show),
        kept_series("km", "Kaze no Michi", 2024, "999003", kaze_no_michi),
        SeriesRecord {
            about: Described {
                aliases: vec![palantarr_sdk::TitleAlias::new("Beyond the Stars")],
                ..kept_series("hk", "Hoshi no Kanata", 2025, "999002", vec![]).about
            },
            ..kept_series("hk", "Hoshi no Kanata", 2025, "999002", vec![])
        },
    ]
}

/// Each case: what's known of a file, and what TV must say it is, against
/// [`identify_library`].
#[tokio::test]
async fn identify_corpus_names_episodes_and_only_episodes() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Tv::default();
            for rec in identify_library() {
                plugin.series.put(&rec).await.unwrap();
            }
            let cases: Vec<palantarr_sdk::IdentifyCase> =
                serde_json::from_str(include_str!("identify_corpus.json")).expect("valid identify corpus json");
            let mut wrong = vec![];
            for case in &cases {
                let answer = identified(&plugin, &case.facts).await;
                if let Err(e) = case.check(&answer) {
                    wrong.push(format!("{e}\n  answered {answer:?}"));
                }
            }
            assert!(wrong.is_empty(), "{} of {} cases wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
        })
        .await;
}

/// The best candidate for a file named `name` (at `path`, if one), against
/// [`identify_library`].
async fn identified_in_library(name: &str, path: Option<&Path>) -> palantarr_sdk::Candidate {
    let plugin = Tv::default();
    for rec in identify_library() {
        plugin.series.put(&rec).await.unwrap();
    }
    let facts = palantarr_sdk::IdentifyItem {
        key: "1".into(),
        name: name.into(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        ..Default::default()
    };
    identified(&plugin, &facts).await.candidates.remove(0)
}

#[tokio::test]
async fn a_season_less_number_its_episodes_title_disagrees_with_is_reported() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let agreed = identified_in_library("PIONEER ONE Ep.1 Earthfall-Pilot.mp4", None).await;
            let best = identified_in_library("PIONEER ONE Ep.2 Earthfall.mp4", None).await;
            assert_eq!(best.parts, ["s1e1"], "its title places it: {best:?}");
            let doubt = best.evidence.iter().find(|e| !e.agrees).unwrap_or_else(|| panic!("{best:?}"));
            assert!(doubt.detail.contains("s1e2"), "{doubt:?}");
            assert!(best.confidence < agreed.confidence, "{best:?} against {agreed:?}");
        })
        .await;
}

#[tokio::test]
async fn a_season_less_number_is_placed_by_the_files_own_title() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("identify-own-title");
            let file = tmp.path().join("Some Show Ep 2.mp4");
            std::fs::write(&file, palantarr_probe::testing::mp4_titled("Some Show: Long Night")).unwrap();
            // By its number alone, s1e2; its own title is s2e2's.
            let best = identified_in_library("Some Show Ep 2.mp4", Some(&file)).await;
            assert_eq!(best.parts, ["s2e2"], "{best:?}");
            assert!(best.evidence.iter().all(|e| e.agrees), "{best:?}");
        })
        .await;
}

#[tokio::test]
async fn identify_says_when_a_series_file_reads_as_no_episode() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Tv::default();
            let facts = palantarr_sdk::IdentifyItem {
                key: "1".into(),
                name: "Heat.1995.1080p.BluRay.mkv".into(),
                media_type: Some("series".into()),
                ..Default::default()
            };
            let best = identified(&plugin, &facts).await.candidates.remove(0);
            assert!(best.evidence.iter().any(|e| !e.agrees), "{best:?}");
            assert!(best.confidence < 40, "{best:?}");
        })
        .await;
}

#[tokio::test]
async fn identify_reads_the_series_sidecar_not_the_episodes() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Tv::default();
            let tmp = TempDir::new("identify-tvshow-nfo");
            let season = tmp.path().join("Andor").join("Season 01");
            std::fs::create_dir_all(&season).unwrap();
            std::fs::write(
                tmp.path().join("Andor/tvshow.nfo"),
                r#"<tvshow><title>Andor</title><uniqueid type="tvdb">393189</uniqueid></tvshow>"#,
            )
            .unwrap();
            let file = season.join("Andor - S01E02.mkv");
            std::fs::write(&file, b"video").unwrap();
            // The episode's own sidecar names the episode: not read.
            std::fs::write(season.join("Andor - S01E02.nfo"), r#"<uniqueid type="tvdb">8888</uniqueid>"#).unwrap();
            let facts = palantarr_sdk::IdentifyItem {
                key: "1".into(),
                name: "Andor - S01E02.mkv".into(),
                path: Some(file.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let best = identified(&plugin, &facts).await.candidates.remove(0);
            assert_eq!(best.external_ids.get("tvdb").map(String::as_str), Some("393189"), "{best:?}");
            assert_eq!(best.parts, ["s1e2"]);
        })
        .await;
}

#[tokio::test]
async fn a_scan_identifies_a_new_series_and_leaves_known_ones_be() {
    let server = FakeServer::start().await;
    let calls = Arc::new(Mutex::new(0usize));
    let counted = calls.clone();
    server.answer_broker(move |asked| {
        if asked.capability == palantarr_sdk::service::FILE_TAGS {
            return Ok(palantarr_sdk::BrokerResponse::default());
        }
        *counted.lock().unwrap() += 1;
        let payload = match asked.capability.as_str() {
            "catalogue.lookup" if asked.payload["external_ids"]["tvdb"] == "393189" => json!({ "item": {
                "id": "393189", "media_type": "series", "title": "Andor", "year": 2022,
                "external_ids": { "tvdb": "393189", "tmdb": "83867" } } }),
            _ => json!({}),
        };
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![palantarr_sdk::BrokerAnswer { plugin: "catalogue".into(), payload }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("tv-scan-identify");
            let lib = tmp.path().join("library");
            let season = lib.join("Andor (2022)").join("Season 01");
            std::fs::create_dir_all(&season).unwrap();
            std::fs::write(season.join("Andor - S01E01.mkv"), b"x").unwrap();
            std::fs::write(
                lib.join("Andor (2022)/tvshow.nfo"),
                r#"<tvshow><title>Andor</title><uniqueid type="tvdb">393189</uniqueid></tvshow>"#,
            )
            .unwrap();
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let series = plugin.series.list().await.unwrap();
            assert_eq!(series.len(), 1);
            assert_eq!(series[0].about.external_ids.get("tvdb").map(String::as_str), Some("393189"), "{series:?}");
            assert_eq!(series[0].about.external_ids.get("tmdb").map(String::as_str), Some("83867"), "the catalogue's");

            let before = *calls.lock().unwrap();
            let written = palantarr_manager::testing::versions::<SeriesRecord>().await;
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(*calls.lock().unwrap(), before, "a series it has isn't asked about again");
            assert_eq!(
                palantarr_manager::testing::versions::<SeriesRecord>().await,
                written,
                "nor written again, as it was"
            );
        })
        .await;
}

/// A server recording what `identify.hints` is asked, answering nothing.
async fn recording_hints() -> (FakeServer, Arc<Mutex<Vec<Value>>>) {
    let server = FakeServer::start().await;
    let hinted = Arc::new(Mutex::new(Vec::new()));
    let seen = hinted.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        if req.capability == "identify.hints" {
            seen.lock().unwrap().push(req.payload.clone());
        }
        Ok(palantarr_sdk::BrokerResponse { answers: vec![], failures: vec![] })
    });
    (server, hinted)
}

#[tokio::test]
async fn a_scan_asks_outside_services_about_its_new_series_once() {
    let (server, hinted) = recording_hints().await;
    server
        .within(async {
            let tmp = TempDir::new("tv-scan-hints");
            let lib = tmp.path().join("library");
            for (dir, file) in [("Andor (2022)", "Andor - S01E01.mkv"), ("Severance (2022)", "Severance - S01E01.mkv")]
            {
                std::fs::create_dir_all(lib.join(dir)).unwrap();
                std::fs::write(lib.join(dir).join(file), b"x").unwrap();
            }
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(plugin.series.list().await.unwrap().len(), 2);
            let hinted = hinted.lock().unwrap().clone();
            assert_eq!(hinted.len(), 1, "{hinted:?}");
            assert_eq!(hinted[0]["items"].as_array().unwrap().len(), 2, "{hinted:?}");
        })
        .await;
}

#[tokio::test]
async fn a_season_pack_is_weighed_as_one_identify_call() {
    let (server, hinted) = recording_hints().await;
    server
        .within(async {
            let tmp = TempDir::new("tv-import-hints");
            let (lib, pack) = (tmp.path().join("library"), tmp.path().join("downloads/Severance.S01.1080p-GRP"));
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&pack).unwrap();
            std::fs::write(pack.join("Severance.S01E01.1080p.mkv"), b"ep1").unwrap();
            std::fs::write(pack.join("Severance.S01E02.1080p.mkv"), b"ep2").unwrap();
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            let series = SeriesRecord {
                id: "371980".into(),
                about: Described { title: "Severance".into(), ..Default::default() },
                monitored: true,
                ..Default::default()
            };
            plugin.series.put(&series).await.unwrap();
            let imported = plugin.import_download_with(&cfg, &pack, Some("371980")).await.unwrap();
            assert_eq!(imported.imported_files, 2);
            let hinted = hinted.lock().unwrap().clone();
            assert_eq!(hinted.len(), 1, "{hinted:?}");
            assert_eq!(hinted[0]["items"].as_array().unwrap().len(), 2, "{hinted:?}");
        })
        .await;
}

#[tokio::test]
async fn a_requested_series_the_catalogue_couldnt_be_asked_about_says_why_in_history() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| match palantarr_manager::testing::quality(req) {
        Some(q) => Ok(q),
        None => Err("not granted catalogue.lookup".into()),
    });
    server
        .within(async {
            let plugin = Tv::default();
            plugin.request_series(&ItemRef::new("series", "371980")).await.unwrap();
            let history = plugin.list_history().await.unwrap();
            let said = |h: &palantarr_sdk::HistoryEntry| {
                let d = h.details.as_deref().unwrap_or_default();
                h.title == "371980"
                    && d.contains("Couldn't look up 371980")
                    && d.contains("not granted catalogue.lookup")
            };
            assert!(history.iter().any(said), "{history:?}");
        })
        .await;
}

#[tokio::test]
async fn a_requested_series_keeps_its_cast_authors_and_studios_from_the_catalogue() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| {
        let found = req.capability == "catalogue.lookup" && req.payload["id"] == "31";
        let payload = match found {
            true => json!({ "item": { "id": "31", "media_type": "series", "title": "Harbour Watch",
                                      "external_ids": { "tmdb": "31" },
                                      "fields": { "cast": ["Eli Park", "Dee Holt"], "author": ["Fay Moss"],
                                                  "studio": ["Channel Nine"], "seasons": 2 } } }),
            false => json!({ "items": [] }),
        };
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![palantarr_sdk::BrokerAnswer { plugin: "c".into(), payload }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let plugin = Tv::default();
            plugin.request(ItemRef::new("series", "31")).await.expect("request");
            let series = palantarr_manager::Title::to_item(&plugin.series.list().await.unwrap()[0]);
            let tags: Vec<_> = ["cast", "author", "studio"].iter().map(|p| series.fields.get(*p).cloned()).collect();
            assert_eq!(
                tags,
                [Some(json!(["Eli Park", "Dee Holt"])), Some(json!(["Fay Moss"])), Some(json!(["Channel Nine"]))]
            );
            let manifest = Tv::manifest_for();
            let fields = &manifest.media_types.iter().find(|t| t.id == "series").unwrap().fields;
            assert!(["cast", "author", "studio"].iter().all(|p| fields.iter().any(|f| f.id == *p)), "declared");
        })
        .await;
}

#[tokio::test]
async fn a_series_asked_for_by_one_episode_monitors_only_that_one() {
    let server = FakeServer::start().await;
    let episode = |n: u32| json!({ "id": format!("s1e{n}"), "label": format!("Episode {n}"), "number": n });
    server.answer_broker(move |req| {
        let payload = match req.capability.as_str() {
            "catalogue.lookup" => json!({ "item": { "id": "31", "media_type": "series", "title": "Harbour Watch",
                "external_ids": { "tmdb": "31" },
                "parts": [
                    { "id": "s1", "label": "Season 1", "number": 1, "parts": [episode(1), episode(2), episode(3)] },
                    { "id": "s2", "label": "Season 2", "number": 2, "parts": [{ "id": "s2e1", "label": "Next", "number": 1 }] },
                ] } }),
            _ => json!({ "items": [] }),
        };
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![palantarr_sdk::BrokerAnswer { plugin: "c".into(), payload }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let plugin = Tv::default();
            let asked = ItemRef { parts: vec!["s1e1".into()], ..ItemRef::new("series", "31") };
            plugin.request(asked).await.expect("request");
            let series = plugin.series.list().await.unwrap().remove(0);
            let monitored: Vec<_> = series
                .seasons
                .iter()
                .flat_map(|s| &s.episodes)
                .filter(|e| e.monitored)
                .map(|e| (e.season_number, e.episode_number))
                .collect();
            assert_eq!(monitored, [(1, 1)], "{series:#?}");
            assert_eq!(series.missing_episodes(), 1, "the one episode is all it wants");
        })
        .await;
}

#[tokio::test]
async fn a_series_scanned_then_requested_by_the_catalogues_id_is_one_series() {
    let server = FakeServer::start().await;
    // The catalogue's own id for the series is 1396, as a search result names it.
    server.answer_broker(|req| {
        let payload = if req.capability == "catalogue.lookup" && req.payload["id"] == "1396" {
            json!({ "item": { "id": "1396", "media_type": "series", "title": "Night Shift", "year": 2008,
                              "external_ids": { "tvdb": "81189", "tmdb": "1396" } } })
        } else {
            json!({ "items": [] })
        };
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![palantarr_sdk::BrokerAnswer { plugin: "c".into(), payload }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("scan-then-request");
            let lib = tmp.path().join("library");
            let dir = lib.join("Night Shift (2008) {tvdb-81189}").join("Season 01");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Night.Shift.S01E01.1080p.WEB-DL.mkv"), b"ep1-video-bytes").unwrap();
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            plugin.scan_library_with(&cfg).await.expect("scan");

            let asked = ItemRef::new("series", "1396");
            plugin.request(asked.clone()).await.expect("request");
            let kept = plugin.series.list().await.unwrap();
            assert_eq!(kept.len(), 1, "{kept:#?}");

            let status = plugin.request_status(vec![asked.clone()]).await.unwrap();
            assert_eq!(status[0].status, RequestStatus::Available, "{status:?}");
            let removed = plugin.remove_series_with(&cfg, &asked.item_id, None, false).await.expect("removed");
            assert_eq!(removed.title, "Night Shift");
        })
        .await;
}

#[tokio::test]
async fn a_person_sees_a_seasons_releases_judged_and_grabs_the_one_they_pick() {
    let release = |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}.nzb"), "protocol": "nzb", "size_bytes": 1 });
    let found = json!({ "results": [
        release("Other.Show.S01E01.1080p.WEB-DL.H264-GRP"),
        release("Some.Show.S01E01.720p.HDTV.x264-GRP"),
        release("Some.Show.S02E01.1080p.WEB-DL.H264-GRP"),
        release("Some.Show.S01.1080p.WEB-DL.H264-GRP"),
        release("Some.Show.S01E02.1080p.WEB-DL.H264-GRP"),
    ] });
    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(Vec::<Value>::new()));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        kept.lock().unwrap().push(json!({ "capability": req.capability, "payload": req.payload }));
        let payload = match req.capability.as_str() {
            "indexer.search" => found.clone(),
            _ => json!({ "id": "1" }),
        };
        Ok(serde_json::from_value(json!({ "answers": [{ "plugin": "p", "payload": payload }] })).unwrap())
    });
    let host = server.host();
    server
        .within(async {
            let plugin = Tv::default();
            let mut series = SeriesRecord {
                id: "s".into(),
                about: Described { title: "Some Show".into(), ..Default::default() },
                status: "continuing".into(),
                monitored: true,
                quality_profile: "hd-1080p".into(),
                seasons: vec![SeasonRecord { season_number: 1, monitored: true, episodes: vec![], art: None }],
                updated_at: "2026-12-01T00:00:00Z".into(),
                ..Default::default()
            };
            plugin.series.put(&series).await.unwrap();
            plugin.series.block(&mut series, "Some.Show.S01E02.1080p.WEB-DL.H264-GRP", "wrong language").await.unwrap();

            let found = plugin.releases_on(&host, "s", 1, None).await.unwrap();
            let judged: Vec<_> =
                found.releases.iter().map(|j| (j.candidate.title.as_str(), j.rejected.as_deref())).collect();
            assert_eq!(
                judged,
                [
                    ("Some.Show.S01.1080p.WEB-DL.H264-GRP", None),
                    ("Some.Show.S01E01.720p.HDTV.x264-GRP", None),
                    ("Other.Show.S01E01.1080p.WEB-DL.H264-GRP", Some("not Some Show S01")),
                    ("Some.Show.S02E01.1080p.WEB-DL.H264-GRP", Some("not Some Show S01")),
                    ("Some.Show.S01E02.1080p.WEB-DL.H264-GRP", Some("blocklisted")),
                ]
            );
            let one = plugin.releases_on(&host, "s", 1, Some(1)).await.unwrap();
            let taken: Vec<_> =
                one.releases.iter().filter(|j| j.rejected.is_none()).map(|j| j.candidate.title.as_str()).collect();
            assert_eq!(taken, ["Some.Show.S01.1080p.WEB-DL.H264-GRP", "Some.Show.S01E01.720p.HDTV.x264-GRP"]);
            let queries: Vec<_> = asked.lock().unwrap().iter().map(|a| a["payload"]["query"].clone()).collect();
            assert_eq!(queries, [json!("Some Show S01"), json!("Some Show S01E01")]);

            // A person may take one the profile wouldn't.
            let picked: Release = found.releases[3].candidate.clone();
            assert!(plugin.grab_on(&host, "s", picked.clone()).await.unwrap());
            let series = plugin.series.get("s").await.unwrap().unwrap();
            assert!(series.downloading);
            assert_eq!(series.grabs.grabbed, [picked.title.as_str()]);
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
            assert_eq!(grabbed[0].title, "Some Show");
        })
        .await;
}

#[tokio::test]
async fn a_series_whose_name_holds_anothers_or_whose_ids_disagree_is_its_own() {
    FakeServer::serving(async {
        let tmp = TempDir::new("namesake");
        let lib = tmp.path().join("library");
        let episode = |folder: &str, file: &str| {
            let dir = lib.join(folder).join("Season 01");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(file), b"video").unwrap();
        };
        episode("Heroes {tvdb-79501}", "Heroes.S01E01.Genesis.1080p.mkv");
        // A name holding the other's, and a namesake whose ids disagree.
        episode("Heroes Reborn", "Heroes.Reborn.S01E01.Brave.New.World.1080p.mkv");
        episode("Heroes (2030) {tvdb-999001}", "Heroes.2030.S01E01.Pilot.1080p.mkv");
        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        plugin.scan_library_with(&cfg).await.unwrap();
        let mut kept: Vec<(String, String)> =
            plugin.series.list().await.unwrap().into_iter().map(|s| (s.about.title, s.id)).collect();
        kept.sort();
        assert_eq!(kept.len(), 3, "{kept:?}");
        assert_eq!(kept.iter().filter(|(t, _)| t == "Heroes").count(), 2, "{kept:?}");
        assert!(kept.iter().any(|(t, _)| t == "Heroes Reborn"), "{kept:?}");
    })
    .await;
}

#[test]
fn a_scan_job_says_what_the_scan_did_and_fails_with_what_failed() {
    use palantarr_plugin_palantarr_tv::ScanSummary;
    let done = ScanSummary { scanned_files: 3, matched: 4, imported_downloads: 1, total: 2, ..Default::default() };
    let job = done.outcome(&Tv::SCANNING);
    assert!(job.ok, "{job:?}");
    assert_eq!(job.message, "Scanned 3 file(s), 4 episode match(es), 1 import(s); 2 total series.");
    let failed = ScanSummary { failures: vec!["x: permission denied".into()], ..done.clone() }.outcome(&Tv::SCANNING);
    assert!(!failed.ok && failed.message.ends_with("1 failed: x: permission denied."), "{failed:?}");
    // A download passed over is said, and fails nothing.
    let skipped = ScanSummary { skipped: vec!["y: no tracked series matches download \"Y\"".into()], ..done }
        .outcome(&Tv::SCANNING);
    assert!(skipped.ok, "{skipped:?}");
    assert!(skipped.message.ends_with("1 skipped: y: no tracked series matches download \"Y\"."), "{skipped:?}");
}

#[tokio::test]
async fn a_scan_says_which_downloads_it_skipped_and_why() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-skipped");
        let dl = tmp.path().join("downloads");
        std::fs::create_dir_all(dl.join("Leftovers")).unwrap();
        std::fs::write(dl.join("Leftovers").join("readme.txt"), b"text").unwrap();
        std::fs::write(dl.join("Some.Other.Show.S01E01.1080p.mkv"), b"video").unwrap();
        let cfg = TvConfig {
            library_root: tmp.path().join("library").to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let andor = SeriesRecord {
            id: "393199".into(),
            about: Described { title: "Andor".into(), ..Default::default() },
            monitored: true,
            ..Default::default()
        };
        plugin.series.put(&andor).await.unwrap();
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.imported_downloads, 0, "{summary:?}");
        assert!(summary.failures.is_empty(), "{summary:?}");
        let [nothing, other] = summary.skipped.as_slice() else { panic!("{summary:?}") };
        assert!(nothing.contains("Leftovers") && nothing.ends_with("no video files found"), "{nothing}");
        assert!(
            other.contains("Some.Other.Show.S01E01")
                && other.ends_with("no tracked series matches download \"Some Other Show\""),
            "{other}"
        );
        let said = serde_json::to_value(&summary).unwrap();
        assert_eq!(said["skipped"].as_array().map(Vec::len), Some(2), "{said}");
        assert!(summary.outcome(&Tv::SCANNING).ok);
    })
    .await;
}

#[tokio::test]
async fn a_scan_reports_a_download_it_cant_place_and_passes_over_those_not_its_own() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-broken-template");
        let dl = tmp.path().join("downloads");
        let ours = dl.join("Andor.S01E01.Kassa.1080p.WEB-DL.mkv");
        std::fs::create_dir_all(&dl).unwrap();
        std::fs::write(&ours, b"video").unwrap();
        std::fs::write(dl.join("Some.Other.Show.S01E01.1080p.mkv"), b"video").unwrap();
        let cfg = TvConfig {
            library_root: tmp.path().join("library").to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            // Out of the library: refused.
            rename_template: "../{series}/{episode}.{ext}".into(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let andor = SeriesRecord {
            id: "393199".into(),
            about: Described { title: "Andor".into(), ..Default::default() },
            monitored: true,
            ..Default::default()
        };
        plugin.series.put(&andor).await.unwrap();
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.failures.len(), 1, "{summary:?}");
        assert!(summary.failures[0].contains("Andor.S01E01"), "{summary:?}");
        assert!(!summary.outcome(&Tv::SCANNING).ok);
    })
    .await;
}

#[tokio::test]
async fn searching_for_missing_episodes_fails_with_the_searches_that_did() {
    use palantarr_manager::{Collection, indexers::Standing, retry::Retry};
    let server = FakeServer::start().await;
    server.answer_broker(|asked| match palantarr_manager::testing::quality(asked) {
        Some(q) => Ok(q),
        None => Ok(palantarr_sdk::BrokerResponse {
            answers: vec![],
            failures: vec![palantarr_sdk::Failure::new("idx-a", "timed out")],
        }),
    });
    server
        .within(async {
            let plugin = Tv::default();
            let series = SeriesRecord {
                id: "s".into(),
                about: Described { title: "Some Show".into(), ..Default::default() },
                monitored: true,
                seasons: vec![SeasonRecord { season_number: 1, monitored: true, episodes: vec![], art: None }],
                ..Default::default()
            };
            plugin.series.put(&series).await.unwrap();
            let job = plugin.run_job("search-missing").await.unwrap();
            assert!(!job.ok, "{job:?}");
            assert!(job.message.contains("Some Show") && job.message.contains("idx-a: timed out"), "{job:?}");

            // Searched again when idx-a is asked again, not before.
            let (retries, standings) = (Collection::<Retry>::default(), Collection::<Standing>::default());
            let kept = retries.get("s").await.unwrap().unwrap();
            assert_eq!((kept.tries, kept.at), (1, standings.get("idx-a").await.unwrap().unwrap().held_until));
            let early = plugin.run_job("search-retry").await.unwrap();
            assert!(early.ok && early.message.starts_with("Searched 0 monitored season(s)"), "{early:?}");
            let past = Some(chrono::Utc::now() - chrono::Duration::seconds(1));
            let idx = standings.get("idx-a").await.unwrap().unwrap();
            standings.put(&Standing { held_until: past, ..idx }).await.unwrap();
            retries.put(&Retry { at: past, ..kept }).await.unwrap();
            let again = plugin.run_job("search-retry").await.unwrap();
            assert!(again.message.starts_with("Searched 1 monitored season(s)"), "{again:?}");
            assert_eq!(retries.get("s").await.unwrap().unwrap().tries, 2, "failed again: tried again later");
        })
        .await;
}

#[tokio::test]
async fn an_episode_that_reads_as_another_series_waits_for_a_person_until_they_pick() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("tv-held");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            std::fs::create_dir_all(&dl).unwrap();
            let file = dl.join("Severance.S01E01.1080p.WEB-DL.mkv");
            std::fs::write(&file, b"ep1").unwrap();
            let cfg = TvConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..TvConfig::default()
            };
            let plugin = Tv::default();
            let episode = EpisodeRecord { season_number: 1, episode_number: 1, monitored: true, ..Default::default() };
            plugin
                .series
                .put(&SeriesRecord {
                    id: "andor".into(),
                    about: Described { title: "Andor".into(), ..Default::default() },
                    monitored: true,
                    seasons: vec![SeasonRecord {
                        season_number: 1,
                        monitored: true,
                        episodes: vec![episode],
                        art: None,
                    }],
                    ..Default::default()
                })
                .await
                .unwrap();
            let d = Download {
                id: "1".into(),
                title: "Severance.S01E01.1080p.WEB-DL".into(),
                status: "completed".into(),
                media_type: Some("series".into()),
                item_id: Some("andor".into()),
                path: Some(file.to_string_lossy().into_owned()),
                ..Default::default()
            };

            // Fetched for Andor, it reads as Severance: held, not imported.
            let res = plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
            assert_eq!((res.imported_files, res.held), (0, 1));
            assert!(file.exists());
            assert_eq!(plugin.series.get("andor").await.unwrap().unwrap().missing_episodes(), 1);
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!(review.importer, "palantarr-tv");
            assert!(review.asks.contains("reads as Severance"), "{review:?}");
            let andor = review.candidates.into_iter().find(|c| c.title == "Andor").expect("the series asked for");
            assert_eq!(andor.parts, ["s1e1"]);

            // A person's pick is imported as it.
            let picked = Download { identified: Some(andor), item_id: None, ..d };
            let res = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!((res.series_id.as_str(), res.imported_files), ("andor", 1));
            assert_eq!(plugin.series.get("andor").await.unwrap().unwrap().missing_episodes(), 0);
        })
        .await;
}

#[tokio::test]
async fn an_episode_that_reads_as_another_series_with_nobody_to_ask_is_imported_saying_so() {
    FakeServer::serving(async {
        let tmp = TempDir::new("tv-disagrees");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        std::fs::create_dir_all(&dl).unwrap();
        let file = dl.join("Severance.S01E01.1080p.WEB-DL.mkv");
        std::fs::write(&file, b"ep1").unwrap();
        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let episode = EpisodeRecord { season_number: 1, episode_number: 1, monitored: true, ..Default::default() };
        let season = SeasonRecord { season_number: 1, monitored: true, episodes: vec![episode], art: None };
        let andor = SeriesRecord {
            id: "andor".into(),
            about: Described { title: "Andor".into(), ..Default::default() },
            monitored: true,
            seasons: vec![season],
            ..Default::default()
        };
        plugin.series.put(&andor).await.unwrap();
        let d = Download {
            id: "1".into(),
            title: "Severance.S01E01.1080p.WEB-DL".into(),
            status: "completed".into(),
            media_type: Some("series".into()),
            item_id: Some("andor".into()),
            path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        };

        let res = plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
        assert_eq!((res.imported_files, res.held), (1, 0));
        let history = plugin.list_history().await.unwrap();
        let imported = history.iter().find(|h| h.event_type == "imported").unwrap_or_else(|| panic!("{history:?}"));
        let reads_as = imported.disagrees.iter().find(|e| e.signal == "reads_as");
        assert!(reads_as.is_some_and(|e| !e.agrees && e.detail.contains("Severance")), "{imported:?}");
        assert!(imported.details.as_deref().unwrap_or_default().contains("reads as Severance"), "{imported:?}");
    })
    .await;
}

#[tokio::test]
async fn a_pack_is_matched_by_its_episodes_not_a_file_that_reads_as_none() {
    FakeServer::serving(async {
        let tmp = TempDir::new("pack-unplaced-first");
        let pack = tmp.path().join("downloads").join("Severance");
        std::fs::create_dir_all(&pack).unwrap();
        // Sorted first, and its name is no episode's: the series isn't
        // read from it.
        std::fs::write(pack.join("Severance - Behind the Scenes.mkv"), b"extra").unwrap();
        std::fs::write(pack.join("Severance.S01E02.1080p.mkv"), b"ep2").unwrap();
        let cfg = TvConfig {
            library_root: tmp.path().join("library").to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let severance = SeriesRecord {
            id: "371980".into(),
            about: Described { title: "Severance".into(), ..Default::default() },
            monitored: true,
            ..Default::default()
        };
        plugin.series.put(&severance).await.unwrap();
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.imported_downloads, 1, "{summary:?}");
        assert!(summary.failures.is_empty(), "{summary:?}");
    })
    .await;
}

#[tokio::test]
async fn a_new_series_folder_it_isnt_sure_of_waits_for_a_person_once_until_they_pick() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("tv-scan-held");
            let lib = tmp.path().join("library");
            // Its series named only two folders up: not sure.
            std::fs::create_dir_all(lib.join("Alpha/Season 1")).unwrap();
            let unsure = lib.join("Alpha/Season 1/S01E01.mkv");
            std::fs::write(&unsure, b"ep1").unwrap();
            let cfg = TvConfig { library_root: lib.to_string_lossy().into_owned(), ..TvConfig::default() };
            let plugin = Tv::default();

            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.held, summary.total), (1, 0), "{summary:?}");
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!((review.importer.as_str(), Path::new(&review.path)), ("palantarr-tv", unsure.as_path()));

            // Waiting, it isn't asked about again.
            let again = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((again.held, again.total), (1, 0), "{again:?}");
            assert!(reviewed.lock().unwrap().is_empty());

            // A person's pick, a series not kept yet, files it as an import
            // would, nothing lost.
            let picked = Download {
                id: "inbox-1".into(),
                title: "S01E01.mkv".into(),
                status: "completed".into(),
                media_type: Some("series".into()),
                path: Some(review.path.clone()),
                identified: review.candidates.into_iter().find(|c| c.title == "Alpha"),
                ..Default::default()
            };
            let res = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!((res.series_title.as_str(), res.imported_files), ("Alpha", 1), "{res:?}");
            let filed = lib.join(&res.destination_paths[0]);
            assert_eq!(std::fs::read(&filed).unwrap(), b"ep1");
            assert!(!unsure.exists() || unsure == filed, "no second copy left behind");

            let after = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((after.held, after.total), (0, 1), "{after:?}");
            assert!(reviewed.lock().unwrap().is_empty());
        })
        .await;
}

/// A fake server whose assistant places files as `placed` says (counting
/// the questions), and, with `reviewer`, whose Inbox holds what it's
/// handed; what it was handed, and how often the assistant was asked.
async fn placing(
    placed: Value,
    reviewer: bool,
) -> (FakeServer, palantarr_manager::testing::Reviewed, Arc<std::sync::atomic::AtomicUsize>) {
    let server = FakeServer::start().await;
    let reviewed = palantarr_manager::testing::Reviewed::default();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (seen, count) = (reviewed.clone(), asked.clone());
    server.answer_broker(move |req| {
        if req.capability == "llm" && req.payload["task"] == "rename" {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let answer = palantarr_sdk::LlmAnswer { json: Some(placed.clone()), ..Default::default() };
            let answers = vec![palantarr_sdk::BrokerAnswer { plugin: "llm".into(), payload: json!(answer) }];
            return Ok(palantarr_sdk::BrokerResponse { answers, failures: vec![] });
        }
        let reviewed = reviewer.then(|| palantarr_manager::testing::review(req, &seen)).flatten();
        Ok(palantarr_manager::testing::quality(req).or(reviewed).unwrap_or_default())
    });
    (server, reviewed, asked)
}

/// A pack of Severance, kept here, with two files the parser can't place,
/// and the assistant's say on them: one confidently.
fn unplaced_pack(tmp: &TempDir) -> (TvConfig, Download, Value) {
    let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
    let pack = dl.join("Severance");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("Severance - Half Loop.mkv"), b"ep3").unwrap();
    std::fs::write(pack.join("Severance - Behind the Scenes.mkv"), b"extra").unwrap();
    let cfg = TvConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: dl.to_string_lossy().into_owned(),
        own: TvSettings { rename_assist: true, ..TvSettings::default() },
        ..TvConfig::default()
    };
    let d = Download {
        id: "1".into(),
        title: "Severance".into(),
        status: "completed".into(),
        media_type: Some("series".into()),
        item_id: Some("severance".into()),
        path: Some(pack.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let placed = json!({ "files": [
        { "file": "Severance - Half Loop.mkv", "season": 1, "episodes": [3], "confidence": 0.93, "reason": "Half Loop is S01E03" },
        { "file": "Severance - Behind the Scenes.mkv", "season": 1, "episodes": [9], "confidence": 0.3 },
    ]});
    (cfg, d, placed)
}

async fn keep_severance(plugin: &Tv) {
    plugin
        .series
        .put(&SeriesRecord {
            id: "severance".into(),
            about: Described { title: "Severance".into(), year: Some(2022), ..Default::default() },
            monitored: true,
            ..Default::default()
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn a_file_the_assistant_places_waits_for_a_person_and_is_filed_where_they_pick() {
    let tmp = TempDir::new("tv-placed-review");
    let (cfg, d, placed) = unplaced_pack(&tmp);
    let (server, reviewed, asked) = placing(placed, true).await;
    server
        .within(async {
            let plugin = Tv::default();
            keep_severance(&plugin).await;
            let half = Path::new(d.path.as_deref().unwrap()).join("Severance - Half Loop.mkv");

            // The confident answer is handed to a person, with where it goes
            // and why; the unsure one isn't.
            let res = plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
            assert_eq!((res.imported_files, res.held), (0, 1), "{res:?}");
            let review = reviewed.lock().unwrap().remove(0);
            assert!(reviewed.lock().unwrap().is_empty());
            assert_eq!((review.importer.as_str(), Path::new(&review.path)), ("palantarr-tv", half.as_path()));
            assert!(review.asks.contains("S01E03"), "{review:?}");
            let c = review.candidates[0].clone();
            assert_eq!(
                (c.title.as_str(), c.year, c.parts.as_slice()),
                ("Severance", Some(2022), ["s1e3".to_owned()].as_slice())
            );
            assert_eq!(c.confidence, 93);
            assert!(c.evidence.iter().any(|e| e.detail == "Half Loop is S01E03" && e.agrees), "{c:?}");

            // Imported again, nothing is asked twice.
            let again = plugin.import_finished(&cfg, &d).await;
            assert!(again.is_err() || again.as_ref().unwrap().as_ref().unwrap().held == 0, "{again:?}");
            assert!(reviewed.lock().unwrap().is_empty());
            assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);

            // The person's pick files it there.
            let picked = Download {
                path: Some(half.to_string_lossy().into_owned()),
                identified: Some(c),
                item_id: None,
                ..d.clone()
            };
            let res = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!(res.imported_episodes, ["S01E03"], "{res:?}");
            let filed = Path::new(&cfg.library_root).join(&res.destination_paths[0]);
            assert_eq!(std::fs::read(&filed).unwrap(), b"ep3");

            // And later imports place it the same way, asking no one.
            let later = plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
            assert_eq!((later.imported_episodes.as_slice(), later.held), (["S01E03".to_owned()].as_slice(), 0));
            assert!(reviewed.lock().unwrap().is_empty());
            assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        })
        .await;
}

#[tokio::test]
async fn with_nobody_to_review_a_file_the_assistant_places_stays_where_it_is() {
    let tmp = TempDir::new("tv-placed-no-review");
    let (cfg, d, placed) = unplaced_pack(&tmp);
    let (server, _, asked) = placing(placed, false).await;
    server
        .within(async {
            let plugin = Tv::default();
            keep_severance(&plugin).await;
            let first = plugin.import_finished(&cfg, &d).await;
            assert!(first.is_err(), "nothing imported: {first:?}");
            assert!(!Path::new(&cfg.library_root).exists(), "nothing filed");
            let again = plugin.import_finished(&cfg, &d).await;
            assert!(again.is_err(), "{again:?}");
            assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "asked once");
        })
        .await;
}

#[tokio::test]
async fn a_packs_file_nobody_places_is_said_and_keeps_the_download() {
    use palantarr_manager::Imported as _;
    FakeServer::serving(async {
        let tmp = TempDir::new("tv-left");
        let (mut cfg, d, _) = unplaced_pack(&tmp);
        cfg.own.rename_assist = false;
        let pack = PathBuf::from(d.path.as_deref().unwrap());
        std::fs::write(pack.join("Severance.S01E02.1080p.mkv"), b"ep2").unwrap();
        let plugin = Tv::default();
        keep_severance(&plugin).await;
        let done = plugin.import_finished(&cfg, &d).await.unwrap().unwrap();
        assert_eq!(done.imported_episodes, ["S01E02"]);
        assert!(!done.whole(), "taken off its client, those left would go with it");
        let history = plugin.list_history().await.unwrap();
        let left = |h: &palantarr_sdk::HistoryEntry| {
            let said = h.details.as_deref().unwrap_or_default();
            h.title == "Severance" && said.contains("Severance - Half Loop.mkv") && said.contains("Behind the Scenes")
        };
        assert!(history.iter().any(left), "{history:?}");
    })
    .await;
}

#[tokio::test]
async fn a_pack_imported_whole_leaves_nothing_to_say() {
    FakeServer::serving(async {
        let tmp = TempDir::new("tv-whole");
        let (cfg, d, _) = unplaced_pack(&tmp);
        let pack = PathBuf::from(d.path.as_deref().unwrap());
        std::fs::remove_dir_all(&pack).unwrap();
        std::fs::create_dir_all(&pack).unwrap();
        for (episode, bytes) in [("S01E01", "one"), ("S01E02", "two, the larger")] {
            std::fs::write(pack.join(format!("Severance.{episode}.1080p.mkv")), bytes).unwrap();
        }
        let plugin = Tv::default();
        keep_severance(&plugin).await;
        let (_, whole) = plugin.import_telling(&cfg, &d).await.unwrap().unwrap();
        let history = plugin.list_history().await.unwrap();
        assert!(whole && !history.iter().any(|h| h.event_type == "failed"), "{history:?}");
    })
    .await;
}

/// A monitored series `s`, "Some Show", wanting its first season.
fn some_show() -> SeriesRecord {
    SeriesRecord {
        id: "s".into(),
        about: Described { title: "Some Show".into(), ..Default::default() },
        status: "continuing".into(),
        monitored: true,
        quality_profile: "hd-1080p".into(),
        seasons: vec![SeasonRecord { season_number: 1, monitored: true, episodes: vec![], art: None }],
        updated_at: "2026-12-01T00:00:00Z".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn the_app_lists_scans_and_searches_and_only_for_those_who_manage_plugins() {
    use palantarr_sdk::http::Method::{Get, Post};
    let server = FakeServer::start().await;
    server.answer_broker(|asked| match palantarr_manager::testing::quality(asked) {
        Some(q) => Ok(q),
        None => Ok(palantarr_sdk::BrokerResponse::default()),
    });
    server.within(async { Tv::default().series.put(&some_show()).await.unwrap() }).await;
    let tv = server.serve(Tv::default()).await;
    let admin = Some("manage_plugins");

    let r = tv.call(Get, "/v1/app/series", Some("browse"), None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let listed: Value = r.json().unwrap();
    assert_eq!(listed["series"][0]["id"], "s");

    for (path, body) in [("scan", None), ("search", Some(json!({ "item_id": "s" })))] {
        let r = tv.call(Post, &format!("/v1/app/{path}"), Some("browse"), body.as_ref()).await;
        assert_eq!(r.status(), 403, "{path}: {}", r.text());
    }

    let r = tv.call(Post, "/v1/app/scan", admin, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json::<Value>().unwrap()["total"], 1);

    for body in [None, Some(json!({ "item_id": "  " }))] {
        let r = tv.call(Post, "/v1/app/search", admin, body.as_ref()).await;
        assert_eq!(r.status(), 422, "{body:?}");
        assert!(r.text().contains("item_id is required"), "{}", r.text());
    }
    // `id` names it too; a season and a dry run are passed on.
    let r = tv.call(Post, "/v1/app/search", admin, Some(&json!({ "id": "s", "season": 1, "dry_run": true }))).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let searched: Value = r.json().unwrap();
    assert_eq!((searched["series_id"].clone(), searched["searched_seasons"].clone()), (json!("s"), json!(1)));

    // Any other route is the managers' own, and past those, unsupported.
    let r = tv.call(Post, "/v1/app/nothing", admin, None).await;
    assert_eq!(r.status(), 501, "{}", r.text());
}

#[tokio::test]
async fn a_seasons_releases_are_asked_for_by_its_number_and_a_pick_is_grabbed() {
    use palantarr_sdk::http::Method::{Get, Post};
    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(Vec::<Value>::new()));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        kept.lock().unwrap().push(json!({ "capability": req.capability, "payload": req.payload }));
        Ok(palantarr_sdk::BrokerResponse::default())
    });
    server.within(async { Tv::default().series.put(&some_show()).await.unwrap() }).await;
    let tv = server.serve(Tv::default()).await;
    let admin = Some("manage_plugins");

    for (query, says) in [("id=s", "season is required"), ("id=s&season=one", "is not a number")] {
        let r = tv.call(Get, &format!("/v1/app/releases?{query}"), admin, None).await;
        assert_eq!(r.status(), 422, "{query}");
        assert!(r.text().contains(says), "{query}: {}", r.text());
    }
    let r = tv.call(Get, "/v1/app/releases?id=s&season=1&episode=2", admin, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let searched: Vec<_> = asked.lock().unwrap().iter().map(|a| a["payload"]["query"].clone()).collect();
    assert_eq!(searched, [json!("Some Show S01E02")]);

    let pick = json!({ "id": "s", "release": { "title": "Some.Show.S01.1080p.WEB-DL.H264-GRP",
        "download_url": "https://idx/s01.nzb", "protocol": "nzb", "size_bytes": 1 } });
    let r = tv.call(Post, "/v1/app/grab", admin, Some(&pick)).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    // No download client answered: not grabbed.
    assert_eq!(r.json::<Value>().unwrap(), json!({ "grabbed": false }));
}

#[tokio::test]
async fn removing_a_season_or_an_episode_keeps_the_rest_of_the_series() {
    FakeServer::serving(async {
        let tmp = TempDir::new("tv-remove-part");
        let lib = tmp.path().join("library");
        let cfg = TvConfig {
            library_root: lib.to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..TvConfig::default()
        };
        let episode = |season: u32, number: u32| {
            let path = format!("Some Show/Season {season:02}/S{season:02}E{number:02}.mkv");
            std::fs::create_dir_all(lib.join(&path).parent().unwrap()).unwrap();
            std::fs::write(lib.join(&path), b"video").unwrap();
            EpisodeRecord {
                season_number: season,
                episode_number: number,
                monitored: true,
                has_file: true,
                file_path: Some(path),
                size_bytes: Some(5),
                ..Default::default()
            }
        };
        let season = |n: u32| SeasonRecord {
            season_number: n,
            monitored: true,
            episodes: vec![episode(n, 1), episode(n, 2)],
            art: None,
        };
        let plugin = Tv::default();
        plugin.series.put(&SeriesRecord { seasons: vec![season(1), season(2)], ..some_show() }).await.unwrap();

        // An episode: its file recycled, and it's no longer wanted.
        let gone = plugin.remove_series_with(&cfg, "s", Some("s1e2"), true).await.unwrap();
        assert_eq!((gone.part.as_deref(), gone.recycled.len()), (Some("s1e2"), 1));
        assert!(!lib.join("Some Show/Season 01/S01E02.mkv").exists());
        assert!(lib.join("Some Show/Season 01/S01E01.mkv").exists());
        let kept = plugin.series.get("s").await.unwrap().unwrap();
        let e2 = &kept.seasons[0].episodes[1];
        assert_eq!((e2.has_file, e2.file_path.as_deref(), e2.size_bytes, e2.monitored), (false, None, None, false));

        // A season, its files kept: the season is gone from the record, the files stay.
        let gone = plugin.remove_series_with(&cfg, "s", Some("s2"), false).await.unwrap();
        assert!(gone.recycled.is_empty());
        assert!(lib.join("Some Show/Season 02/S02E01.mkv").exists());
        let kept = plugin.series.get("s").await.unwrap().unwrap();
        assert_eq!(kept.seasons.iter().map(|s| s.season_number).collect::<Vec<_>>(), [1]);

        let missing = plugin.remove_series_with(&cfg, "nope", None, false).await;
        assert!(
            matches!(missing, Err(palantarr_sdk::runtime::PluginError::BadRequest(ref e)) if e.contains("not found")),
            "{missing:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn a_job_it_doesnt_schedule_is_unsupported_and_an_rss_sync_with_nothing_wanted_takes_nothing() {
    FakeServer::serving(async {
        let plugin = Tv::default();
        let other = plugin.run_job("wanted-search").await;
        assert!(matches!(other, Err(palantarr_sdk::runtime::PluginError::Unsupported)), "{other:?}");
        let synced = plugin.run_job("rss-sync").await.unwrap();
        assert_eq!((synced.ok, synced.message.as_str()), (true, "0 release(s) in the feed, grabbed 0."));
    })
    .await;
}

/// A series of two seasons (two episodes, and one), as its catalogue has it.
fn two_seasons() -> Value {
    let part = |id: &str, number: u32, parts: Value| json!({ "id": id, "label": id, "number": number, "parts": parts });
    json!({ "item": { "id": "1396", "media_type": "series", "title": "Night Shift", "year": 2008,
                      "external_ids": { "tvdb": "81189" }, "parts": [
        part("s01", 1, json!([part("s01e01", 1, json!([])), part("s01e02", 2, json!([]))])),
        part("s02", 2, json!([part("s02e01", 1, json!([]))])),
    ] } })
}

#[tokio::test]
async fn the_parts_to_ask_for_are_its_catalogues_and_those_kept() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        let payload = if asked.capability == "catalogue.lookup" { two_seasons() } else { json!({ "items": [] }) };
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![palantarr_sdk::BrokerAnswer { plugin: "c".into(), payload }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let offers = Tv::manifest_for().offers;
            assert!(offers.iter().any(|o| o.capability == "request.parts"), "{offers:#?}");
            let plugin = Tv::default();
            let asked = json!(ItemRef::new("series", "1396"));
            let ids = |answer: &Value| -> Vec<(String, bool)> {
                let seasons = answer["parts"].as_array().unwrap().iter();
                seasons
                    .flat_map(|s| std::iter::once(s).chain(s["parts"].as_array().into_iter().flatten()))
                    .map(|p| (p["id"].as_str().unwrap().to_owned(), p["available"].as_bool().unwrap()))
                    .collect()
            };
            let none = plugin.handle_capability("request.parts", asked.clone()).await.unwrap();
            let named = |have: &[&str]| -> Vec<(String, bool)> {
                ["s1", "s1e1", "s1e2", "s2", "s2e1"].map(|p| (p.to_owned(), have.contains(&p))).to_vec()
            };
            assert_eq!(ids(&none), named(&[]));
            assert!(plugin.series.list().await.unwrap().is_empty(), "asking what there is keeps nothing");

            // Season 2 held, asked for by itself: it's whole, and season 1 isn't.
            let parts = |parts: &[&str]| ItemRef {
                parts: parts.iter().map(|p| (*p).to_owned()).collect(),
                ..ItemRef::new("series", "1396")
            };
            plugin.request(parts(&["s2"])).await.unwrap();
            let mut kept = plugin.series.list().await.unwrap().remove(0);
            kept.seasons[1].episodes[0].has_file = true;
            plugin.series.put(&kept).await.unwrap();
            let held = plugin.handle_capability("request.parts", asked).await.unwrap();
            assert_eq!(ids(&held), named(&["s2", "s2e1"]));

            let standing = plugin
                .request_status(vec![parts(&["s2"]), parts(&["s1"]), parts(&["s2", "s1e1"]), parts(&[])])
                .await
                .unwrap();
            let standing: Vec<_> = standing.iter().map(|s| (s.status, s.progress)).collect();
            assert_eq!(
                standing,
                [
                    (RequestStatus::Available, Some(100.0)),
                    (RequestStatus::Approved, Some(0.0)),
                    (RequestStatus::PartiallyAvailable, Some(50.0)),
                    (RequestStatus::PartiallyAvailable, Some(33.0)),
                ]
            );
            let again = plugin.request(parts(&["s2e1"])).await.unwrap();
            assert_eq!(again.status, RequestStatus::Available, "held already: {again:?}");
        })
        .await;
}

#[tokio::test]
async fn parts_whose_catalogue_did_not_answer_say_so() {
    let server = FakeServer::start().await;
    server.answer_broker(|_| {
        Ok(palantarr_sdk::BrokerResponse {
            answers: vec![],
            failures: vec![palantarr_sdk::Failure::new("c", "it's down".to_owned())],
        })
    });
    server
        .within(async {
            let asked = json!(ItemRef::new("series", "1396"));
            let said = Tv::default().handle_capability("request.parts", asked).await.unwrap_err();
            assert!(said.to_string().contains("it's down"), "{said}");
        })
        .await;
}
