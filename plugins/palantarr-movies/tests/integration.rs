#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::{Described, GradedManager, Imports, Keeper, Manager, Scans, Title};
use std::{collections::BTreeMap, path::Path};

use chrono::NaiveDate;
use palantarr_manager::releases::verdicts_for as judge_releases;
use palantarr_manager::testing::{Wanted, broker_answering, hold_grab_corpus};
use palantarr_plugin_palantarr_movies::{MovieRecord, Movies, MoviesConfig};
use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, CalendarQuery, Download, FillContext, FillData, IndexerSearchResponse, ItemRef,
    LibraryQuery, Release, ReleaseScore, RequestStatus, events, runtime::Plugin,
};
use serde_json::json;

use palantarr_sdk::testing::TempDir;

/// What the quality plugin says of a release.
fn scored(accepted: bool, score: i32) -> ReleaseScore {
    ReleaseScore { accepted, score, quality: String::new(), reasons: vec!["said so".into()] }
}

/// The best release `movie` takes of `candidates`, scored as `scores`.
fn best(movie: &MovieRecord, candidates: &[Release], scores: &[ReleaseScore]) -> Option<Release> {
    judge_releases(movie, candidates, scores).into_iter().find(|j| j.rejected.is_none()).map(|j| j.candidate)
}

/// Each case: a wanted film and an indexer result of acceptable quality; is
/// it grabbed?
#[test]
fn grab_corpus_takes_only_the_wanted_film() {
    hold_grab_corpus(include_str!("grab_corpus.json"), |wanted: Wanted, release| {
        let movie = MovieRecord {
            id: "m".into(),
            about: Described {
                title: wanted.title,
                year: wanted.year,
                external_ids: wanted.external_ids,
                aliases: wanted.aliases.into_iter().map(palantarr_sdk::TitleAlias::new).collect(),
                ..Default::default()
            },
            status: "wanted".into(),
            monitored: true,
            ..Default::default()
        };
        let candidate = Release {
            magnet_url: Some("magnet:?xt=urn:btih:1".into()),
            seeders: Some(10),
            protocol: "torrent".into(),
            ..release
        };
        best(&movie, &[candidate], &[scored(true, 1)]).is_some()
    });
}

#[test]
fn a_release_from_an_indexer_is_grabbed_whether_its_source_is_a_file_or_a_magnet() {
    let movie = MovieRecord {
        id: "m".into(),
        about: Described { title: "Some Film".into(), year: Some(2001), ..Default::default() },
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    };
    // As the indexer plugins answer: a torrent by magnet, an nzb by its file.
    for (release, source) in [
        (
            json!({ "title": "Some.Film.2001.1080p.BluRay.x264", "protocol": "torrent", "seeders": 9,
                 "magnet_url": "magnet:?xt=urn:btih:1" }),
            "magnet:?xt=urn:btih:1",
        ),
        (
            json!({ "title": "Some.Film.2001.1080p.BluRay.x264", "protocol": "nzb",
                 "download_url": "https://idx.example/get/1.nzb" }),
            "https://idx.example/get/1.nzb",
        ),
    ] {
        let (releases, failures) = IndexerSearchResponse::merge(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "idx".into(), payload: json!({ "results": [release] }) }],
            failures: vec![],
        });
        assert!(failures.is_empty());
        let best = best(&movie, &releases, &[scored(true, 1)]).expect("grabbed");
        assert_eq!(best.source(), Some(source));
    }
}

#[test]
fn the_highest_score_the_quality_plugin_accepts_is_taken_unless_blocklisted() {
    let mut movie = MovieRecord {
        id: "tmdb-693134".into(),
        about: Described { title: "Dune Part Two".into(), year: Some(2024), ..Default::default() },
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    };
    let release = |title: &str| Release {
        title: title.into(),
        magnet_url: Some(format!("magnet:?xt=urn:btih:{title}")),
        seeders: Some(10),
        protocol: "torrent".into(),
        ..Default::default()
    };
    let candidates = [
        release("Dune.Part.Two.2024.720p.HDTV.x264"),
        release("Dune.Part.Two.2024.2160p.WEB-DL.x265"),
        release("Dune.Part.Two.2024.IMAX.2160p.BluRay.Remux.HEVC"),
    ];
    let scores = [scored(true, 900), scored(true, 500), scored(false, 999)];
    let judged = judge_releases(&movie, &candidates, &scores);
    assert_eq!(judged[0].candidate.title, candidates[0].title);
    assert_eq!(judged[2].rejected.as_deref(), Some("said so"), "refused, whatever its score");

    movie.grabs.blocklist.push(palantarr_manager::Blocked {
        release: candidates[0].title.clone(),
        reason: "bad".into(),
        at: String::new(),
        until: None,
        downloads: vec![],
    });
    assert_eq!(best(&movie, &candidates, &scores).map(|r| r.title), Some(candidates[1].title.clone()));
}

#[tokio::test]
async fn folder_scan_extracts_quality_and_external_ids() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("scan");
            let lib = tmp.path().join("library");
            let movie_dir = lib.join("Arrival (2016) {tmdb-329865}");
            std::fs::create_dir_all(&movie_dir).unwrap();
            std::fs::write(movie_dir.join("Arrival.2016.1080p.BluRay.x265.{imdb-tt2543164}.mkv"), b"fake-mkv-data")
                .unwrap();

            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };

            let plugin = Movies::default();
            let summary = plugin.scan_library_with(&cfg).await.expect("scan succeeds");
            assert_eq!(summary.scanned_files, 1);
            assert_eq!(summary.total, 1);

            let items = plugin.library(LibraryQuery::default()).await.unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].title, "Arrival");
            assert!(items[0].available);
            assert_eq!(items[0].external_ids.get("tmdb").map(String::as_str), Some("329865"));
            assert_eq!(items[0].external_ids.get("imdb").map(String::as_str), Some("tt2543164"));
            assert_eq!(items[0].fields.get("quality"), Some(&json!("Bluray 1080p")));
            assert_eq!(items[0].fields.get("resolution"), Some(&json!("1080p")));
        })
        .await;
}

#[tokio::test]
async fn a_scanned_files_headers_say_its_quality_over_its_name() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("scan-seen");
            let lib = tmp.path().join("library");
            let movie_dir = lib.join("Arrival (2016) {tmdb-329865}");
            std::fs::create_dir_all(&movie_dir).unwrap();
            // Named 720p, but its headers are 1920x1080 H.264.
            let fixture = palantarr_probe::testing::real("h264.ts");
            std::fs::copy(fixture, movie_dir.join("Arrival.2016.720p.HDTV.ts")).unwrap();

            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };

            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.expect("scan succeeds");
            let items = plugin.library(LibraryQuery::default()).await.unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].fields.get("resolution"), Some(&json!("1080p")));
        })
        .await;
}

#[tokio::test]
async fn a_download_that_matches_and_fails_to_import_is_reported_by_the_scan() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("scan-fails");
            let dl = tmp.path().join("downloads");
            std::fs::create_dir_all(&dl).unwrap();
            std::fs::write(dl.join("Arrival.2016.1080p.BluRay.x265-GRP.mkv"), b"fake-mkv-data").unwrap();
            // A file is where the film's folder goes: it can't be placed.
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::write(lib.join("Arrival (2016)"), b"").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let arrival = MovieRecord {
                id: "tmdb-329865".into(),
                about: Described { title: "Arrival".into(), year: Some(2016), ..Default::default() },
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.movies.put(&arrival).await.unwrap();
            let summary = plugin.scan_library_with(&cfg).await.expect("the scan itself runs");
            assert_eq!(summary.imported_downloads, 0);
            assert_eq!(summary.failures.len(), 1, "{summary:?}");
            assert!(summary.failures[0].contains("Arrival.2016"), "{summary:?}");
            let job = summary.outcome(&Movies::SCANNING);
            assert!(!job.ok && job.message.contains("1 failed") && job.message.contains("Arrival.2016"), "{job:?}");
        })
        .await;
}

#[tokio::test]
async fn a_download_no_wanted_film_matches_is_said_skipped() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("scan-skips");
            let dl = tmp.path().join("downloads");
            std::fs::create_dir_all(&dl).unwrap();
            std::fs::write(dl.join("Some.Other.Film.2003.720p.WEB.x264-GRP.mkv"), b"fake-mkv-data").unwrap();
            let cfg = MoviesConfig {
                library_root: tmp.path().join("library").to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let wanted = MovieRecord {
                id: "tmdb-329865".into(),
                about: Described { title: "Arrival".into(), year: Some(2016), ..Default::default() },
                status: "wanted".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.movies.put(&wanted).await.unwrap();
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(summary.skipped.len(), 1, "{summary:?}");
            assert!(summary.skipped[0].contains("Some.Other.Film") && summary.skipped[0].contains("no wanted movie"));
            let job = summary.outcome(&Movies::SCANNING);
            assert!(job.ok && job.message.contains("1 skipped"), "{job:?}");
        })
        .await;
}

#[tokio::test]
async fn request_import_and_recycle_full_lifecycle() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("lifecycle");
            let lib = tmp.path().join("library");
            let dl = tmp.path().join("downloads");
            let recycle = tmp.path().join("recycle");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();

            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                recycle_dir: recycle.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };

            // 1. Storage check passes when libraryRoot exists on same filesystem as downloadsRoot.
            let check = cfg.check().await;
            assert!(check.ok, "expected same-fs storage check to pass: {}", check.message);

            let plugin = Movies::default();

            // 2. Request a movie -> wanted & monitored, visible in queue.
            let outcome = plugin
                .request_movie(&ItemRef {
                    media_type: "movie".into(),
                    item_id: "tmdb-603".into(),
                    variant: Some("hd-1080p".into()),
                    parts: vec![],
                })
                .await
                .unwrap();
            assert_eq!(outcome.status, RequestStatus::Approved);
            let requested = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert_eq!(requested.about.external_ids.get("tmdb").map(String::as_str), Some("603"));
            // A bare number names no catalogue: it isn't taken for one.
            let bare = ItemRef { media_type: "movie".into(), item_id: "604".into(), ..Default::default() };
            plugin.request_movie(&bare).await.unwrap();
            assert!(plugin.movies.get("604").await.unwrap().unwrap().about.external_ids.is_empty());
            plugin.movies.delete("604").await.unwrap();

            let queue = plugin.handle_capability("queue", json!({})).await.unwrap();
            assert!(queue["items"][0].get("removable").is_none(), "no client knows a title's id: {queue}");
            assert_eq!(queue["items"].as_array().unwrap().len(), 1);

            // 3. Import completed download -> owned + renamed via template.
            let mut rec = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            rec.about.title = "The Matrix".into();
            rec.about.year = Some(1999);
            plugin.movies.put(&rec).await.unwrap();

            let dl_file = dl.join("The.Matrix.1999.1080p.BluRay.x265.mkv");
            std::fs::write(&dl_file, b"matrix-video-payload").unwrap();
            rec.grabs.grabbed("The.Matrix.1999.1080p.BluRay.x265");

            let imported = plugin.import_file_with(&cfg, &dl_file, rec).await.unwrap();
            assert_eq!(imported.status, "owned");
            assert_eq!(imported.quality.as_deref(), Some("Bluray 1080p"));
            let rel_path = imported.file_path.as_deref().expect("file_path set");
            assert!(lib.join(rel_path).is_file(), "imported file exists at {rel_path}");
            // A scan finds the same file, and remembers where it came from.
            plugin.scan_library_with(&cfg).await.unwrap();
            let scanned = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert_eq!(scanned.grabs.imported_name(), Some("The.Matrix.1999.1080p.BluRay.x265"));

            // 4. Fill widget, dataset, and history reflect the imported movie.
            let fill = plugin.fill("movies-summary", FillContext::default()).await.unwrap();
            match fill {
                FillData::Stat { value, link, .. } => {
                    assert_eq!(value, "1");
                    let library = "#view?reads=library&type=movie";
                    assert_eq!(link.as_deref(), Some(library), "the widget opens its type's library");
                }
                other => panic!("unexpected fill: {other:?}"),
            }
            let ds = plugin.dataset("movies").await.unwrap();
            assert_eq!(ds.rows.len(), 1);
            assert_eq!(ds.rows[0].get("quality"), Some(&json!("Bluray 1080p")));

            let history = plugin.handle_capability("history", json!({ "event_type": "imported" })).await.unwrap();
            assert_eq!(history["items"].as_array().unwrap().len(), 1);

            // 5. Remove with delete_files: true recycles file into recycleDir.
            let removed = plugin.remove_with(&cfg, "tmdb-603", true).await.unwrap();
            assert!(removed.deleted_files);
            assert!(!lib.join(rel_path).exists());
            assert!(Path::new(&removed.recycled[0]).is_file());
            assert!(plugin.movies.list().await.unwrap().is_empty());
        })
        .await;
}

#[tokio::test]
async fn calendar_returns_upcoming_monitored_wanted_movies() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            plugin
                .movies
                .put(&MovieRecord {
                    id: "tmdb-99999".into(),
                    about: Described {
                        title: "Project Hail Mary".into(),
                        year: Some(2026),
                        release_date: Some("2026-12-20".into()),
                        ..Default::default()
                    },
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
            assert_eq!(entries[0].title, "Project Hail Mary");
            assert!(entries[0].all_day);
        })
        .await;
}

/// What a films manager exports: one owned with its file, one wanted.
fn exported_films() -> serde_json::Value {
    json!({ "titles": [
        { "title": "Orbit Line", "year": 1999, "overview": "A hacker learns the truth.", "monitored": true,
          "external_ids": { "tmdb": "603", "imdb": "t0133093" }, "tags": ["favorites", "sci-fi"],
          "profile": "HD-1080p", "genres": ["Action"], "rating": 8.2,
          "file": { "path": "Orbit Line (1999)/Orbit Line (1999) BluRay-1080p.mkv", "size_bytes": 15000000000u64,
                    "quality": "Bluray-1080p", "resolution": "1080p" } },
        { "title": "Sand Planet", "year": 2021, "monitored": true, "external_ids": { "tmdb": "438631" },
          "profile": "Ultra-HD", "released": "2026-12-10" }
    ] })
}

#[tokio::test]
async fn another_managers_films_import_with_a_dry_run_and_again_without_duplicates() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| palantarr_manager::testing::quality(asked).ok_or_else(|| "not asked".into()));
    server
        .within(async {
            let answer =
                json!({ "answers": [{ "plugin": "films-manager", "payload": exported_films() }], "failures": [] });
            let host = broker_answering(Some(answer)).await;
            let plugin = Movies::default();
            let cfg = MoviesConfig::default();
            let dry = palantarr_sdk::LibraryImportRequest { dry_run: true, ..Default::default() };

            // 1. A dry run says what it would do and changes nothing. Each
            // profile is the one the quality plugin finds by its name there.
            let preview = plugin.import_on(&host, &cfg, &dry).await.expect("dry run");
            assert_eq!((preview.from.as_str(), preview.total, preview.created), ("films-manager", 2, 2));
            let given: Vec<(&str, &str)> = preview.titles.iter().map(|t| (t.id.as_str(), t.profile.as_str())).collect();
            assert_eq!(given, [("tmdb-603", "HD-1080p"), ("tmdb-438631", "Ultra-HD")]);
            assert!(plugin.movies.list().await.unwrap().is_empty(), "a dry run writes nothing");

            // 2. The import takes on both, with their tags, profiles and ids.
            let apply = palantarr_sdk::LibraryImportRequest { dry_run: false, ..dry };
            let applied = plugin.import_on(&host, &cfg, &apply).await.expect("import");
            assert_eq!((applied.created, applied.updated), (2, 0));
            let owned = plugin.movies.get("tmdb-603").await.unwrap().expect("imported");
            assert_eq!((owned.status.as_str(), owned.quality_profile.as_str()), ("owned", "HD-1080p"));
            assert_eq!(owned.tags, vec!["favorites", "sci-fi"]);
            assert_eq!(owned.about.external_ids.get("imdb").map(String::as_str), Some("t0133093"));
            assert_eq!(owned.quality.as_deref(), Some("Bluray-1080p"));
            let wanted = plugin.movies.get("tmdb-438631").await.unwrap().expect("imported");
            assert_eq!((wanted.status.as_str(), wanted.quality_profile.as_str()), ("wanted", "Ultra-HD"));
            assert_eq!(wanted.about.release_date.as_deref(), Some("2026-12-10"));

            // 3. Again: unchanged, nothing doubled.
            let rerun = plugin.import_on(&host, &cfg, &apply).await.expect("rerun");
            assert_eq!((rerun.created, rerun.updated, rerun.unchanged), (0, 0, 2));
            assert_eq!(plugin.movies.list().await.unwrap().len(), 2);
        })
        .await;
}

#[tokio::test]
async fn an_import_says_who_to_name_or_why_there_is_nothing() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            let cfg = MoviesConfig::default();
            let req = palantarr_sdk::LibraryImportRequest::default();
            let two = json!({ "answers": [
                { "plugin": "films-a", "payload": { "titles": [] } },
                { "plugin": "films-b", "payload": { "titles": [] } }
            ], "failures": [] });
            let failed = json!({ "answers": [], "failures": [{ "plugin": "films-a", "error": "timed out" }] });
            let none = json!({ "answers": [], "failures": [] });
            for (answer, says) in
                [(two, "films-a, films-b"), (failed, "films-a: timed out"), (none, "no plugin exports films")]
            {
                let host = broker_answering(Some(answer)).await;
                let err = plugin.import_on(&host, &cfg, &req).await.expect_err(says).to_string();
                assert!(err.contains(says), "{err}");
            }
        })
        .await;
}

#[tokio::test]
async fn a_search_that_fails_is_recorded_once_in_history_not_reported_as_nothing_found() {
    let movie = MovieRecord {
        id: "m".into(),
        about: Described { title: "Some Film".into(), year: Some(2001), ..Default::default() },
        status: "wanted".into(),
        monitored: true,
        quality_profile: "hd-1080p".into(),
        ..Default::default()
    };
    let indexer_failed = json!({ "answers": [], "failures": [{ "plugin": "idx-a", "error": "timed out" }] });
    for (answer, says) in [(Some(indexer_failed), "idx-a: timed out"), (None, "broker down")] {
        let server = FakeServer::start().await;
        server
            .within(async {
                let host = broker_answering(answer).await;
                let plugin = Movies::default();
                for _ in 0..2 {
                    let mut rec = movie.clone();
                    assert!(!plugin.search_and_grab_on(&host, &mut rec).await.unwrap().handed());
                }
                let failed: Vec<_> =
                    plugin.list_history().await.unwrap().into_iter().filter(|h| h.event_type == "failed").collect();
                assert_eq!(failed.len(), 1, "{says}: {failed:?}");
                assert_eq!(failed[0].title, "Some Film");
                let details = failed[0].details.as_deref().unwrap_or_default();
                assert!(details.contains(says), "{details}");
            })
            .await;
    }
}

#[tokio::test]
async fn the_apps_routes_need_someone_who_manages_plugins() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            // No caller at all (not called for a signed-in user): refused, not let through.
            for (method, path) in [
                ("POST", "import"),
                ("POST", "blocklist"),
                ("GET", "releases"),
                ("POST", "grab"),
                ("POST", "search-wanted"),
            ] {
                let r = plugin
                    .app(palantarr_sdk::AppRequest {
                        method: method.into(),
                        path: path.into(),
                        query: BTreeMap::new(),
                        body: Some(json!({ "dry_run": true })),
                    })
                    .await;
                assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::Forbidden(_))), "{path}: {r:?}");
            }
            let r = plugin.handle_capability("library.import", json!({ "dry_run": true })).await;
            assert!(matches!(r, Err(palantarr_sdk::runtime::PluginError::Forbidden(_))), "{r:?}");
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_for_a_wanted_film_is_imported_and_its_progress_shown_meanwhile() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("download");
            let lib = tmp.path().join("library");
            let dl = tmp.path().join("downloads");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let mut grabs = palantarr_manager::Grabs::default();
            let from = palantarr_sdk::FileRelease {
                indexer: Some("Example".into()),
                ..palantarr_sdk::FileRelease::named("The.Matrix.1999.1080p.BluRay.x265")
            };
            grabs.grabbed_from(from.clone());
            plugin
                .movies
                .put(&MovieRecord {
                    id: "tmdb-603".into(),
                    about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
                    status: "downloading".into(),
                    monitored: true,
                    quality_profile: "hd-1080p".into(),
                    grabs,
                    ..Default::default()
                })
                .await
                .unwrap();

            // Meanwhile: the client's progress, found by the film's id.
            let fetching = Download {
                id: "abc".into(),
                title: "The.Matrix.1999.1080p.BluRay.x265".into(),
                status: "downloading".into(),
                progress: 42.0,
                media_type: Some("movie".into()),
                item_id: Some("tmdb-603".into()),
                ..Default::default()
            };
            let queue = json!(plugin.queue(std::slice::from_ref(&fetching)).await.unwrap());
            assert_eq!(queue["items"][0]["progress"], json!(42.0), "{queue}");
            assert_eq!(queue["items"][0]["status"], "downloading");

            // Finished: the file it names is imported for that film.
            let file = dl.join("The.Matrix.1999.1080p.BluRay.x265.mkv");
            std::fs::write(&file, b"matrix-video-payload").unwrap();
            let done = Download {
                status: "completed".into(),
                progress: 100.0,
                path: Some(file.to_string_lossy().into_owned()),
                ..fetching
            };
            let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            let film = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert_eq!(film.status, "owned");
            // Its file says the release it came from.
            let release = film.to_item().files[0].release.clone().unwrap();
            assert_eq!((release.name, release.indexer), (from.name, from.indexer));
            assert!(release.imported_at.is_some());
            assert!(lib.join(film.file_path.unwrap()).is_file());
            // Announced by the media root's names: its sidecar is written beside it.
            palantarr_manager::testing::assert_arrivals_in_media_root(&server, &lib);
        })
        .await;
}

#[tokio::test]
async fn a_film_a_finished_download_names_by_its_release_is_filed_by_its_title() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("release-named");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            let release = "Some.Film.2001.1080p.BluRay.x264-GRP";
            let folder = dl.join(release);
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{release}.mkv")), b"some-film-video").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();

            // The client calls it by its release name, and says nothing of the film.
            let done = Download {
                id: "abc".into(),
                title: release.into(),
                status: "completed".into(),
                progress: 100.0,
                media_type: Some("movie".into()),
                path: Some(folder.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();

            let films = plugin.movies.list().await.unwrap();
            assert_eq!(
                films.iter().map(|f| (f.about.title.as_str(), f.about.year)).collect::<Vec<_>>(),
                [("Some Film", Some(2001))]
            );
            let file = films[0].file_path.clone().unwrap();
            assert!(file.starts_with("Some Film (2001)/Some Film (2001) "), "{file}");
            assert!(lib.join(file).is_file());
        })
        .await;
}

#[tokio::test]
async fn a_cover_that_couldnt_be_brought_is_in_the_films_history() {
    FakeServer::serving(async {
        let tmp = TempDir::new("cover-left");
        let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
        std::fs::create_dir_all(&lib).unwrap();
        let folder = dl.join("Some.Film.2001.1080p.WEB-DL-GRP");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Some.Film.2001.1080p.WEB-DL-GRP.mkv"), b"film").unwrap();
        std::fs::write(folder.join("poster.jpg"), b"<html>not found</html>").unwrap();
        let cfg = MoviesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: dl.to_string_lossy().into_owned(),
            ..MoviesConfig::default()
        };
        let plugin = Movies::default();
        let done = Download {
            id: "c1".into(),
            title: "Some.Film.2001.1080p.WEB-DL-GRP".into(),
            status: "completed".into(),
            media_type: Some("movie".into()),
            path: Some(folder.to_string_lossy().into_owned()),
            ..Default::default()
        };
        plugin.import_finished(&cfg, &done).await.unwrap().unwrap();
        let history = plugin.list_history().await.unwrap();
        let cover = |h: &palantarr_sdk::HistoryEntry| {
            h.title == "Some Film"
                && h.details.as_deref().is_some_and(|d| d.contains("cover") && d.contains("not an image"))
        };
        assert!(history.iter().any(cover), "{history:?}");
    })
    .await;
}

#[tokio::test]
async fn a_download_imported_is_taken_off_its_client_unless_it_seeds() {
    let server = FakeServer::start().await;
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        if req.capability != "download.remove" {
            return Ok(BrokerResponse::default());
        }
        assert_eq!(req.plugin.as_deref(), Some("a-client"), "asked of the client that reported it");
        kept.lock().unwrap().push(req.payload.clone());
        let payload = json!({ "ok": true });
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "a-client".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let tmp = TempDir::new("after-import");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let finished = |id: &str, release: &str, seeding: bool| {
                let file = dl.join(format!("{release}.mkv"));
                std::fs::write(&file, release.as_bytes()).unwrap();
                Download {
                    id: id.into(),
                    title: release.into(),
                    status: "completed".into(),
                    media_type: Some("movie".into()),
                    path: Some(file.to_string_lossy().into_owned()),
                    seeding,
                    ..Default::default()
                }
            };

            let fetched = finished("h1", "Some.Film.2001.1080p.WEB-DL-GRP", false);
            let event = fetched.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            assert_eq!(*asked.lock().unwrap(), [json!({ "id": "h1", "delete_files": true })]);

            let seeded = finished("h2", "Other.Film.2002.1080p.BluRay-GRP", true);
            let event = seeded.event(events::DOWNLOAD_COMPLETED).stamped("2".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            assert_eq!(asked.lock().unwrap().len(), 1, "kept while it seeds");
            assert_eq!(plugin.movies.list().await.unwrap().len(), 2, "both imported");

            // One with more than it imports keeps its files, and says which.
            let folder = dl.join("Third.Film.2003.1080p.WEB-DL-GRP");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("Third.Film.2003.1080p.WEB-DL-GRP.mkv"), b"the film itself").unwrap();
            std::fs::write(folder.join("Fourth.Film.2004.mkv"), b"another").unwrap();
            let several = Download {
                path: Some(folder.to_string_lossy().into_owned()),
                note: Some("no captions".into()),
                ..finished("h3", "Third.Film.2003.1080p.WEB-DL-GRP", false)
            };
            let event = several.event(events::DOWNLOAD_COMPLETED).stamped("3".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            assert_eq!(plugin.movies.list().await.unwrap().len(), 3, "imported");
            assert_eq!(asked.lock().unwrap().len(), 1, "its other file would go with it");
            let history = plugin.list_history().await.unwrap();
            let said = |what: &str| {
                history
                    .iter()
                    .any(|h| h.title == "Third Film" && h.details.as_deref().is_some_and(|d| d.contains(what)))
            };
            assert!(said("Fourth.Film.2004.mkv") && said("no captions"), "{history:?}");
        })
        .await;
}

#[tokio::test]
async fn a_finished_download_at_its_clients_path_is_imported_from_where_movies_sees_it() {
    use palantarr_manager::remote::{Mapping, RemotePaths};
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("remote-path");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            let release = "Some.Film.2001.1080p.BluRay.x264-GRP";
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(dl.join(release)).unwrap();
            std::fs::write(dl.join(release).join(format!("{release}.mkv")), b"some-film-video").unwrap();
            let local = dl.to_string_lossy().into_owned();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: local.clone(),
                remote_paths: RemotePaths::new(vec![Mapping {
                    client: "a-client".into(),
                    remote: r"D:\Downloads\complete".into(),
                    local,
                }]),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();

            // The client says where it put it on its own host.
            let done = |path: &str| Download {
                id: "abc".into(),
                title: release.into(),
                status: "completed".into(),
                media_type: Some("movie".into()),
                path: Some(path.into()),
                ..Default::default()
            };
            let gone = done(r"D:\Downloads\complete\Gone.2002.1080p-GRP");
            let event = gone.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            assert!(plugin.movies.list().await.unwrap().is_empty());
            let said = palantarr_manager::History::default().list().await.unwrap();
            let why = said[0].details.as_deref().unwrap();
            assert!(
                why.starts_with(r"not imported: a-client's D:\Downloads\complete\Gone.2002.1080p-GRP is "),
                "{why}"
            );
            assert!(why.ends_with("Gone.2002.1080p-GRP here, which doesn't exist"), "{why}");

            let path = format!(r"D:\Downloads\complete\{release}");
            let event = done(&path).event(events::DOWNLOAD_COMPLETED).stamped("2".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            let films = plugin.movies.list().await.unwrap();
            assert_eq!((films[0].about.title.as_str(), films[0].about.year), ("Some Film", Some(2001)));
            assert!(lib.join(films[0].file_path.clone().unwrap()).is_file());
        })
        .await;
}

#[tokio::test]
async fn a_film_whose_download_ended_where_it_cant_be_imported_is_no_longer_downloading() {
    // As seen live: its client saved it outside Movies' downloads folder.
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("unimportable");
            let (lib, dl, elsewhere) = (tmp.path().join("library"), tmp.path().join("movies"), tmp.path().join("http"));
            for dir in [&lib, &dl, &elsewhere] {
                std::fs::create_dir_all(dir).unwrap();
            }
            let release = "The.Great.Train.Robbery.1903.480p";
            let file = elsewhere.join(format!("{release}.mp4"));
            std::fs::write(&file, b"train-robbery-video").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let mut grabs = palantarr_manager::Grabs::default();
            grabs.grabbed(release);
            let robbery = MovieRecord {
                id: "the-great-train-robbery-1903".into(),
                about: Described { title: "The Great Train Robbery".into(), year: Some(1903), ..Default::default() },
                status: "downloading".into(),
                monitored: true,
                grabs,
                ..Default::default()
            };
            plugin.movies.put(&robbery).await.unwrap();

            let done = Download {
                id: "h1".into(),
                title: release.into(),
                status: "completed".into(),
                media_type: Some("movie".into()),
                item_id: Some(robbery.id.clone()),
                path: Some(file.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let event = done.event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();

            let film = plugin.movies.get(&robbery.id).await.unwrap().unwrap();
            assert_eq!(film.status, "wanted", "searched for again, nothing grabbed");
            assert!(film.grabs.blocks(release) && film.grabs.grabbed.is_empty(), "{:?}", film.grabs);
            let said = palantarr_manager::History::default().list().await.unwrap();
            let why = said.iter().find_map(|e| e.details.as_deref().filter(|d| d.starts_with(release))).unwrap();
            assert!(why.contains("finished, but not imported") && why.contains("outside downloadsRoot"), "{why}");
            assert!(file.is_file(), "its file is left where it is");
        })
        .await;
}

#[tokio::test]
async fn a_scan_settles_a_film_whose_download_ended_unheard_or_left_its_client() {
    let tmp = TempDir::new("unheard");
    let (lib, dl, elsewhere) = (tmp.path().join("library"), tmp.path().join("movies"), tmp.path().join("http"));
    for dir in [&lib, &dl, &elsewhere] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let (heard_not, left) = ("A.Trip.to.the.Moon.1902.480p", "The.Kiss.1896.480p");
    let file = elsewhere.join(format!("{heard_not}.mp4"));
    std::fs::write(&file, b"moon-video").unwrap();
    // Its client has one, finished; the other it no longer has.
    let queue = json!({ "items": [{
        "id": "h2", "title": heard_not, "status": "completed", "media_type": "movie",
        "path": file.to_string_lossy(),
    }] });
    let server = FakeServer::start().await;
    server.answer_broker(move |req| {
        if req.capability != "queue" {
            return Ok(BrokerResponse::default());
        }
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: queue.clone() }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let an_hour_ago = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
            for (id, release) in [("a-trip-to-the-moon-1902", heard_not), ("the-kiss-1896", left)] {
                let mut grabs = palantarr_manager::Grabs::default();
                grabs.grabbed_from(palantarr_sdk::FileRelease {
                    grabbed_at: Some(an_hour_ago.clone()),
                    ..palantarr_sdk::FileRelease::named(release)
                });
                let film = MovieRecord {
                    id: id.into(),
                    about: Described { title: id.into(), ..Default::default() },
                    status: "downloading".into(),
                    monitored: true,
                    grabs,
                    ..Default::default()
                };
                plugin.movies.put(&film).await.unwrap();
            }

            plugin.settle_queue(&cfg).await.unwrap();

            let moon = plugin.movies.get("a-trip-to-the-moon-1902").await.unwrap().unwrap();
            assert_eq!(moon.status, "wanted");
            assert!(moon.grabs.blocks(heard_not), "{:?}", moon.grabs);
            let kiss = plugin.movies.get("the-kiss-1896").await.unwrap().unwrap();
            assert_eq!(kiss.status, "wanted");
            assert!(kiss.grabs.grabbed.is_empty() && kiss.grabs.blocklist.is_empty(), "{:?}", kiss.grabs);
        })
        .await;
}

#[tokio::test]
async fn a_download_another_plugin_started_is_imported_only_when_handed_over() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("handed-over");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            let release = "Some.Film.2001.1080p.BluRay.x264-GRP";
            let folder = dl.join(release);
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{release}.mkv")), b"some-film-video").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();

            // Its client names a title Movies doesn't keep: not Movies' to import.
            let done = Download {
                id: "abc".into(),
                title: release.into(),
                status: "completed".into(),
                media_type: Some("movie".into()),
                item_id: Some("wish-movie-some-film".into()),
                path: Some(folder.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let event = done.clone().event(events::DOWNLOAD_COMPLETED).stamped("1".into(), "a-client");
            plugin.on_event_with(&cfg, &event).await.unwrap();
            assert!(plugin.movies.list().await.unwrap().is_empty());

            // Handed over by the plugin that started it, it is, by its name.
            let handed = Download { item_id: None, ..done };
            let film = plugin.import_finished(&cfg, &handed).await.unwrap().unwrap();
            assert_eq!((film.about.title.as_str(), film.about.year), ("Some Film", Some(2001)));
            assert_eq!(plugin.movies.list().await.unwrap().len(), 1);
        })
        .await;
}

#[tokio::test]
async fn a_download_handed_over_as_identified_is_filed_as_that_title_not_by_its_name() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("identified");
            let (lib, inbox) = (tmp.path().join("library"), tmp.path().join("inbox"));
            std::fs::create_dir_all(&inbox).unwrap();
            let file = inbox.join("TheGreatTrainRobbery_512kb.mp4");
            std::fs::write(&file, b"robbery-video").unwrap();
            let cfg = MoviesConfig { library_root: lib.to_string_lossy().into_owned(), ..MoviesConfig::default() };
            let plugin = Movies::default();
            let picked = palantarr_sdk::Candidate {
                media_type: "movie".into(),
                title: "The Great Train Robbery".into(),
                year: Some(1903),
                external_ids: BTreeMap::from([("tmdb".into(), "5698".into())]),
                confidence: 40,
                ..Default::default()
            };
            let handed = Download {
                id: "inbox".into(),
                title: "TheGreatTrainRobbery_512kb.mp4".into(),
                status: "completed".into(),
                path: Some(file.to_string_lossy().into_owned()),
                identified: Some(picked),
                ..Default::default()
            };
            let filed = plugin.import_finished(&cfg, &handed).await.unwrap().unwrap();
            assert_eq!(filed.about.title, "The Great Train Robbery");
            let films = plugin.movies.list().await.unwrap();
            assert_eq!(films.len(), 1);
            let film = &films[0];
            assert_eq!((film.id.as_str(), film.about.year), ("tmdb-5698", Some(1903)));
            assert!(film.file_path.as_deref().unwrap().starts_with("The Great Train Robbery (1903)/"), "{film:?}");
        })
        .await;
}

#[tokio::test]
async fn an_upgrade_recycles_the_file_it_replaces() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("upgrade");
            let (lib, dl, recycle) =
                (tmp.path().join("library"), tmp.path().join("downloads"), tmp.path().join("recycle"));
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                recycle_dir: recycle.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let film = MovieRecord {
                id: "tmdb-603".into(),
                about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
                status: "wanted".into(),
                monitored: true,
                quality_profile: "hd-1080p".into(),
                ..Default::default()
            };
            let import = |name: &str| {
                let file = dl.join(name);
                std::fs::write(&file, name.as_bytes()).unwrap();
                file
            };

            let first = import("The.Matrix.1999.720p.WEB-DL.x264.mkv");
            let had = plugin.import_file_with(&cfg, &first, film).await.unwrap();
            let old = lib.join(had.file_path.clone().unwrap());
            let better = import("The.Matrix.1999.1080p.BluRay.x265.mkv");
            let now = plugin.import_file_with(&cfg, &better, had).await.unwrap();

            assert!(lib.join(now.file_path.unwrap()).is_file());
            assert!(!old.exists(), "the replaced file is left at {old:?}");
            assert!(recycle.exists());
        })
        .await;
}

#[tokio::test]
async fn a_store_that_fails_is_an_error_not_an_empty_library() {
    let plugin = Movies::default();
    let film = MovieRecord {
        id: "tmdb-603".into(),
        about: Described { title: "The Matrix".into(), ..Default::default() },
        ..Default::default()
    };
    let server = FakeServer::start().await;
    server
        .within(async {
            plugin.movies.put(&film).await.unwrap();
            server.fail_store(Some("the disk is full"));
            for failed in [plugin.movies.list().await.err(), plugin.movies.get("tmdb-603").await.err()] {
                let why = failed.expect("an error, not an answer").to_string();
                assert!(why.contains("the disk is full"), "{why}");
            }
            assert!(plugin.queue(&[]).await.is_err());
        })
        .await;

    // Not registered with a server: an error, not a store of its own.
    assert!(plugin.movies.list().await.is_err());
    assert!(plugin.movies.put(&film).await.is_err());
}

#[tokio::test]
async fn a_release_blocklisted_by_hand_is_never_grabbed() {
    let server = FakeServer::start().await;
    let release = |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}.nzb"), "protocol": "nzb", "size_bytes": 1 });
    let releases = json!({ "results": [
        release("The.Matrix.1999.1080p.BluRay.x265-GRP"),
        release("The.Matrix.1999.1080p.WEB-DL.x264-GRP"),
    ] });
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "indexer.search" => releases.clone(),
            _ => json!({ "id": "taken" }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    let (best, next) = ("The.Matrix.1999.1080p.BluRay.x265-GRP", "The.Matrix.1999.1080p.WEB-DL.x264-GRP");
    let plugin = Movies::default();
    server
        .within(async {
            plugin
                .movies
                .put(&MovieRecord {
                    id: "tmdb-603".into(),
                    about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
                    status: "wanted".into(),
                    monitored: true,
                    quality_profile: "hd-1080p".into(),
                    ..Default::default()
                })
                .await
                .unwrap();
            plugin.search_wanted(Some("tmdb-603")).await.unwrap();
            assert_eq!(plugin.movies.get("tmdb-603").await.unwrap().unwrap().grabs.grabbed, [best]);

            // Blocklisted by hand: the one being fetched is replaced; one that
            // isn't is never grabbed.
            Manager::blocklist(&plugin, Some(json!({ "id": "tmdb-603", "release": best, "reason": "wrong language" })))
                .await
                .unwrap();
            let film = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert_eq!(film.grabs.grabbed, [next]);
            Manager::blocklist(
                &plugin,
                Some(json!({ "id": "tmdb-603", "release": "Some.Other.Release", "reason": "fake" })),
            )
            .await
            .unwrap();
            let film = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert_eq!(
                film.grabs.blocklist.iter().map(|b| (b.release.as_str(), b.reason.as_str())).collect::<Vec<_>>(),
                [(best, "wrong language"), ("Some.Other.Release", "fake")]
            );
            assert_eq!(film.grabs.grabbed, [next]);
        })
        .await;
}

#[test]
fn an_owned_film_lists_its_file() {
    let film = MovieRecord {
        id: "tmdb-603".into(),
        status: "owned".into(),
        file_path: Some("The Matrix (1999)/The.Matrix.1999.1080p.mkv".into()),
        size_bytes: Some(8),
        ..Default::default()
    };
    let files = film.to_item().files;
    assert_eq!((files[0].name.as_str(), files[0].size_bytes), ("The Matrix (1999)/The.Matrix.1999.1080p.mkv", Some(8)));
    assert!(MovieRecord::default().to_item().files.is_empty(), "a wanted film has none");
}

#[tokio::test]
async fn the_feed_grabs_the_releases_wanted_films_take_and_nothing_else() {
    let server = FakeServer::start().await;
    let release = |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}.nzb"), "protocol": "nzb", "size_bytes": 1 });
    let feed = json!({ "results": [
        release("Some.Other.Film.1999.1080p.BluRay.x264-GRP"),
        release("The.Matrix.1999.720p.WEB-DL.x264-GRP"),
        release("The.Matrix.1999.1080p.BluRay.x265-GRP"),
        release("Inception.2010.1080p.BluRay.x264-GRP"),
    ] });
    let asked_for = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let submitted = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let (queries, seen) = (asked_for.clone(), submitted.clone());
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "indexer.search" => {
                queries.lock().unwrap().push(asked.payload.clone());
                feed.clone()
            }
            _ => {
                seen.lock().unwrap().push(asked.payload["name"].as_str().unwrap_or_default().to_owned());
                json!({ "id": "taken" })
            }
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    let plugin = Movies::default();
    server
        .within(async {
            let film = |id: &str, title: &str, year: i32, status: &str| MovieRecord {
                id: id.into(),
                about: Described { title: title.into(), year: Some(year), ..Default::default() },
                status: status.into(),
                monitored: true,
                quality_profile: "hd-1080p".into(),
                ..Default::default()
            };
            plugin.movies.put(&film("tmdb-603", "The Matrix", 1999, "wanted")).await.unwrap();
            plugin.movies.put(&film("tmdb-438631", "Dune", 2021, "wanted")).await.unwrap();
            plugin.movies.put(&film("tmdb-27205", "Inception", 2010, "owned")).await.unwrap();

            let synced = plugin.rss_sync().await.unwrap();
            assert_eq!((synced.releases, synced.grabbed), (4, 1));
            assert_eq!(*submitted.lock().unwrap(), ["The.Matrix.1999.1080p.BluRay.x265-GRP"], "the best one, once");
            let asked = asked_for.lock().unwrap().clone();
            assert_eq!(asked.len(), 1, "one feed for every film");
            assert_eq!(asked[0]["query"], "", "the feed: no terms");
            assert_eq!(plugin.movies.get("tmdb-603").await.unwrap().unwrap().status, "downloading");
        })
        .await;
}

#[tokio::test]
async fn a_person_sees_every_release_judged_and_grabs_the_one_they_pick() {
    let server = FakeServer::start().await;
    let release = |title: &str| json!({ "title": title, "download_url": format!("https://idx/{title}.nzb"), "protocol": "nzb", "size_bytes": 1 });
    let releases = json!({ "results": [
        release("Some.Other.Film.1999.1080p.BluRay.x264-GRP"),
        release("The.Matrix.1999.1080p.WEB-DL.x264-GRP"),
        release("The.Matrix.1999.1080p.BluRay.x265-GRP"),
        { "title": "The.Matrix.1999.2160p.UHD.BluRay-GRP", "protocol": "nzb" },
    ] });
    let submitted = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let seen = submitted.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let payload = match asked.capability.as_str() {
            "indexer.search" => releases.clone(),
            _ => {
                seen.lock().unwrap().push(asked.payload["name"].as_str().unwrap_or_default().to_owned());
                json!({ "id": "taken" })
            }
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "p".into(), payload }], failures: vec![] })
    });
    let plugin = Movies::default();
    server
        .within(async {
            plugin
                .movies
                .put(&MovieRecord {
                    id: "tmdb-603".into(),
                    about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
                    status: "wanted".into(),
                    monitored: true,
                    quality_profile: "hd-1080p".into(),
                    ..Default::default()
                })
                .await
                .unwrap();
            Manager::blocklist(&plugin, Some(json!({ "id": "tmdb-603", "release": "The.Matrix.1999.1080p.WEB-DL.x264-GRP", "reason": "wrong language" }))).await.unwrap();
            let host = palantarr_sdk::runtime::host().unwrap();

            let found = plugin.releases_on(&host, "tmdb-603").await.unwrap();
            let judged: Vec<_> =
                found.releases.iter().map(|j| (j.candidate.title.as_str(), j.rejected.as_deref())).collect();
            assert_eq!(
                judged,
                [
                    ("The.Matrix.1999.1080p.BluRay.x265-GRP", None),
                    ("Some.Other.Film.1999.1080p.BluRay.x264-GRP", Some("not this film")),
                    ("The.Matrix.1999.1080p.WEB-DL.x264-GRP", Some("blocklisted")),
                    ("The.Matrix.1999.2160p.UHD.BluRay-GRP", Some("nothing to fetch")),
                ]
            );

            // A person may take one the profile wouldn't.
            let picked = found.releases[2].candidate.clone();
            assert!(plugin.grab_on(&host, "tmdb-603", picked.clone()).await.unwrap());
            let film = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert_eq!((film.status.as_str(), film.grabs.grabbed), ("downloading", vec![picked.title]));
            assert_eq!(*submitted.lock().unwrap(), ["The.Matrix.1999.1080p.WEB-DL.x264-GRP"]);
        })
        .await;
}

#[tokio::test]
async fn a_removal_forwarded_by_requests_removes_the_film_it_names_not_its_own_id() {
    let server = FakeServer::start().await;
    let plugin = Movies::default();
    server
        .within(async {
            let film = |id: &str| MovieRecord {
                id: id.into(),
                about: Described { title: id.into(), ..Default::default() },
                status: "wanted".into(),
                ..Default::default()
            };
            plugin.movies.put(&film("tmdb-603")).await.unwrap();
            plugin.movies.put(&film("rm-1")).await.unwrap();
            // As the requests plugin forwards an approved removal: `id` is the request's.
            let asked = json!({ "id": "rm-1", "plugin": "movies", "media_type": "movie", "item_id": "tmdb-603",
                                "title": "The Matrix", "reason": "watched", "requester": "a", "approved_by": "b" });
            plugin.handle_capability("media.remove", asked).await.unwrap();
            let left: Vec<_> = plugin.movies.list().await.unwrap().into_iter().map(|m| m.id).collect();
            assert_eq!(left, ["rm-1"]);
            assert!(plugin.handle_capability("media.remove", json!({ "media_type": "movie" })).await.is_err());
        })
        .await;
}

/// The library `identify`'s corpus is held against: Arrival (2016).
async fn identify_library(plugin: &Movies) {
    let rec = MovieRecord {
        id: "arrival".into(),
        about: Described {
            title: "Arrival".into(),
            year: Some(2016),
            external_ids: BTreeMap::from([("tmdb".into(), "329865".into())]),
            ..Default::default()
        },
        status: "owned".into(),
        ..Default::default()
    };
    plugin.movies.put(&rec).await.unwrap();
}

async fn identified(plugin: &Movies, facts: &palantarr_sdk::IdentifyItem) -> palantarr_sdk::IdentifiedItem {
    let answer = plugin.handle_capability("identify", json!({ "items": [facts] })).await.unwrap();
    let mut answer: palantarr_sdk::Identified = serde_json::from_value(answer).unwrap();
    assert_eq!(answer.items.len(), 1);
    answer.items.remove(0)
}

/// Each case: what's known of a file, and what Movies must say it is.
#[tokio::test]
async fn identify_corpus_names_films_and_only_films() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            identify_library(&plugin).await;
            let cases: Vec<palantarr_sdk::IdentifyCase> =
                serde_json::from_str(include_str!("identify_corpus.json")).expect("valid identify corpus json");
            let mut wrong = vec![];
            for case in &cases {
                let answer = identified(&plugin, &case.facts).await;
                assert_eq!(answer.key, case.facts.key);
                if let Err(e) = case.check(&answer) {
                    wrong.push(format!("{e}\n  answered {answer:?}"));
                }
            }
            assert!(wrong.is_empty(), "{} of {} cases wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
        })
        .await;
}

#[tokio::test]
async fn a_film_that_reads_as_an_episode_is_said_to_disagree_and_isnt_trusted() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            let facts = palantarr_sdk::IdentifyItem {
                key: "1".into(),
                name: "Some.Show.S01E02.1080p.WEB-DL.mkv".into(),
                media_type: Some("movie".into()),
                ..Default::default()
            };
            let answer = identified(&plugin, &facts).await;
            let best = &answer.candidates[0];
            assert!(best.evidence.iter().any(|e| !e.agrees), "{best:?}");
            assert!(best.confidence < 40, "{best:?}");
        })
        .await;
}

#[tokio::test]
async fn a_disc_image_of_no_known_type_is_doubted_and_one_known_a_films_isnt() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            let best = async |name: &str, media_type: Option<&str>| {
                let facts = palantarr_sdk::IdentifyItem {
                    key: "1".into(),
                    name: name.into(),
                    media_type: media_type.map(Into::into),
                    ..Default::default()
                };
                identified(&plugin, &facts).await.candidates.remove(0)
            };
            let doubted =
                |c: &palantarr_sdk::Candidate| c.evidence.iter().any(|e| e.signal == "extension" && !e.agrees);

            let (image, video) =
                (best("Harbor Lights (2003).iso", None).await, best("Harbor Lights (2003).mkv", None).await);
            assert!(doubted(&image) && !doubted(&video), "{image:?}\n{video:?}");
            assert!(image.confidence < video.confidence, "{image:?}\n{video:?}");
            let known = best("Harbor Lights (2003).iso", Some("movie")).await;
            assert!(!doubted(&known), "{known:?}");
        })
        .await;
}

#[tokio::test]
async fn identify_answers_each_item_asked_about() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            let answer = plugin
                .handle_capability(
                    "identify",
                    json!({ "items": [{ "key": "a", "name": "Heat.1995.mkv" }, { "key": "b", "name": "Some.Show.S01E01.mkv" }] }),
                )
                .await
                .unwrap();
            let answer: palantarr_sdk::Identified = serde_json::from_value(answer).unwrap();
            let keys: Vec<_> = answer.items.iter().map(|i| (i.key.as_str(), i.candidates.len())).collect();
            assert_eq!(keys, [("a", 1), ("b", 0)]);
        })
        .await;
}

#[tokio::test]
async fn identify_reads_a_files_sidecar_for_its_ids() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            let tmp = TempDir::new("identify-nfo");
            let film = tmp.path().join("Heat (1995).mkv");
            std::fs::write(&film, b"video").unwrap();
            std::fs::write(
                tmp.path().join("Heat (1995).nfo"),
                r#"<movie><title>Heat</title><uniqueid type="tmdb">949</uniqueid></movie>"#,
            )
            .unwrap();
            let facts = palantarr_sdk::IdentifyItem {
                key: "1".into(),
                name: "Heat (1995).mkv".into(),
                path: Some(film.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let best = identified(&plugin, &facts).await.candidates.remove(0);
            assert_eq!(best.external_ids.get("tmdb").map(String::as_str), Some("949"), "{best:?}");
            assert!(best.evidence.iter().any(|e| e.signal == "nfo" && e.agrees), "{best:?}");

            // A sidecar that names another film than the name is said to disagree.
            let other = tmp.path().join("Heat (1995) {tmdb-1}.mkv");
            std::fs::write(&other, b"video").unwrap();
            std::fs::write(tmp.path().join("Heat (1995) {tmdb-1}.nfo"), "https://www.themoviedb.org/movie/949")
                .unwrap();
            let facts = palantarr_sdk::IdentifyItem {
                key: "2".into(),
                name: "Heat (1995) {tmdb-1}.mkv".into(),
                path: Some(other.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let best = identified(&plugin, &facts).await.candidates.remove(0);
            assert!(best.evidence.iter().any(|e| e.signal == "nfo" && !e.agrees), "{best:?}");

            // A folder's sidecar naming no title lends a name with no ids none.
            let folder = tmp.path().join("Ronin (1998)");
            std::fs::create_dir_all(&folder).unwrap();
            let ronin = folder.join("Ronin (1998).mkv");
            std::fs::write(&ronin, b"video").unwrap();
            std::fs::write(folder.join("movie.nfo"), "https://www.themoviedb.org/movie/949").unwrap();
            let facts = palantarr_sdk::IdentifyItem {
                key: "3".into(),
                name: "Ronin (1998).mkv".into(),
                path: Some(ronin.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let best = identified(&plugin, &facts).await.candidates.remove(0);
            assert_eq!(best.title, "Ronin");
            assert!(best.external_ids.is_empty(), "{best:?}");
        })
        .await;
}

/// A catalogue knowing Heat (1995) as tmdb 949, and Toy Story (1995) as 1.
/// It finds titles as a real one does: a year in the query finds nothing.
fn heat_catalogue(asked: &palantarr_sdk::BrokerRequest) -> serde_json::Value {
    let heat = json!({ "id": "949", "media_type": "movie", "title": "Heat", "year": 1995,
                       "external_ids": { "tmdb": "949", "imdb": "tt0113277" } });
    let toy = json!({ "id": "1", "media_type": "movie", "title": "Toy Story", "year": 1995,
                      "external_ids": { "tmdb": "1" } });
    match asked.capability.as_str() {
        "catalogue.lookup" => match asked.payload["external_ids"]["tmdb"].as_str() {
            Some("949") => json!({ "item": heat }),
            Some("1") => json!({ "item": toy }),
            _ => json!({}),
        },
        "catalogue.search" if asked.payload["query"] == "Heat" => {
            json!({ "items": [heat, toy] })
        }
        _ => json!({ "items": [] }),
    }
}

#[tokio::test]
async fn identify_asks_the_catalogue_once_per_title_and_weighs_its_answer() {
    let server = FakeServer::start().await;
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = calls.clone();
    server.answer_broker(move |asked| {
        if asked.capability.starts_with("catalogue.") {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "catalogue".into(), payload: heat_catalogue(asked) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let plugin = Movies::default();
            let answer = plugin
                .handle_capability(
                    "identify",
                    json!({ "items": [
                        { "key": "id", "name": "Heat (1995) {tmdb-949}.mkv" },
                        { "key": "again", "name": "Heat.1995.2160p.mkv {tmdb-949}" },
                        { "key": "wrong", "name": "Heat (1995) {tmdb-1}.mkv" },
                        { "key": "bare", "name": "Heat.1995.1080p.BluRay.mkv" }
                    ] }),
                )
                .await
                .unwrap();
            let answer: palantarr_sdk::Identified = serde_json::from_value(answer).unwrap();
            let best = |key: &str| answer.items.iter().find(|i| i.key == key).unwrap().candidates[0].clone();
            let catalogue = |c: &palantarr_sdk::Candidate| c.evidence.iter().find(|e| e.signal == "catalogue").cloned();

            let id = best("id");
            assert!(catalogue(&id).is_some_and(|e| e.agrees), "{id:?}");
            assert_eq!(id.external_ids.get("imdb").map(String::as_str), Some("tt0113277"), "the catalogue's ids join");

            let wrong = best("wrong");
            assert!(catalogue(&wrong).is_some_and(|e| !e.agrees), "{wrong:?}");
            assert!(wrong.confidence < id.confidence, "{wrong:?}");

            // No id in the name: one title and year the catalogue has lends its ids.
            let bare = best("bare");
            assert!(catalogue(&bare).is_some_and(|e| e.agrees), "{bare:?}");
            assert_eq!(bare.external_ids.get("tmdb").map(String::as_str), Some("949"));

            // Asked once per title: tmdb 949, tmdb 1, and Heat 1995's search.
            assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
        })
        .await;
}

#[tokio::test]
async fn identify_holds_a_files_running_time_to_the_catalogues() {
    let server = FakeServer::start().await;
    // A three-second film; the catalogue says Heat runs 170 minutes, and a
    // one-minute short, one.
    server.answer_broker(|asked| {
        let short = asked.payload["external_ids"]["tmdb"] == "2";
        let item = json!({ "id": "x", "media_type": "movie", "title": if short { "A Short" } else { "Heat" },
                           "year": 1995, "runtime": if short { 1 } else { 170 },
                           "external_ids": { "tmdb": if short { "2" } else { "949" } } });
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "c".into(), payload: json!({ "item": item }) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let plugin = Movies::default();
            let tmp = TempDir::new("identify-runtime");
            let real = palantarr_probe::testing::real("two-audio.mkv");
            let runs = |c: &palantarr_sdk::Candidate| c.evidence.iter().find(|e| e.signal == "runtime").cloned();
            for (name, agrees) in [("Heat (1995) {tmdb-949}.mkv", false), ("A Short (1995) {tmdb-2}.mkv", true)] {
                let file = tmp.path().join(name);
                std::fs::copy(&real, &file).unwrap();
                let facts = palantarr_sdk::IdentifyItem {
                    key: "1".into(),
                    name: name.into(),
                    path: Some(file.to_string_lossy().into_owned()),
                    ..Default::default()
                };
                let best = identified(&plugin, &facts).await.candidates.remove(0);
                assert_eq!(runs(&best).map(|e| e.agrees), Some(agrees), "{name}: {best:?}");
            }
        })
        .await;
}

#[tokio::test]
async fn identify_counts_a_files_own_title_naming_the_film() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let plugin = Movies::default();
            let tmp = TempDir::new("identify-own-title");
            let real = palantarr_probe::testing::real("titled.mkv");
            let own = |c: &palantarr_sdk::Candidate| c.evidence.iter().find(|e| e.signal == "title").cloned();
            for (name, said) in [("Heat.1995.1080p.mkv", true), ("Ronin.1998.1080p.mkv", false)] {
                let file = tmp.path().join(name);
                std::fs::copy(&real, &file).unwrap();
                let facts = palantarr_sdk::IdentifyItem {
                    key: "1".into(),
                    name: name.into(),
                    path: Some(file.to_string_lossy().into_owned()),
                    ..Default::default()
                };
                let best = identified(&plugin, &facts).await.candidates.remove(0);
                // Its title (Heat (1995)) counts for Heat; for another film, it says nothing.
                assert_eq!(own(&best).map(|e| e.agrees), said.then_some(true), "{name}: {best:?}");
            }
        })
        .await;
}

#[tokio::test]
async fn an_import_that_disagrees_with_its_film_says_so_in_history() {
    let server = FakeServer::start().await;
    // The catalogue: Heat runs 170 minutes.
    server.answer_broker(|asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let item = json!({ "id": "949", "media_type": "movie", "title": "Heat", "year": 1995, "runtime": 170,
                           "external_ids": { "tmdb": "949" } });
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "c".into(), payload: json!({ "item": item }) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("import-doubt");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let rec = MovieRecord {
                id: "heat".into(),
                about: Described {
                    title: "Heat".into(),
                    year: Some(1995),
                    external_ids: BTreeMap::from([("tmdb".into(), "949".into())]),
                    ..Default::default()
                },
                status: "downloading".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.movies.put(&rec).await.unwrap();
            // Three seconds long: not a 170-minute film.
            let file = dl.join("Heat.1995.1080p.BluRay.mkv");
            std::fs::copy(palantarr_probe::testing::real("two-audio.mkv"), &file).unwrap();
            plugin.import_file_with(&cfg, &file, rec).await.unwrap();
            let imported: Vec<_> =
                plugin.list_history().await.unwrap().into_iter().filter(|h| h.event_type == "imported").collect();
            let details = imported[0].details.clone().unwrap_or_default();
            assert!(details.contains("not its 170"), "{details}");
            let runtime = imported[0].disagrees.iter().find(|e| e.signal == "runtime");
            assert!(runtime.is_some_and(|e| !e.agrees && e.detail.contains("not its 170")), "{imported:?}");
        })
        .await;
}

#[test]
fn an_indexers_ids_decide_whether_a_release_is_the_film() {
    let film = |title: &str, imdb: &str| MovieRecord {
        id: "m".into(),
        about: Described {
            title: title.into(),
            year: Some(1994),
            external_ids: BTreeMap::from([("imdb".into(), imdb.into())]),
            ..Default::default()
        },
        status: "wanted".into(),
        monitored: true,
        ..Default::default()
    };
    let release = |title: &str, imdb: &str| Release {
        title: title.into(),
        magnet_url: Some("magnet:?xt=urn:btih:1".into()),
        seeders: Some(10),
        external_ids: BTreeMap::from([("imdb".into(), imdb.into())]),
        ..Default::default()
    };
    // Named as the film, but the indexer says it's another.
    let speed = film("Speed", "tt0111257");
    assert!(best(&speed, &[release("Speed.1994.1080p.BluRay-GRP", "tt0120179")], &[scored(true, 1)]).is_none());
    // Another of its titles, and the indexer says it's the film.
    let leon = film("Léon", "tt0110413");
    let other_title = release("The.Professional.1994.1080p.BluRay-GRP", "tt0110413");
    assert_eq!(best(&leon, std::slice::from_ref(&other_title), &[scored(true, 1)]), Some(other_title));
}

#[tokio::test]
async fn a_scan_identifies_new_files_and_leaves_known_ones_be() {
    let server = FakeServer::start().await;
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = calls.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        if asked.capability == palantarr_sdk::service::FILE_TAGS {
            return Ok(BrokerResponse::default());
        }
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "catalogue".into(), payload: heat_catalogue(asked) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("scan-identify");
            let lib = tmp.path().join("library");
            // Its .nfo names Arrival; the catalogue knows Heat by its name.
            let arrival = lib.join("Arrival (2016)");
            std::fs::create_dir_all(&arrival).unwrap();
            std::fs::write(arrival.join("Arrival (2016).mkv"), b"x").unwrap();
            std::fs::write(
                arrival.join("movie.nfo"),
                r#"<movie><title>Arrival</title><uniqueid type="tmdb">329865</uniqueid></movie>"#,
            )
            .unwrap();
            let heat = lib.join("Heat (1995)");
            std::fs::create_dir_all(&heat).unwrap();
            std::fs::write(heat.join("Heat.1995.1080p.BluRay.mkv"), b"x").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let films = plugin.movies.list().await.unwrap();
            let ids = |title: &str| {
                films.iter().find(|m| m.about.title == title).map(|m| m.about.external_ids.clone()).unwrap()
            };
            assert_eq!(ids("Arrival").get("tmdb").map(String::as_str), Some("329865"), "{films:?}");
            assert_eq!(ids("Heat").get("tmdb").map(String::as_str), Some("949"), "{films:?}");
            assert_eq!(films.len(), 2);

            // A second scan asks nothing of the catalogue: it has both files,
            // as they were, so it writes neither again.
            let before = calls.load(std::sync::atomic::Ordering::SeqCst);
            let written = palantarr_manager::testing::versions::<MovieRecord>().await;
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), before);
            assert_eq!(palantarr_manager::testing::versions::<MovieRecord>().await, written);
            assert_eq!(written.len(), 2);

            // A second copy of Heat: the film stays with its file, and every
            // scan says so the same.
            std::fs::write(heat.join("Heat.1995.720p.WEB-DL.mkv"), b"y").unwrap();
            for _ in 0..2 {
                let summary = plugin.scan_library_with(&cfg).await.unwrap();
                let kept = plugin.movies.list().await.unwrap();
                let heat = kept.iter().find(|m| m.about.title == "Heat").unwrap();
                assert_eq!(heat.file_path.as_deref(), Some("Heat (1995)/Heat.1995.1080p.BluRay.mkv"));
                assert_eq!(
                    summary.skipped,
                    ["Heat (1995)/Heat.1995.720p.WEB-DL.mkv: another copy of Heat, kept as \
                         Heat (1995)/Heat.1995.1080p.BluRay.mkv"]
                );
            }
            let written = palantarr_manager::testing::versions::<MovieRecord>().await;
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(palantarr_manager::testing::versions::<MovieRecord>().await, written);
        })
        .await;
}

/// A scan the catalogue won't answer (its limit) keeps the new film by its
/// name, fails nothing, and says it waits; the next scan it answers gives
/// the film its ids.
#[tokio::test]
async fn a_film_the_catalogue_limited_waits_for_the_next_scan() {
    use palantarr_manager::Scans;
    use palantarr_sdk::Failure;
    use std::sync::atomic::{AtomicBool, Ordering};
    let server = FakeServer::start().await;
    let limited = std::sync::Arc::new(AtomicBool::new(true));
    let limiting = limited.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        if asked.capability == palantarr_sdk::service::FILE_TAGS {
            return Ok(BrokerResponse::default());
        }
        if asked.capability.starts_with("catalogue.") && limiting.load(Ordering::SeqCst) {
            return Ok(BrokerResponse { answers: vec![], failures: vec![Failure::new("catalogue", "HTTP 429")] });
        }
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "catalogue".into(), payload: heat_catalogue(asked) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("scan-limited");
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(lib.join("Heat (1995)")).unwrap();
            std::fs::write(lib.join("Heat (1995)/Heat.1995.1080p.BluRay.mkv"), b"x").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            let said = summary.outcome(&Movies::SCANNING);
            assert!(said.ok, "{}", said.message);
            assert!(
                said.message.ends_with("Identified 0 of 1 file(s); 1 waiting on the catalogue (catalogue: HTTP 429)."),
                "{}",
                said.message
            );
            let films = plugin.movies.list().await.unwrap();
            assert_eq!((films.len(), films[0].about.title.as_str()), (1, "Heat"));
            assert!(films[0].about.external_ids.is_empty(), "{films:?}");

            limited.store(false, Ordering::SeqCst);
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.identifying.identified, summary.identifying.waiting), (1, 0));
            let films = plugin.movies.list().await.unwrap();
            assert_eq!(films.len(), 1, "{films:?}");
            assert_eq!(films[0].about.external_ids.get("tmdb").map(String::as_str), Some("949"));
        })
        .await;
}

/// A film a scan finds and identifies is looked up as a request's is:
/// the library shows its director, so `director:` finds it. A later scan
/// doesn't ask again.
#[tokio::test]
async fn a_scanned_film_shows_its_director_in_the_library() {
    let server = FakeServer::start().await;
    let lookups = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = lookups.clone();
    server.answer_broker(move |asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        let mut payload = heat_catalogue(asked);
        if asked.capability == "catalogue.lookup" {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            payload["item"]["fields"] = json!({ "director": ["Mira Vale"], "cast": ["Dee Holt", "Ray Onn"] });
        }
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "catalogue".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let tmp = TempDir::new("scan-details");
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(lib.join("Heat (1995) {tmdb-949}")).unwrap();
            std::fs::write(lib.join("Heat (1995) {tmdb-949}/Heat.1995.1080p.BluRay.mkv"), b"x").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(summary.identifying.looked_up, 1, "{summary:?}");
            let items = plugin.library(LibraryQuery::default()).await.unwrap();
            assert_eq!(items.len(), 1, "{items:?}");
            assert_eq!(items[0].fields.get("director"), Some(&json!(["Mira Vale"])), "{items:?}");
            assert_eq!(items[0].fields.get("cast"), Some(&json!(["Dee Holt", "Ray Onn"])));

            let asked = lookups.load(std::sync::atomic::Ordering::SeqCst);
            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(summary.identifying.looked_up, 0, "{summary:?}");
            assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), asked, "not looked up again");
        })
        .await;
}

#[tokio::test]
async fn a_reported_film_never_gets_the_same_release_again() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        if let Some(q) = palantarr_manager::testing::quality(asked) {
            return Ok(q);
        }
        Ok(BrokerResponse { answers: vec![], failures: vec![] })
    });
    let plugin = Movies::default();
    server
        .within(async {
            let mut grabs = palantarr_manager::Grabs::default();
            grabs.grabbed("The.Matrix.1999.1080p.BluRay.x265-GRP");
            grabs.arrived(None);
            plugin
                .movies
                .put(&MovieRecord {
                    id: "tmdb-603".into(),
                    about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
                    status: "downloaded".into(),
                    monitored: true,
                    grabs,
                    ..Default::default()
                })
                .await
                .unwrap();
            let report = json!({ "media_type": "movie", "item_id": "tmdb-603", "message": "no sound" });
            let handled = plugin.handle_capability("problem.report", report).await.unwrap();
            assert_eq!(handled["handled"], true, "{handled}");
            let film = plugin.movies.get("tmdb-603").await.unwrap().unwrap();
            assert!(film.grabs.blocks("The.Matrix.1999.1080p.BluRay.x265-GRP"), "{:?}", film.grabs);
        })
        .await;
}

/// A catalogue with The Great Train Robbery of 1903 and of 2013, and Heat
/// (1995); and an assistant naming what it's asked about, recording each
/// question.
fn train_robbery_broker(
    asked: &palantarr_sdk::BrokerRequest,
    questions: &std::sync::Mutex<Vec<String>>,
) -> serde_json::Value {
    let gtr = |id: &str, year: i32| {
        json!({ "id": id, "media_type": "movie", "title": "The Great Train Robbery", "year": year,
                "external_ids": { "tmdb": id } })
    };
    match asked.capability.as_str() {
        "llm" => {
            questions.lock().unwrap().push(asked.payload["prompt"].as_str().unwrap_or_default().to_owned());
            json!({ "text": "", "json": { "files": [
                { "file": "TheGreatTrainRobbery_512kb.mp4", "title": "The Great Train Robbery", "year": 1903,
                  "confidence": 0.9, "reason": "Edwin S. Porter's 1903 short" },
                // Not asked about: dropped.
                { "file": "Heat (1995) {tmdb-949}.mkv", "title": "Toy Story", "year": 1995, "confidence": 1.0 }
            ] } })
        }
        "catalogue.search" if asked.payload["query"] == "The Great Train Robbery" => {
            json!({ "items": [gtr("5698", 1903), gtr("214311", 2013)] })
        }
        _ => heat_catalogue(asked),
    }
}

#[tokio::test]
async fn identify_asks_the_assistant_only_about_names_the_rest_cant_settle() {
    let server = FakeServer::start().await;
    let questions = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let asked = questions.clone();
    server.answer_broker(move |req| {
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "p".into(), payload: train_robbery_broker(req, &asked) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let answer = Movies::default()
                .handle_capability(
                    "identify",
                    json!({ "items": [
                        { "key": "settled", "name": "Heat (1995) {tmdb-949}.mkv" },
                        { "key": "archive", "name": "TheGreatTrainRobbery_512kb.mp4" }
                    ] }),
                )
                .await
                .unwrap();
            let answer: palantarr_sdk::Identified = serde_json::from_value(answer).unwrap();
            let best = |key: &str| answer.items.iter().find(|i| i.key == key).unwrap().candidates[0].clone();
            let said =
                |c: &palantarr_sdk::Candidate, signal: &str| c.evidence.iter().find(|e| e.signal == signal).cloned();

            // One question, about the one name the rest couldn't settle, fenced.
            let questions = questions.lock().unwrap().clone();
            assert_eq!(questions.len(), 1, "{questions:?}");
            assert!(questions[0].contains("TheGreatTrainRobbery_512kb.mp4"), "{}", questions[0]);
            assert!(!questions[0].contains("Heat"), "{}", questions[0]);

            // Its answer, held to the catalogue: the year picks the film.
            let archive = best("archive");
            assert_eq!(archive.external_ids.get("tmdb").map(String::as_str), Some("5698"), "{archive:?}");
            assert!(said(&archive, "llm").is_some_and(|e| e.agrees), "{archive:?}");
            assert!(said(&archive, "catalogue").is_some_and(|e| e.agrees), "{archive:?}");

            // An answer about a name it wasn't asked about changes nothing.
            let settled = best("settled");
            assert_eq!(settled.title, "Heat", "{settled:?}");
            assert!(said(&settled, "llm").is_none(), "{settled:?}");
        })
        .await;
}

#[tokio::test]
async fn identify_without_an_assistant_answers_what_the_rest_found() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| {
        if req.capability == "llm" {
            return Err("no plugin offers llm".into());
        }
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "c".into(), payload: heat_catalogue(req) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let facts = palantarr_sdk::IdentifyItem {
                key: "1".into(),
                name: "TheGreatTrainRobbery_512kb.mp4".into(),
                ..Default::default()
            };
            let answer = identified(&Movies::default(), &facts).await;
            let best = &answer.candidates[0];
            assert!(best.external_ids.is_empty(), "{best:?}");
            assert!(best.evidence.iter().all(|e| e.signal != "llm"), "{best:?}");
        })
        .await;
}

#[tokio::test]
async fn identify_weighs_what_outside_services_know_of_each_name() {
    let server = FakeServer::start().await;
    let hinted = std::sync::Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let asked = hinted.clone();
    server.answer_broker(move |req| {
        let payload = match req.capability.as_str() {
            "identify.hints" => {
                asked.lock().unwrap().push(req.payload.clone());
                json!({ "items": [
                    { "key": "scene", "external_ids": { "imdb": "tt0113277" },
                      "detail": "listed as Heat.1995.1080p.BluRay.x264-GRP" },
                    { "key": "clash", "external_ids": { "tmdb": "1" }, "detail": "listed as Toy Story" }
                ] })
            }
            "catalogue.lookup" if req.payload["external_ids"]["imdb"] == "tt0113277" => heat_catalogue(
                &palantarr_sdk::BrokerRequest::new("catalogue.lookup")
                    .payload(json!({ "external_ids": { "tmdb": "949" } })),
            ),
            _ => heat_catalogue(req),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "releases".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let answer = Movies::default()
                .handle_capability(
                    "identify",
                    json!({ "items": [
                        { "key": "scene", "name": "Heat.1995.1080p.BluRay.x264-GRP.mkv" },
                        { "key": "clash", "name": "Heat (1995) {tmdb-949}.mkv" },
                        { "key": "episode", "name": "Some.Show.S01E01.mkv" }
                    ] }),
                )
                .await
                .unwrap();
            let answer: palantarr_sdk::Identified = serde_json::from_value(answer).unwrap();
            let best = |key: &str| answer.items.iter().find(|i| i.key == key).unwrap().candidates[0].clone();
            let hint = |c: &palantarr_sdk::Candidate| c.evidence.iter().find(|e| e.signal == "hint").cloned();

            // Asked once, about the films only.
            let hinted = hinted.lock().unwrap().clone();
            assert_eq!(hinted.len(), 1, "{hinted:?}");
            let keys: Vec<&str> =
                hinted[0]["items"].as_array().unwrap().iter().filter_map(|i| i["key"].as_str()).collect();
            assert_eq!(keys, ["scene", "clash"]);

            // The ids it names are taken, and held to the catalogue.
            let scene = best("scene");
            assert_eq!(scene.external_ids.get("imdb").map(String::as_str), Some("tt0113277"), "{scene:?}");
            assert!(hint(&scene).is_some_and(|e| e.agrees && e.detail.contains("Heat.1995")), "{scene:?}");
            assert!(scene.evidence.iter().any(|e| e.signal == "catalogue" && e.agrees), "{scene:?}");

            // One naming another film than the name's ids disagrees.
            let clash = best("clash");
            assert!(hint(&clash).is_some_and(|e| !e.agrees), "{clash:?}");
            assert_eq!(clash.external_ids.get("tmdb").map(String::as_str), Some("949"), "{clash:?}");
        })
        .await;
}

#[tokio::test]
async fn identify_sends_outside_services_a_files_size_and_hash_with_its_name() {
    let server = FakeServer::start().await;
    let hinted = std::sync::Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let asked = hinted.clone();
    server.answer_broker(move |req| {
        if req.capability == "identify.hints" {
            asked.lock().unwrap().push(req.payload.clone());
            return Ok(BrokerResponse { answers: vec![], failures: vec![] });
        }
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "c".into(), payload: heat_catalogue(req) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("identify-hash");
            let file = tmp.path().join("Heat.1995.1080p.BluRay.x264-GRP.mkv");
            // Its size plus its words, twice (a file under 64 KiB is both ends): 24 + 2 * (1 + 2 + 3).
            let bytes: Vec<u8> = [1u64, 2, 3].iter().flat_map(|w| w.to_le_bytes()).collect();
            std::fs::write(&file, bytes).unwrap();
            let items = json!({ "items": [
                { "key": "file", "name": "Heat.1995.1080p.BluRay.x264-GRP.mkv", "path": file.to_string_lossy() },
                { "key": "named", "name": "Heat (1995).mkv" }
            ] });
            Movies::default().handle_capability("identify", items).await.unwrap();
            let hinted = hinted.lock().unwrap().clone();
            assert_eq!(hinted.len(), 1, "{hinted:?}");
            let items = hinted[0]["items"].as_array().unwrap();
            assert_eq!(items[0]["hashes"], json!({ "size-ends-64k": "0000000000000024" }), "{items:?}");
            assert_eq!(items[0]["size_bytes"], 24, "{items:?}");
            assert!(items[1].get("hashes").is_none(), "{items:?}");
        })
        .await;
}

#[tokio::test]
async fn a_film_scanned_then_requested_by_the_catalogues_id_is_one_film() {
    let server = FakeServer::start().await;
    // The catalogue's own id for Heat is 949, as a search result names it.
    server.answer_broker(|req| {
        let payload = if req.capability == "catalogue.lookup" && req.payload["id"] == "949" {
            json!({ "item": { "id": "949", "media_type": "movie", "title": "Heat", "year": 1995,
                              "external_ids": { "tmdb": "949", "imdb": "tt0113277" } } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let tmp = TempDir::new("scan-then-request");
            let lib = tmp.path().join("library");
            let dir = lib.join("Heat (1995) {tmdb-949}");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Heat.1995.1080p.BluRay.x264.mkv"), b"fake-mkv-data").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.expect("scan");

            let asked = ItemRef::new("movie", "949");
            let outcome = plugin.request(asked.clone()).await.expect("request");
            assert_eq!(outcome.status, RequestStatus::Available, "{outcome:?}");
            let kept = plugin.movies.list().await.unwrap();
            assert_eq!(kept.len(), 1, "{kept:#?}");

            let status = plugin.request_status(vec![asked]).await.unwrap();
            assert!(status[0].announces, "a manager says what arrives");
            assert_eq!(status[0].status, RequestStatus::Available, "{status:?}");
        })
        .await;
}

#[tokio::test]
async fn a_requested_film_keeps_the_catalogues_tags_and_the_library_shows_them() {
    let server = FakeServer::start().await;
    let tags = json!({
        "director": ["Ada Vance"],
        "cast": ["Bo Lund", "Cy Marr"],
        "author": ["Dee Holt"],
        "studio": ["Northlight"],
        "collection": ["Orbit Line Collection"]
    });
    let fields = tags.clone();
    server.answer_broker(move |req| {
        let payload = if req.capability == "catalogue.lookup" && req.payload["id"] == "77" {
            json!({ "item": { "id": "77", "media_type": "movie", "title": "Orbit Line", "year": 2031,
                              "genres": ["Drama"], "external_ids": { "tmdb": "77" }, "fields": fields } })
        } else {
            json!({ "items": [] })
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "c".into(), payload }], failures: vec![] })
    });
    server
        .within(async {
            let plugin = Movies::default();
            plugin.request(ItemRef::new("movie", "77")).await.expect("request");
            let kept = plugin.movies.list().await.unwrap();
            let item = kept[0].to_item();
            let declared: Vec<String> =
                Movies::manifest_for().media_types[0].fields.iter().map(|f| f.id.clone()).collect();
            for (prefix, names) in tags.as_object().unwrap() {
                assert_eq!(item.fields.get(prefix), Some(names), "{prefix}: {:?}", item.fields);
                assert!(declared.contains(prefix), "{prefix} declared");
            }
        })
        .await;
}

#[tokio::test]
async fn a_scan_asks_outside_services_and_the_assistant_about_its_new_files_once() {
    let server = FakeServer::start().await;
    let questions = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let hinted = std::sync::Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let (asked, hints) = (questions.clone(), hinted.clone());
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        if req.capability == "identify.hints" {
            hints.lock().unwrap().push(req.payload.clone());
        }
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "p".into(), payload: train_robbery_broker(req, &asked) }],
            failures: vec![],
        })
    });
    server
        .within(async {
            let tmp = TempDir::new("scan-assist");
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(lib.join("Heat (1995)")).unwrap();
            std::fs::write(lib.join("Heat (1995)/Heat.1995.1080p.BluRay.mkv"), b"x").unwrap();
            std::fs::write(lib.join("TheGreatTrainRobbery_512kb.mp4"), b"x").unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            Movies::default().scan_library_with(&cfg).await.unwrap();

            let hinted = hinted.lock().unwrap().clone();
            assert_eq!(hinted.len(), 1, "{hinted:?}");
            assert_eq!(hinted[0]["items"].as_array().unwrap().len(), 2, "{hinted:?}");
            let questions = questions.lock().unwrap().clone();
            assert_eq!(questions.len(), 1, "{questions:?}");
            assert!(questions[0].contains("TheGreatTrainRobbery_512kb.mp4"), "{}", questions[0]);

            // The assistant's answer, held to the catalogue, names the film.
            let films = Movies::default().movies.list().await.unwrap();
            let gtr = films.iter().find(|m| m.file_path.as_deref() == Some("TheGreatTrainRobbery_512kb.mp4")).unwrap();
            assert_eq!((gtr.about.title.as_str(), gtr.about.year), ("The Great Train Robbery", Some(1903)), "{gtr:?}");
            assert_eq!(gtr.about.external_ids.get("tmdb").map(String::as_str), Some("5698"), "{gtr:?}");
        })
        .await;
}

#[tokio::test]
async fn a_requested_film_the_catalogue_couldnt_be_asked_about_says_why_in_history() {
    let server = FakeServer::start().await;
    server.answer_broker(|req| match palantarr_manager::testing::quality(req) {
        Some(q) => Ok(q),
        None => Err("not granted catalogue.lookup".into()),
    });
    server
        .within(async {
            let plugin = Movies::default();
            plugin.request(ItemRef::new("movie", "5698")).await.unwrap();
            let failed: Vec<_> =
                plugin.list_history().await.unwrap().into_iter().filter(|h| h.event_type == "failed").collect();
            let why = failed
                .iter()
                .find(|h| h.title == "5698" && h.details.as_deref().unwrap_or_default().contains("catalogue"));
            let said = why.and_then(|h| h.details.clone()).unwrap_or_default();
            assert!(said.contains("not granted catalogue.lookup"), "{failed:?}");
        })
        .await;
}

#[tokio::test]
async fn a_library_folder_that_cant_be_read_is_a_failure_of_the_scan() {
    FakeServer::serving(async {
        let tmp = TempDir::new("scan-unreadable");
        let lib = tmp.path().join("library");
        for film in ["Arrival (2016)/Arrival.2016.1080p.mkv", "Locked (2001)/Locked.2001.1080p.mkv"] {
            let p = lib.join(film);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"video").unwrap();
        }
        let cfg = MoviesConfig {
            library_root: lib.to_string_lossy().into_owned(),
            downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
            recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
            ..MoviesConfig::default()
        };
        let _locked = palantarr_manager::testing::Unreadable::dir(&lib.join("Locked (2001)"));
        let summary = Movies::default().scan_library_with(&cfg).await.unwrap();
        assert_eq!(summary.scanned_files, 1, "{summary:?}");
        assert_eq!(summary.failures.len(), 1, "{summary:?}");
        assert!(summary.failures[0].contains("Locked (2001)"), "{summary:?}");
    })
    .await;
}

#[tokio::test]
async fn a_download_that_reads_as_another_film_waits_for_a_person_until_they_pick() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("import-held");
            let (lib, dl) = (tmp.path().join("library"), tmp.path().join("downloads"));
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(&dl).unwrap();
            let cfg = MoviesConfig {
                library_root: lib.to_string_lossy().into_owned(),
                downloads_root: dl.to_string_lossy().into_owned(),
                ..MoviesConfig::default()
            };
            let plugin = Movies::default();
            let rec = MovieRecord {
                id: "heat".into(),
                about: Described { title: "Heat".into(), year: Some(1995), ..Default::default() },
                status: "downloading".into(),
                monitored: true,
                ..Default::default()
            };
            plugin.movies.put(&rec).await.unwrap();
            let file = dl.join("Toy.Story.1995.1080p.BluRay.mkv");
            std::fs::write(&file, b"video").unwrap();
            let d = Download {
                id: "1".into(),
                title: "Toy.Story.1995.1080p.BluRay".into(),
                status: "completed".into(),
                progress: 100.0,
                media_type: Some("movie".into()),
                item_id: Some("heat".into()),
                path: Some(file.to_string_lossy().into_owned()),
                ..Default::default()
            };

            // Fetched as Heat, it reads as Toy Story: held, not imported.
            assert!(plugin.import_finished(&cfg, &d).await.unwrap().is_none());
            assert!(file.exists());
            assert_eq!(plugin.movies.get("heat").await.unwrap().unwrap().status, "downloading");
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!(review.importer, "palantarr-movies");
            assert!(review.asks.contains("reads as Toy Story"), "{review:?}");
            assert!(review.candidates.iter().any(|c| c.title == "Heat"), "{review:?}");
            let history = plugin.list_history().await.unwrap();
            assert_eq!(history[0].event_type, "held", "{history:?}");

            // A person's pick is imported as it.
            let picked =
                Download { identified: review.candidates.into_iter().find(|c| c.title == "Heat"), item_id: None, ..d };
            let film = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!((film.id.as_str(), film.status.as_str()), ("heat", "owned"));
            assert!(reviewed.lock().unwrap().is_empty(), "asked once");
        })
        .await;
}

#[tokio::test]
async fn a_new_library_file_it_isnt_sure_of_waits_for_a_person_once_until_they_pick() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("scan-held");
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(&lib).unwrap();
            // A bare name says too little; a year makes it sure enough.
            let unsure = lib.join("Alpha.mkv");
            std::fs::write(&unsure, b"video").unwrap();
            std::fs::write(lib.join("Beta (2002).mkv"), b"video").unwrap();
            let cfg = MoviesConfig { library_root: lib.to_string_lossy().into_owned(), ..MoviesConfig::default() };
            let plugin = Movies::default();

            let summary = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((summary.scanned_files, summary.held, summary.total), (2, 1, 1), "{summary:?}");
            assert!(summary.outcome(&Movies::SCANNING).message.contains("1 waiting for a person"), "{summary:?}");
            let review = reviewed.lock().unwrap().remove(0);
            assert_eq!(
                (review.importer.as_str(), review.path.as_str()),
                ("palantarr-movies", unsure.to_str().unwrap())
            );
            assert!(review.asks.contains("not sure it's Alpha"), "{review:?}");
            assert_eq!(plugin.list_history().await.unwrap()[0].event_type, "held");

            // Waiting, it isn't asked about again.
            let again = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((again.held, again.total), (1, 1), "{again:?}");
            assert!(reviewed.lock().unwrap().is_empty());

            // A person's pick files it where an import would, nothing lost.
            let picked = Download {
                id: "inbox-1".into(),
                title: "Alpha.mkv".into(),
                status: "completed".into(),
                media_type: Some("movie".into()),
                path: review.path.clone().into(),
                identified: review.candidates.into_iter().find(|c| c.title == "Alpha"),
                ..Default::default()
            };
            let film = plugin.import_finished(&cfg, &picked).await.unwrap().unwrap();
            assert_eq!(film.about.title, "Alpha");
            let filed = lib.join(film.file_path.as_deref().unwrap());
            assert_eq!(std::fs::read(&filed).unwrap(), b"video");
            assert!(!unsure.exists() || unsure == filed, "no second copy left behind");

            let after = plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!((after.held, after.total), (0, 2), "{after:?}");
            assert!(after.skipped.is_empty() && reviewed.lock().unwrap().is_empty(), "{after:?}");
        })
        .await;
}

#[tokio::test]
async fn with_nobody_to_review_a_new_library_file_it_isnt_sure_of_is_kept() {
    palantarr_manager::testing::with_quality(async {
        let tmp = TempDir::new("scan-unreviewed");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("Alpha.mkv"), b"video").unwrap();
        let cfg = MoviesConfig { library_root: lib.to_string_lossy().into_owned(), ..MoviesConfig::default() };
        let plugin = Movies::default();
        let summary = plugin.scan_library_with(&cfg).await.unwrap();
        assert_eq!((summary.held, summary.total), (0, 1), "{summary:?}");
    })
    .await;
}

#[tokio::test]
async fn its_jobs_are_run_by_id_and_one_it_doesnt_schedule_is_unsupported() {
    use palantarr_sdk::runtime::{Plugin as _, PluginError};
    FakeServer::serving(async {
        let plugin = Movies::default();
        let other = plugin.run_job("search-missing").await;
        assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
        // Nothing wanted: the feed isn't read, and nothing is searched for.
        let synced = plugin.run_job("rss-sync").await.unwrap();
        assert_eq!((synced.ok, synced.message.as_str()), (true, "0 release(s) in the feed, grabbed 0."));
        let searched = plugin.run_job("wanted-search").await.unwrap();
        assert_eq!(searched.message, "Searched 0 wanted/cutoff-unmet movie(s), grabbed 0, skipped 0.");
        let retried = plugin.run_job("search-retry").await.unwrap();
        assert_eq!(retried.message, "Searched 0 wanted/cutoff-unmet movie(s), grabbed 0, skipped 0.", "none due");
        let scanned = plugin.run_job("scan").await.unwrap();
        assert!(scanned.message.starts_with("Scanned 0 "), "{scanned:?}");
    })
    .await;
}

#[tokio::test]
async fn the_app_searches_what_is_wanted_and_a_films_releases_only_for_those_who_manage_plugins() {
    use palantarr_sdk::http::Method::{Get, Post};
    use serde_json::Value;
    use std::sync::{Arc, Mutex};
    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(Vec::<Value>::new()));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        kept.lock().unwrap().push(json!({ "capability": req.capability, "payload": req.payload }));
        Ok(BrokerResponse::default())
    });
    let wanted = MovieRecord {
        id: "heat-1995".into(),
        about: Described { title: "Heat".into(), year: Some(1995), ..Default::default() },
        status: "wanted".into(),
        monitored: true,
        quality_profile: "hd-1080p".into(),
        ..Default::default()
    };
    server.within(async { Movies::default().movies.put(&wanted).await.unwrap() }).await;
    let movies = server.serve(Movies::default()).await;
    let admin = Some("manage_plugins");

    for (method, path) in [(Post, "search-wanted"), (Get, "releases?id=heat-1995"), (Post, "grab")] {
        let r = movies.call(method, &format!("/v1/app/{path}"), Some("browse"), None).await;
        assert_eq!(r.status(), 403, "{path}: {}", r.text());
    }

    // One by its id, else all that's wanted; one not kept is none.
    for (body, searched) in [
        (Some(json!({ "id": "heat-1995" })), 1),
        (Some(json!({ "id": "  " })), 1),
        (None, 1),
        (Some(json!({ "id": "not-kept" })), 0),
    ] {
        let r = movies.call(Post, "/v1/app/search-wanted", admin, body.as_ref()).await;
        assert_eq!(r.status(), 200, "{body:?}: {}", r.text());
        assert_eq!(r.json::<Value>().unwrap()["searched"], searched, "{body:?}");
    }

    asked.lock().unwrap().clear();
    let r = movies.call(Get, "/v1/app/releases?id=heat-1995", admin, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let searched: Vec<_> = asked.lock().unwrap().iter().map(|a| a["capability"].clone()).collect();
    assert_eq!(searched, [json!("indexer.search")]);

    let pick = json!({ "id": "heat-1995", "release": { "title": "Heat.1995.1080p.BluRay.x264-GRP",
        "download_url": "https://idx/heat.nzb", "protocol": "nzb", "size_bytes": 1 } });
    let r = movies.call(Post, "/v1/app/grab", admin, Some(&pick)).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    // No download client answered: not grabbed.
    assert_eq!(r.json::<Value>().unwrap(), json!({ "grabbed": false }));

    let r = movies.call(Post, "/v1/app/nothing", admin, None).await;
    assert_eq!(r.status(), 501, "{}", r.text());
}

#[tokio::test]
async fn a_scanned_film_a_person_monitors_below_its_cutoff_is_upgraded_by_the_wanted_search() {
    use palantarr_manager::testing::{indexer_and_client, release};
    use palantarr_sdk::http::Method::{Get, Post};
    use serde_json::Value;
    let server = FakeServer::start().await;
    let (_, submitted) =
        indexer_and_client(&server, json!([release("The.Matrix.1999.1080p.BluRay.x264-GRP")]), |_| None);
    // As a scan keeps a film: on disk, below the cutoff, unmonitored.
    let scanned = MovieRecord {
        id: "the-matrix-1999".into(),
        about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
        status: "owned".into(),
        quality: Some("HDTV 720p".into()),
        file_path: Some("The Matrix (1999)/The.Matrix.1999.720p.HDTV.mkv".into()),
        ..Default::default()
    };
    server.within(async { Movies::default().movies.put(&scanned).await.unwrap() }).await;
    let search = || server.within(async { Movies::default().search_wanted(None).await.unwrap() });
    assert_eq!(search().await.searched, 0, "unmonitored, it isn't searched for");

    let movies = server.serve(Movies::default()).await;
    let asked = |on: bool| json!({ "id": "the-matrix-1999", "monitored": on });
    let r = movies.call(Post, "/v1/app/monitor", Some("browse"), Some(&asked(true))).await;
    assert_eq!(r.status(), 403, "{}", r.text());
    let state = async |id: &str| {
        movies.call(Get, &format!("/v1/app/monitor?id={id}"), Some("browse"), None).await.json::<Value>().unwrap()
    };
    assert_eq!(state("the-matrix-1999").await, json!({ "kept": true, "monitored": false }));
    assert_eq!(state("not-kept").await, json!({ "kept": false, "monitored": false }));

    let r = movies.call(Post, "/v1/app/monitor", Some("manage_plugins"), Some(&asked(true))).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let said = r.json::<Value>().unwrap();
    assert_eq!(said["monitored"], true);
    assert!(said["message"].as_str().unwrap().starts_with("The Matrix is monitored"), "{said}");
    assert_eq!(state("the-matrix-1999").await["monitored"], true);

    let searched = search().await;
    assert_eq!((searched.searched, searched.grabbed), (1, 1));
    assert_eq!(*submitted.lock().unwrap(), ["The.Matrix.1999.1080p.BluRay.x264-GRP"]);
    let film = server.within(async { Movies::default().movies.get("the-matrix-1999").await.unwrap().unwrap() }).await;
    assert_eq!((film.monitored, film.status.as_str()), (true, "downloading"));
}

// --- Art ---

/// A JPEG's first bytes, and a few more.
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 a tiny poster";

fn library_config(tmp: &TempDir) -> MoviesConfig {
    let lib = tmp.path().join("library");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(tmp.path().join("downloads")).unwrap();
    MoviesConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
        recycle_dir: tmp.path().join("recycle").to_string_lossy().into_owned(),
        ..MoviesConfig::default()
    }
}

#[tokio::test]
async fn a_scanned_films_poster_beside_it_is_its_image_streamed_from_there() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("art-scan");
            let cfg = library_config(&tmp);
            let dir = Path::new(&cfg.library_root).join("Arrival (2016)");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Arrival (2016).mkv"), b"video").unwrap();
            std::fs::write(dir.join("poster.jpg"), JPEG).unwrap();

            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let items = plugin.library(LibraryQuery::default()).await.unwrap();
            assert_eq!(items[0].image.as_deref(), Some("plugin-image:art/Arrival (2016)/poster.jpg"));
            let img = palantarr_manager::art::served(&cfg.library_root, "art/Arrival (2016)/poster.jpg")
                .await
                .unwrap()
                .unwrap();
            assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", JPEG));
        })
        .await;
}

#[tokio::test]
async fn a_film_without_art_beside_it_has_no_image_for_the_core_to_fill() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("art-none");
            let cfg = library_config(&tmp);
            let dir = Path::new(&cfg.library_root).join("Arrival (2016)");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Arrival (2016).mkv"), b"video").unwrap();
            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            assert_eq!(plugin.library(LibraryQuery::default()).await.unwrap()[0].image, None);
        })
        .await;
}

#[tokio::test]
async fn a_downloads_poster_comes_with_its_film_never_over_one_there() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("art-import");
            let cfg = library_config(&tmp);
            let release = Path::new(&cfg.downloads_root).join("The.Matrix.1999.1080p.BluRay.x265");
            std::fs::create_dir_all(&release).unwrap();
            let file = release.join("The.Matrix.1999.1080p.BluRay.x265.mkv");
            std::fs::write(&file, b"matrix-video-payload").unwrap();
            std::fs::write(release.join("folder.jpg"), JPEG).unwrap();
            let rec = MovieRecord {
                id: "tmdb-603".into(),
                about: Described { title: "The Matrix".into(), year: Some(1999), ..Default::default() },
                status: "downloading".into(),
                monitored: true,
                ..Default::default()
            };
            let plugin = Movies::default();
            let film = plugin.import_file_with(&cfg, &file, rec.clone()).await.unwrap();
            let placed = film.file_path.clone().unwrap();
            let folder = placed.rsplit_once('/').unwrap().0;
            assert_eq!(film.about.art, Some(format!("{folder}/poster.jpg")), "named as its folder's poster");
            let lib = Path::new(&cfg.library_root);
            assert_eq!(std::fs::read(lib.join(folder).join("poster.jpg")).unwrap(), JPEG);
            assert_eq!(film.to_item().image, Some(format!("plugin-image:art/{folder}/poster.jpg")));

            // Someone's own poster stays as it is.
            let theirs = b"\x89PNG\r\n\x1a\n their own";
            std::fs::remove_file(lib.join(folder).join("poster.jpg")).unwrap();
            std::fs::write(lib.join(folder).join("poster.png"), theirs).unwrap();
            std::fs::write(&file, b"matrix-video-payload-again").unwrap();
            let again = plugin.import_file_with(&cfg, &file, film).await.unwrap();
            assert_eq!(again.about.art, Some(format!("{folder}/poster.png")));
            assert_eq!(std::fs::read(lib.join(folder).join("poster.png")).unwrap(), theirs);
            assert!(!lib.join(folder).join("poster.jpg").exists());
        })
        .await;
}

#[tokio::test]
async fn a_films_poster_and_fanart_are_fetched_from_the_artwork_sources_when_its_imported() {
    let server = FakeServer::start().await;
    server.answer_broker(|asked| {
        let payload =
            json!([{ "roles": { "cover": "plugin-image:603/poster", "backdrop": "plugin-image:603/backdrop" } }]);
        Ok(match asked.capability.as_str() {
            "artwork" => {
                BrokerResponse { answers: vec![BrokerAnswer { plugin: "catalogue".into(), payload }], failures: vec![] }
            }
            _ => BrokerResponse::default(),
        })
    });
    let png = b"\x89PNG\r\n\x1a\n a tiny backdrop";
    server.image("catalogue", "603/poster", "image/jpeg", JPEG);
    server.image("catalogue", "603/backdrop", "image/png", png);
    server
        .within(async {
            let tmp = TempDir::new("art-fetch");
            let cfg = library_config(&tmp);
            let file = Path::new(&cfg.downloads_root).join("The.Matrix.1999.1080p.BluRay.x265.mkv");
            std::fs::write(&file, b"matrix-video-payload").unwrap();
            let rec = MovieRecord {
                id: "tmdb-603".into(),
                about: Described {
                    title: "The Matrix".into(),
                    year: Some(1999),
                    external_ids: BTreeMap::from([(palantarr_titles::scheme::TMDB.to_owned(), "603".to_owned())]),
                    ..Default::default()
                },
                status: "downloading".into(),
                monitored: true,
                ..Default::default()
            };
            let film = Movies::default().import_file_with(&cfg, &file, rec).await.unwrap();
            let placed = film.file_path.clone().unwrap();
            let folder = placed.rsplit_once('/').unwrap().0;
            let at = Path::new(&cfg.library_root).join(folder);
            assert_eq!(std::fs::read(at.join("poster.jpg")).unwrap(), JPEG);
            assert_eq!(std::fs::read(at.join("fanart.png")).unwrap(), png);
            assert_eq!(film.about.art, Some(format!("{folder}/poster.jpg")), "its image, beside it");
        })
        .await;
}

/// A film's subtitles: its file's tracks, by language, as its `subtitles`
/// field, and the sidecars named after it among its files and assets,
/// each in the language its name says, for the player to offer.
#[tokio::test]
async fn a_scanned_films_subtitle_tracks_and_sidecars_are_shown_and_served() {
    use palantarr_probe::testing::{mkv, mkv_track};
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("subtitles-scan");
            let cfg = library_config(&tmp);
            let dir = Path::new(&cfg.library_root).join("Sintel (2010)");
            std::fs::create_dir_all(&dir).unwrap();
            let tracks = [
                mkv_track(1, "V_MPEG4/ISO/AVC", None, Some((1920, 818))),
                mkv_track(17, "S_TEXT/UTF8", Some("ger"), None),
                mkv_track(17, "S_TEXT/UTF8", None, None),
            ];
            std::fs::write(dir.join("Sintel (2010).mkv"), mkv(888_000.0, &tracks, false)).unwrap();
            std::fs::write(dir.join("Sintel (2010).en.srt"), b"1\n00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();
            std::fs::write(dir.join("Sintel (2010).nl.forced.srt"), b"1\n00:00:01,000 --> 00:00:02,000\nHoi\n")
                .unwrap();

            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let items = plugin.library(LibraryQuery::default()).await.unwrap();
            assert_eq!(items[0].fields.get("subtitle"), Some(&json!(["ger", "eng"])));
            let files: Vec<&str> = items[0].files.iter().map(|f| f.name.as_str()).collect();
            assert_eq!(
                files,
                [
                    "Sintel (2010)/Sintel (2010).mkv",
                    "Sintel (2010)/Sintel (2010).en.srt",
                    "Sintel (2010)/Sintel (2010).nl.forced.srt"
                ]
            );
            assert_eq!(items[0].asset_types, ["video/x-matroska"], "a sidecar isn't what it plays");

            let assets = palantarr_manager::assets::list(&plugin, &cfg, "movie", &items[0].id).await.unwrap().assets;
            let subs: Vec<_> = assets
                .iter()
                .filter(|a| a.role == palantarr_sdk::AssetRole::Subtitle)
                .map(|a| (a.filename.as_str(), a.language.as_deref()))
                .collect();
            assert_eq!(subs, [("Sintel (2010).en.srt", Some("en")), ("Sintel (2010).nl.forced.srt", Some("nl"))]);
            let served = palantarr_manager::assets::serve(&plugin, &cfg, &assets[1].id, None).await.unwrap();
            assert!(served.bytes.ends_with(b"Hi\n"), "its bytes");

            let movie = Movies::manifest_for().media_types.into_iter().find(|t| t.id == "movie").unwrap();
            assert!(movie.fields.contains(&palantarr_sdk::Field::subtitle()), "declared");
        })
        .await;
}

/// A download's sidecars come with its film, named after it; an upgrade's
/// replaced file's go with it, and a removal's with the film's.
#[tokio::test]
async fn a_downloads_subtitles_come_with_its_film_and_go_with_it() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("subtitles-import");
            let cfg = library_config(&tmp);
            let (lib, recycle) = (Path::new(&cfg.library_root), Path::new(&cfg.recycle_dir));
            let rec = MovieRecord {
                id: "tmdb-45745".into(),
                about: Described { title: "Sintel".into(), year: Some(2010), ..Default::default() },
                status: "downloading".into(),
                monitored: true,
                ..Default::default()
            };
            let release = |name: &str, subs: &[&str]| {
                let dir = Path::new(&cfg.downloads_root).join(name);
                std::fs::create_dir_all(&dir).unwrap();
                for tail in subs {
                    std::fs::write(dir.join(format!("{name}{tail}")), tail.as_bytes()).unwrap();
                }
                let file = dir.join(format!("{name}.mkv"));
                std::fs::write(&file, name.as_bytes()).unwrap();
                file
            };
            let plugin = Movies::default();

            let first = release("Sintel.2010.720p.WEB-DL.x264-GRP", &[".en.srt", ".de.forced.srt"]);
            let had = plugin.import_file_with(&cfg, &first, rec).await.unwrap();
            let placed = had.file_path.clone().unwrap();
            let stem = placed.strip_suffix(".mkv").unwrap().to_owned();
            assert_eq!(had.sidecars, [format!("{stem}.de.forced.srt"), format!("{stem}.en.srt")]);
            assert_eq!(std::fs::read(lib.join(format!("{stem}.en.srt"))).unwrap(), b".en.srt");
            let files: Vec<String> = had.to_item().files.into_iter().map(|f| f.name).collect();
            assert_eq!(files, [placed.clone(), format!("{stem}.de.forced.srt"), format!("{stem}.en.srt")]);

            let better = release("Sintel.2010.1080p.BluRay.x264-GRP", &[".en.srt"]);
            let now = plugin.import_file_with(&cfg, &better, had).await.unwrap();
            let new_stem = now.file_path.clone().unwrap().strip_suffix(".mkv").unwrap().to_owned();
            assert_ne!(new_stem, stem);
            assert_eq!(now.sidecars, [format!("{new_stem}.en.srt")]);
            for gone in [format!("{stem}.en.srt"), format!("{stem}.de.forced.srt")] {
                assert!(!lib.join(&gone).exists(), "{gone} is left with the film it was for gone");
                assert!(recycle.join(&gone).is_file(), "{gone} isn't recycled");
            }

            plugin.remove_with(&cfg, &now.id, true).await.unwrap();
            assert!(!lib.join(format!("{new_stem}.en.srt")).exists(), "left behind by its film");
            assert!(recycle.join(format!("{new_stem}.en.srt")).is_file());
        })
        .await;
}

#[tokio::test]
async fn a_scanned_disc_is_one_film_opened_as_a_disc_and_removed_whole() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("disc-scan");
            let cfg = library_config(&tmp);
            let lib = Path::new(&cfg.library_root);
            let folder = lib.join("Sintel (2010)/BDMV");
            std::fs::create_dir_all(folder.join("STREAM")).unwrap();
            std::fs::write(folder.join("index.bdmv"), b"INDX").unwrap();
            std::fs::write(folder.join("STREAM/00000.m2ts"), b"0123456789").unwrap();
            std::fs::write(folder.join("STREAM/00001.m2ts"), b"0123456789").unwrap();
            std::fs::write(lib.join("Charge (2022).iso"), b"disc").unwrap();

            let plugin = Movies::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let mut items = plugin.library(LibraryQuery::default()).await.unwrap();
            items.sort_by(|a, b| a.title.cmp(&b.title));
            let [charge, sintel] = &items[..] else { panic!("{items:?}") };
            assert_eq!((charge.title.as_str(), sintel.title.as_str()), ("Charge", "Sintel"));
            for film in [charge, sintel] {
                assert_eq!(film.asset_types, [palantarr_sdk::content_types::VIDEO_DISC], "{}", film.title);
            }
            assert_eq!(sintel.files[0].name, "Sintel (2010)/BDMV/index.bdmv");
            assert_eq!(sintel.files[0].size_bytes, Some(24), "all of its folder");

            let assets =
                async |id: &str| palantarr_manager::assets::list(&plugin, &cfg, "movie", id).await.unwrap().assets;
            assert!(assets(&sintel.id).await.is_empty(), "no one file to download");
            let image = &assets(&charge.id).await[0];
            assert_eq!(image.content_type, palantarr_sdk::content_types::VIDEO_DISC);
            assert_eq!(image.role, palantarr_sdk::AssetRole::Primary);

            let files = [sintel.files[0].name.clone()];
            palantarr_manager::testing::recycle(&cfg.library_root, &cfg.recycle_dir, &files).await.unwrap();
            assert!(!folder.exists());
            assert!(Path::new(&cfg.recycle_dir).join("Sintel (2010)/BDMV/STREAM/00001.m2ts").is_file());
        })
        .await;
}

/// A library root that's no folder, or whose volume isn't there: the scan
/// says so, as the Doctor does, and files nothing in it. One not made yet
/// is made.
#[tokio::test]
async fn a_scan_says_its_library_root_isnt_a_folder() {
    FakeServer::serving(async {
        let tmp = TempDir::new("movies-no-folder");
        let root = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
        std::fs::write(tmp.path().join("a-file"), b"").unwrap();
        let unmounted = format!("/palantarr-unmounted-{}/library/movies", std::process::id());
        let at = |library_root: String| MoviesConfig {
            library_root,
            downloads_root: root("downloads"),
            recycle_dir: root("recycle"),
            ..MoviesConfig::default()
        };
        for (library, why) in [(root("a-file"), "isn't a folder"), (unmounted, "is its volume mounted?")] {
            let cfg = at(library);
            let said = Movies::default().scan_library_with(&cfg).await.unwrap();
            assert!(said.failures.iter().any(|f| f.contains(why) && f.contains(&cfg.library_root)), "{said:?}");
            let check = cfg.check().await;
            assert!(!check.ok && check.message.contains(why), "{}", check.message);
        }
        let said = Movies::default().scan_library_with(&at(root("library"))).await.unwrap();
        assert!(said.failures.is_empty() && tmp.path().join("library").is_dir(), "{said:?}");
    })
    .await;
}
