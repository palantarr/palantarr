//! The Blender Foundation's open movies (CC-BY), in their official files.
//!
//! An upgrade: Sintel's trailer, requested in a standard-definition
//! profile, is fetched at 480p from a local directory of Blender's files
//! (720p and 1080p beside it) by palantarr's HTTP downloader and imported.
//! The profile raised to 1080p, the 480p is below its cutoff, and the
//! search takes the 1080p, imported in the 480p's place, which is
//! recycled. The trailer, not the film: Blender's films run to hundreds of
//! megabytes a resolution (most now zipped), their trailers' to a few, in
//! the same official resolutions.
//!
//! A library of them in the shapes people leave: no byte of it lost through
//! scans, an upgrade by the real downloader, Movies killed midway, a worse
//! copy, and a recycle folder that can't be written to.
//!
//! Sintel's subtitle tracks: the official 1080p Matroska carries ten,
//! each tagged with its language, which its headers (its first MiB, all
//! that's fetched of 1.1 GB) say to the probe.
//!
//! Its 4K, by its headers too: wider than it's high, and still 2160p.

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use std::{path::Path, time::Duration};

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{SINTEL_4K_HEAD, SINTEL_1080P_HEAD, SINTEL_TRAILER, fetch, fetch_head},
    serve_listing,
};
use palantarr_manager::testing::ledger::Ledger;
use palantarr_sdk::testing::{TempDir, Upstream, eventually_within};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The films' profile: at first standard definition alone, then raised to
/// take 480p to 1080p, upgrading until 1080p.
fn profiles(raised: bool) -> Value {
    let (allowed, cutoff) = if raised { ("480p, 720p, 1080p", "1080p") } else { ("480p", "480p") };
    json!([{ "id": "films", "name": "Films", "mediaTypes": "movie", "allowed": allowed, "cutoff": cutoff }])
}

/// Movies, with the quality plugin's profile ([`profiles`]), the HTTP
/// downloader, and Blender's listing as an indexer of films; Movies' id.
async fn mount_movies(stack: &mut TestStack, root: &Path, blender: &Upstream) -> String {
    let at = |dir: &str| root.join(dir).to_string_lossy().into_owned();
    stack.mount("palantarr-quality", json!({ "profiles": profiles(false) })).await;
    stack.mount("palantarr-http-download", json!({ "downloadDir": at("downloads") })).await;
    let source = json!([{
        "name": "Blender", "url": format!("{}/trailer/", blender.url()), "media_type": "movie", "library": false,
    }]);
    stack.mount("palantarr-http-directory", json!({ "sources": source })).await;
    let folders =
        json!({ "libraryRoot": at("library"), "downloadsRoot": at("downloads"), "recycleDir": at("recycle") });
    stack.mount("palantarr-movies", folders).await
}

/// Movies' film, as its library has it, once `done` says it's so.
async fn film_once(stack: &TestStack, movies: &str, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let film = || async { stack.call(movies, "library", json!({})).await.unwrap()[0].clone() };
    let held = eventually_within(Duration::from_secs(120), Duration::from_secs(1), film, &done).await;
    let logs =
        ["palantarr-http-directory", "palantarr-http-download", movies].map(|p| format!("{p}:\n{}", stack.logs(p)));
    assert!(done(&held), "{what}: not in time: {held}\n{}", logs.join("\n"));
    held
}

#[tokio::test]
async fn a_film_below_a_raised_cutoff_is_upgraded_to_the_better_official_file() {
    let mut files = vec![];
    for (name, f) in &SINTEL_TRAILER {
        files.push((*name, std::fs::read(fetch(f).await).unwrap()));
    }
    let blender = serve_listing("trailer", files.clone()).await;
    let fetched = |name: &str| blender.asked().iter().filter(|a| a.is("GET", &format!("/trailer/{name}"))).count();
    let root = TempDir::new("open-movies");
    let library = root.path().join("library");
    let mut stack = TestStack::start().await;
    let movies = mount_movies(&mut stack, root.path(), &blender).await;

    // Requested by name (there's no catalogue): only the 480p is allowed.
    let asked = json!({ "media_type": "movie", "item_id": "Sintel Trailer" });
    let outcome = stack.call(&movies, "request", asked).await.unwrap_or_else(|e| panic!("requesting: {e}"));
    assert_eq!(outcome["status"], "downloading", "{outcome}");
    let first = film_once(&stack, &movies, "the 480p imported", |f| f["available"] == true).await;
    assert_eq!(
        (first["fields"]["resolution"].as_str(), first["fields"]["status"].as_str()),
        (Some("480p"), Some("owned"))
    );
    let (_, sd) = &files[0];
    let sd_file = library.join(first["fields"]["file_path"].as_str().expect("its file"));
    assert_eq!(std::fs::read(&sd_file).unwrap(), *sd, "{}", sd_file.display());

    // The profile raised: below its cutoff, by its file's headers.
    stack.configure("palantarr-quality", json!({ "profiles": profiles(true) })).await;
    let short = || async {
        stack.run_job(&movies, "scan").await;
        stack.call(&movies, "library", json!({})).await.unwrap()[0].clone()
    };
    let unmet = |f: &Value| f["fields"]["status"] == "cutoff_unmet";
    let judged = eventually_within(Duration::from_secs(60), Duration::from_secs(1), short, unmet).await;
    assert!(unmet(&judged), "below the raised cutoff: {judged}");

    // The search takes the 1080p, imported in the 480p's place.
    let searched = stack.run_job(&movies, "wanted-search").await;
    assert_eq!(searched["ok"], true, "{searched}");
    let after = film_once(&stack, &movies, "the 1080p imported", |f| f["fields"]["resolution"] == "1080p").await;
    assert_eq!(after["fields"]["status"], "owned", "{after}");
    let (_, hd) = &files[2];
    assert_eq!(after["fields"]["size_bytes"], hd.len(), "{after}");
    let hd_file = library.join(after["fields"]["file_path"].as_str().expect("its file"));
    assert_sha256(&hd_file, SINTEL_TRAILER[2].1.sha256);
    assert_eq!([files[0].0, files[1].0, files[2].0].map(fetched), [1, 0, 1], "each taken fetched once, the 720p never");
    assert!(!sd_file.exists(), "the 480p replaced");
    let recycled = palantarr_file_ops::fs::files_under(&root.path().join("recycle"), usize::MAX);
    assert!(recycled.iter().any(|f| std::fs::read(f).is_ok_and(|b| b == *sd)), "the 480p recycled: {recycled:?}");
}

/// The library's folders, holding the open films as people leave them: a
/// film twice, one badly named, sidecars beside them, one still being
/// written, one that can't be changed.
async fn make_messy(library: &Path) {
    let mut trailer = vec![];
    for (_, f) in &SINTEL_TRAILER {
        trailer.push(std::fs::read(fetch(f).await).unwrap());
    }
    let head = std::fs::read(fetch_head(&SINTEL_1080P_HEAD).await).unwrap();
    let put = |at: &str, bytes: &[u8]| {
        let at = library.join(at);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
    };
    put("Sintel Trailer/sintel_trailer-480p.mp4", &trailer[0]);
    put("Sintel Trailer/sintel_trailer-480p.en.srt", b"1\n00:00:01,000 --> 00:00:02,000\nWho goes there?\n");
    put("Sintel Trailer/SINTEL SINTEL_TRAILER 480p (copy).mp4", &trailer[0]);
    put("new folder (2)/VTS_01_1.mp4", &trailer[1]);
    put("Sintel (2010)/Sintel.2010.1080p.mkv", &head);
    put("Sintel (2010)/movie.nfo", b"<movie><title>Sintel</title><year>2010</year></movie>");
    put("Sintel (2010)/Sintel.2010.2160p.mkv.part", &head[..head.len() / 2]);
    let kept = library.join("Sintel (2010)/Sintel.2010.1080p.mkv");
    let mut mode = std::fs::metadata(&kept).unwrap().permissions();
    mode.set_readonly(true);
    std::fs::set_permissions(kept, mode).unwrap();
}

/// Movies' scan, twice: nothing lost, and nothing changed by the second.
async fn scan_settles(stack: &TestStack, movies: &str, ledger: &mut Ledger, after: &str) {
    let mut seen = vec![];
    for _ in 0..2 {
        let said = stack.run_job(movies, "scan").await;
        assert_eq!(said["ok"], true, "{after}: {said}\n{}", stack.logs(movies));
        ledger.check().await.unwrap_or_else(|why| panic!("{after}: {why}\n{}", stack.logs(movies)));
        seen.push((ledger.now().await, stack.call(movies, "library", json!({})).await.unwrap()));
    }
    assert_eq!(seen[0], seen[1], "{after}: a second scan changed something");
}

#[tokio::test]
async fn a_messy_library_of_open_films_loses_no_byte() {
    let hd = std::fs::read(fetch(&SINTEL_TRAILER[2].1).await).unwrap();
    let sd = std::fs::read(fetch(&SINTEL_TRAILER[0].1).await).unwrap();
    let blender = serve_listing("trailer", vec![(SINTEL_TRAILER[2].0, hd.clone())]).await;
    let root = TempDir::new("messy-movies");
    let (library, recycle) = (root.path().join("library"), root.path().join("recycle"));
    make_messy(&library).await;
    let mut ledger = Ledger::new(&library, &recycle);
    ledger.check().await.unwrap();
    let mut stack = TestStack::start().await;
    let movies = mount_movies(&mut stack, root.path(), &blender).await;
    stack.configure("palantarr-quality", json!({ "profiles": profiles(true) })).await;
    scan_settles(&stack, &movies, &mut ledger, "the messy library").await;

    // The trailer, here already and below its cutoff, monitored: its 1080p
    // fetched, Movies killed as it's handed over and started again, and
    // nowhere to recycle the old one to.
    std::fs::write(&recycle, "a file, not a folder").unwrap();
    let monitored = json!({ "id": "sintel-trailer", "monitored": true });
    let (status, said) = stack.post_json(&format!("plugins/{movies}/app/monitor"), monitored).await;
    assert_eq!(status, 200, "{said}");
    let search = stack.http.post(format!("{}/api/v1/jobs/{movies}/wanted-search/run", stack.ui));
    let search = tokio::spawn(search.json(&json!({})).send());
    let submitted =
        || async { blender.asked().iter().any(|a| a.is("GET", &format!("/trailer/{}", SINTEL_TRAILER[2].0))) };
    let (within, every) = (Duration::from_secs(120), Duration::from_millis(5));
    assert!(eventually_within(within, every, submitted, |s| *s).await, "fetched\n{}", stack.logs(&movies));
    stack.restart(&movies).await;
    let _ = search.await.unwrap();
    let holds = |bytes: &[u8]| {
        palantarr_file_ops::fs::files_under(&library, usize::MAX).iter().any(|f| std::fs::read(f).unwrap() == bytes)
    };
    let upgraded = || async {
        stack.run_job(&movies, "scan").await;
        holds(&hd)
    };
    assert!(eventually_within(within, Duration::from_secs(1), upgraded, |u| *u).await, "{}", stack.logs(&movies));
    std::fs::remove_file(&recycle).unwrap();
    ledger.check().await.unwrap_or_else(|why| panic!("nowhere to recycle to: {why}"));
    assert!(holds(&sd), "the 480p stays");
    scan_settles(&stack, &movies, &mut ledger, "killed midway").await;

    // The 480p again, waiting: it doesn't take the 1080p's place.
    std::fs::write(root.path().join("downloads/Sintel.Trailer.480p.mp4"), &sd).unwrap();
    scan_settles(&stack, &movies, &mut ledger, "a worse copy").await;
    assert!(holds(&hd), "the 1080p stays");
}

#[tokio::test]
async fn sintels_subtitle_tracks_are_probed_with_their_languages() {
    let head = fetch_head(&SINTEL_1080P_HEAD).await;
    let probe = palantarr_probe::probe(&head).unwrap().read().expect("read as Matroska");

    let video: Vec<_> = probe.streams.iter().filter(|s| s.kind == palantarr_probe::Kind::Video).collect();
    assert_eq!(video.len(), 1, "{probe:?}");
    assert_eq!((video[0].width, video[0].height), (Some(1920), Some(818)), "{probe:?}");
    let subtitles: Vec<Option<&str>> = probe
        .streams
        .iter()
        .filter(|s| s.kind == palantarr_probe::Kind::Subtitle)
        .map(|s| s.language.as_deref())
        .collect();
    let languages = ["ger", "eng", "spa", "fre", "ita", "dut", "pol", "por", "rus", "vie"];
    assert_eq!(subtitles, languages.map(Some), "{probe:?}");
}

#[tokio::test]
async fn sintels_4k_is_2160p_by_its_name_and_by_its_picture() {
    use palantarr_titles::quality::{Resolution, resolution_of_size};
    let probe = palantarr_probe::probe(&fetch_head(&SINTEL_4K_HEAD).await).unwrap().read().expect("read as Matroska");
    let video = probe.streams.iter().find(|s| s.kind == palantarr_probe::Kind::Video).expect("a picture");
    let size = video.width.zip(video.height).expect("its size");
    assert_eq!((size, resolution_of_size(size)), ((4096, 1744), Some(Resolution::P2160)));
    assert_eq!(palantarr_titles::quality::label_of("Sintel.2010.4k.mkv"), "2160p");
}

fn assert_sha256(path: &Path, sha256: &str) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(hex::encode(Sha256::digest(&bytes)), sha256, "{}", path.display());
}
