//! A library that stops answering while it's scanned: a share whose machine
//! went away.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use palantarr_manager::Scans;
use palantarr_plugin_palantarr_games::{Games, GamesConfig};
use palantarr_sdk::{
    answering::{Patience, answers},
    testing::{COMES_IN, FakeServer, TempDir, eventually},
};

/// Whether its machine is back.
static BACK: AtomicBool = AtomicBool::new(false);

/// Its folder answers once, and then no more until it's [`BACK`]: a listing
/// of it neither ends nor fails.
fn silent() -> Patience {
    static GONE: AtomicBool = AtomicBool::new(false);
    let ask = |_: &std::path::Path| {
        if GONE.swap(true, Ordering::SeqCst) {
            while !BACK.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    Patience { every: Duration::from_millis(20), at_most: Duration::from_millis(100), ask }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_library_that_stops_answering_loses_nothing_and_the_scan_says_so() {
    let server = FakeServer::start().await;
    // What the scan is at when the library goes: long enough that it's asked.
    server.answer_broker(|_| {
        std::thread::sleep(Duration::from_millis(500));
        Ok(Default::default())
    });
    server
        .within(async {
            let tmp = TempDir::new("games-answering");
            let root = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
            let cfg = GamesConfig { library_root: root("lib"), downloads_root: root("down"), ..GamesConfig::default() };
            let file = tmp.path().join("lib/snes/Orbit Racer.sfc");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"kept").unwrap();
            let plugin = Games::default();
            plugin.scan_library_with(&cfg).await.unwrap();
            let kept = plugin.games.list().await.unwrap();
            assert_eq!(kept.len(), 1);

            // One gone, were it asked; and one to look up.
            std::fs::remove_file(&file).unwrap();
            std::fs::write(tmp.path().join("lib/snes/Moon Digger.sfc"), b"new").unwrap();
            let said = plugin.scan_library_within(&cfg, silent()).await.unwrap();
            assert!(said.failures.iter().any(|f| f.contains("lib isn't answering")), "{said:?}");
            assert_eq!(plugin.games.list().await.unwrap(), kept, "as it was, none of it missing");

            // Scanned while it's known not to answer: said at once.
            let again = plugin.scan_library_with(&cfg).await.unwrap();
            assert!(again.failures[0].contains("isn't answering"), "{again:?}");

            // It answers again: what's gone is gone, what's new is there.
            BACK.store(true, Ordering::SeqCst);
            let lib = tmp.path().join("lib");
            assert!(eventually(|| answers(&lib, COMES_IN), Result::is_ok).await.is_ok());
            plugin.scan_library_with(&cfg).await.unwrap();
            let games = plugin.games.list().await.unwrap();
            let mut now: Vec<_> = games.iter().map(|g| (g.about.title.as_str(), g.status.as_str())).collect();
            now.sort_unstable();
            assert_eq!(now, [("Moon Digger", "owned"), ("Orbit Racer", "missing")]);
        })
        .await;
}
