//! A season partly held: Pioneer One (CC), the series and its episodes from
//! TVDB through a Sonarr that holds it, imported into TV, with its first
//! two episodes on disk. TV shows the season so (2 of its 6, the rest
//! wanted), and its search, from a local directory of VODO's releases (all
//! six, as the Internet Archive keeps them), grabs only the four missing,
//! each fetched once by palantarr's HTTP downloader and filed in the
//! season's folder; the two held are never fetched.
//!
//! Each episode is its file's first MiB (`fixtures::Head`): its Matroska
//! headers, all the probe reads; the whole files run to over a GB each.

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use std::time::Duration;

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{PIONEER_ONE, fetch_head},
    seed, serve_listing,
};
use palantarr_sdk::testing::{TempDir, eventually_within};
use serde_json::{Value, json};

/// Those on disk at the start: the first two.
const HELD: usize = 2;

/// Pioneer One's TVDB id.
const PIONEER_ONE_ID: u32 = 170551;

#[tokio::test]
async fn a_partly_held_season_fetches_only_its_missing_episodes() {
    let mut files = vec![];
    for (name, h) in &PIONEER_ONE {
        files.push((*name, std::fs::read(fetch_head(h).await).unwrap()));
    }
    let vodo = serve_listing("vodo", files.clone()).await;
    let fetched = |name: &str| vodo.asked().iter().filter(|a| a.is("GET", &format!("/vodo/{name}"))).count();
    let root = TempDir::new("partial-season");
    let library = root.path().join("library");
    let season = library.join("Pioneer One (2010)/Season 01");
    std::fs::create_dir_all(&season).unwrap();
    for (name, bytes) in &files[..HELD] {
        std::fs::write(season.join(name), bytes).unwrap();
    }

    let up = seed::sonarr_with(PIONEER_ONE_ID, 5).await;
    let mut stack = TestStack::start().await;
    let tv = mount_tv(&mut stack, root.path(), &up, &format!("{}/vodo/", vodo.url())).await;
    let (status, report) = stack.post_json("plugins/palantarr-tv/app/import", json!({})).await;
    assert_eq!(status, 200, "importing: {report}");

    // Scanned: two of season 1's six on disk, the other four wanted.
    stack.run_job(&tv, "scan").await;
    let series = only_series(&stack, &tv).await;
    assert_eq!(series["fields"]["episodes_have"], HELD, "{series}");
    assert_eq!(series["fields"]["missing_episodes"], PIONEER_ONE.len() - HELD, "{series}");
    let s1 = season_one(&series);
    assert_eq!(s1["label"], "Season 1 (2/6)", "{s1}");
    assert_eq!(s1["available"], false, "{s1}");
    let on_hand: Vec<Value> = episodes(s1).map(|e| json!([e["id"], e["available"]])).collect();
    let expected: Vec<Value> = (1..=PIONEER_ONE.len()).map(|e| json!([format!("s1e{e}"), e <= HELD])).collect();
    assert_eq!(on_hand, expected, "{s1}");
    let mut wanted = episodes(s1).filter(|e| e["available"] == false);
    assert!(wanted.all(|e| !e["label"].as_str().unwrap().ends_with("(unmonitored)")), "wanted: {s1}");

    // The search takes the four missing, imported as they finish.
    let searched = stack.run_job(&tv, "search-missing").await;
    assert_eq!(searched["ok"], true, "{searched}");
    let all = |s: &Value| s["fields"]["episodes_have"] == PIONEER_ONE.len();
    let series = || async { only_series(&stack, &tv).await };
    let done = eventually_within(Duration::from_secs(120), Duration::from_secs(1), series, all).await;
    let logs = ["palantarr-http-directory", "palantarr-http-download", &tv].map(|p| format!("{p}:\n{}", stack.logs(p)));
    assert!(all(&done), "not all imported in time: {done}\n{}", logs.join("\n"));
    assert_eq!(season_one(&done)["label"], "Season 1 (6/6)", "{done}");

    let counts: Vec<usize> = files.iter().map(|(name, _)| fetched(name)).collect();
    assert_eq!(counts, [0, 0, 1, 1, 1, 1], "only the missing fetched, each once");
    for (i, (name, bytes)) in files.iter().enumerate() {
        let part = format!("s1e{}", i + 1);
        let file = done["files"].as_array().unwrap().iter().find(|f| f["parts"] == json!([part])).expect(&part);
        let path = file["name"].as_str().unwrap();
        if i < HELD {
            assert_eq!(path, format!("Pioneer One (2010)/Season 01/{name}"), "held where it was: {file}");
        } else {
            assert!(path.starts_with("Pioneer One (2010)/Season 01/"), "in the season's folder: {file}");
        }
        assert_eq!(std::fs::read(library.join(path)).unwrap(), *bytes, "{path}");
    }
}

/// TV, with the quality plugin's one profile for series (720p), the HTTP
/// downloader, the directory at `listing` as an indexer of series, and a
/// Sonarr `up` to import from; TV's id.
async fn mount_tv(stack: &mut TestStack, root: &std::path::Path, up: &seed::Seeded, listing: &str) -> String {
    let at = |dir: &str| root.join(dir).to_string_lossy().into_owned();
    let profile =
        json!([{ "id": "episodes", "name": "Episodes", "mediaTypes": "series", "allowed": "720p", "cutoff": "720p" }]);
    stack.mount("sonarr-integration", json!({ "url": up.url(), "apiKey": up.secret })).await;
    stack.mount("palantarr-quality", json!({ "profiles": profile })).await;
    stack.mount("palantarr-http-download", json!({ "downloadDir": at("downloads") })).await;
    let source = json!([{ "name": "VODO", "url": listing, "media_type": "series", "library": false }]);
    stack.mount("palantarr-http-directory", json!({ "sources": source })).await;
    let folders =
        json!({ "libraryRoot": at("library"), "downloadsRoot": at("downloads"), "recycleDir": at("recycle") });
    stack.mount("palantarr-tv", folders).await
}

/// TV's one series, as its library has it.
async fn only_series(stack: &TestStack, tv: &str) -> Value {
    let library = stack.call(tv, "library", json!({})).await.unwrap();
    assert_eq!(library.as_array().map(Vec::len), Some(1), "{library}");
    library[0].clone()
}

fn season_one(series: &Value) -> &Value {
    series["parts"].as_array().unwrap().iter().find(|p| p["id"] == "s1").unwrap_or_else(|| panic!("{series}"))
}

fn episodes(season: &Value) -> impl Iterator<Item = &Value> {
    season["parts"].as_array().unwrap().iter()
}
