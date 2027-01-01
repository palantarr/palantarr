//! A device's server keeping a copy of the server it follows: the listing
//! and calendar as last seen, items kept offline with their art beside
//! them, thumbnails of art for titles not held, and what's available from
//! here once the server can't be reached. Two real servers.

#![allow(clippy::unwrap_used)]

mod common;

use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::Duration,
};

use common::{
    Server,
    followed::{FILM, Film, Followed, POSTER, Vault, device, device_of_one_who_may, get, keep, kept},
};
use palantarr_sdk::{
    AssetRole, MediaAsset, service,
    testing::{TempDir, cut_off},
    under_way::CUT_OFF,
};
use palantarr_server::{follow, offline};
use reqwest::StatusCode;
use serde_json::{Value, json};

/// The library's rows: (title, available).
async fn rows(device: &str, query: &str) -> Vec<(String, bool)> {
    let page = get(&format!("{device}/api/v1/library/page?{query}")).await;
    assert_eq!(page["available_here"], true, "a copy's page says what available means: {page}");
    page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["title"].as_str().unwrap().to_owned(), r["available"].as_bool().unwrap()))
        .collect()
}

fn titled(rows: &[(&str, bool)]) -> Vec<(String, bool)> {
    rows.iter().map(|(t, a)| ((*t).to_owned(), *a)).collect()
}

#[tokio::test]
async fn a_kept_item_plays_with_the_server_unreachable() {
    let tmp = TempDir::new("offline-plays");
    let mut followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);

    let line = keep(&dev, "1").await;
    assert_eq!(line["title"], "Kept Film", "{line}");
    assert_eq!(line["size_bytes"], (FILM.len() + POSTER.len()) as u64, "its files and its art: {line}");
    let page = get(&format!("{dev}/api/v1/library/page?key=vault:film:1")).await;
    let image = page["rows"][0]["image"].as_str().unwrap().to_owned();
    followed.stop().await;

    let listed = get(&format!("{dev}/api/v1/downloads/vault/film/1/assets")).await;
    assert_eq!(listed["assets"][0]["id"], "file:1", "{listed}");
    let file = format!("{dev}/api/v1/downloads/vault/film/1/file/file%3A1");
    let whole = palantarr_sdk::testing::client().get(&file).send().await.unwrap();
    assert_eq!(whole.status(), StatusCode::OK);
    assert_eq!(whole.bytes().await.unwrap(), FILM);
    let part = palantarr_sdk::testing::client().get(&file).header("range", "bytes=2-5").send().await.unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-range"], format!("bytes 2-5/{}", FILM.len()));
    assert_eq!(part.bytes().await.unwrap(), &FILM[2..=5]);

    // As a viewer asks for it: by a grant.
    let http = palantarr_sdk::testing::client();
    let grant: Value = http
        .post(format!("{dev}/api/v1/downloads/vault/film/1/grant/file%3A1"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let granted =
        palantarr_sdk::testing::client().get(format!("{dev}{}", grant["url"].as_str().unwrap())).send().await.unwrap();
    assert_eq!(granted.bytes().await.unwrap(), FILM, "{grant}");

    // Its art, beside its files.
    let art = palantarr_sdk::testing::client().get(format!("{dev}{image}")).send().await.unwrap();
    assert_eq!(art.status(), StatusCode::OK, "{image}");
    assert_eq!(art.headers()["content-type"], "image/png");
    assert_eq!(art.bytes().await.unwrap(), *POSTER);
}

/// Whatever stops it, the app closed too: said as failed under its title,
/// to be tried again or dismissed.
#[tokio::test]
async fn a_keeping_stopped_part_way_has_failed_even_after_a_restart() {
    let tmp = TempDir::new("offline-cut-off");
    let followed = Followed::start().await;
    let (_, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    let gate = followed.vault.gate.clone();
    gate.forget_permits(tokio::sync::Semaphore::MAX_PERMITS);
    let theirs = state.clone();
    cut_off(async move {
        let dev = Server::serve(theirs).await.ui;
        for id in ["1", "2"] {
            let asked = palantarr_sdk::testing::client()
                .put(format!("{dev}/api/v1/kept/vault/film/{id}"))
                .send()
                .await
                .unwrap();
            assert_eq!(asked.status(), StatusCode::ACCEPTED);
            let fetching = async || {
                let line = kept(&dev, id).await;
                line.is_some_and(|l| l["progress"]["step"].as_str().is_some_and(|s| s.starts_with("Fetching")))
            };
            while !fetching().await {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    })
    .await;
    let failed = async |dev: &str, id: &str| {
        let line = kept(dev, id).await.unwrap();
        (line["title"].as_str().unwrap().to_owned(), line["progress"]["error"].as_str().map(str::to_owned))
    };
    let one = ("Kept Film".to_owned(), Some(CUT_OFF.to_owned()));
    let dev = Server::serve(state).await.ui;
    assert_eq!(failed(&dev, "1").await, one, "its task gone, the server still running");

    let (dev, _) = device(&followed.ui, tmp.path()).await;
    assert_eq!(failed(&dev, "1").await, one, "started again");
    gate.add_permits(tokio::sync::Semaphore::MAX_PERMITS);
    keep(&dev, "1").await;
    let dismissed =
        palantarr_sdk::testing::client().delete(format!("{dev}/api/v1/kept/vault/film/2")).send().await.unwrap();
    assert!(dismissed.status().is_success(), "{}", dismissed.status());

    let (dev, _) = device(&followed.ui, tmp.path()).await;
    assert!(kept(&dev, "1").await.unwrap()["progress"].is_null(), "kept: nothing more to say");
    assert!(kept(&dev, "2").await.is_none(), "dismissed for good");
}

/// Where someone got to in an item not kept here, and never known here, is
/// that server's to say: said to need it (never that there's no such
/// plugin) while it's away. A kept one's is answered (see `places.rs`).
#[tokio::test]
async fn an_unkept_items_place_unknown_here_needs_the_server() {
    let tmp = TempDir::new("offline-place");
    let mut followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    keep(&dev, "1").await;

    let place = |id: &str| format!("{dev}/api/v1/progress/vault/film/{id}");
    assert_eq!(get(&place("2")).await["items"], json!([]));
    followed.stop().await;
    assert_eq!(get(&place("1")).await["items"], json!([]), "kept: a viewer starts, saying nothing");
    let place = place("2");
    let away: Value = palantarr_sdk::testing::client().get(&place).send().await.unwrap().json().await.unwrap();
    assert_eq!(away["needs_server"], json!(followed.ui), "{away}");
}

#[tokio::test]
async fn all_of_a_kept_titles_files_are_taken_in_one_zip_with_the_server_unreachable() {
    let tmp = TempDir::new("offline-bundle");
    let mut film = Film::new("1", "A Film");
    let notes = MediaAsset::new("notes:1", AssetRole::Metadata, "Notes.txt", "text/plain");
    film.files.push((notes, b"seen twice".to_vec()));
    let mut followed = Followed::with(Vault::of(vec![film])).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    keep(&dev, "1").await;
    followed.stop().await;

    let bundle = format!("{dev}/api/v1/downloads/vault/film/1/bundle");
    for (asked, held) in [
        (bundle.clone(), vec![("A Film.mkv", FILM), ("Notes.txt", b"seen twice")]),
        (format!("{bundle}?roles=metadata"), vec![("Notes.txt", b"seen twice")]),
    ] {
        let r = palantarr_sdk::testing::client().get(&asked).send().await.unwrap();
        assert_eq!((r.status(), r.headers()["content-type"].to_str().unwrap()), (StatusCode::OK, "application/zip"));
        let bytes = std::io::Cursor::new(r.bytes().await.unwrap());
        let mut zip = zip::ZipArchive::new(bytes).unwrap();
        assert_eq!(zip.len(), held.len(), "{asked}");
        for (name, bytes) in held {
            let mut got = vec![];
            std::io::copy(&mut zip.by_name(name).unwrap(), &mut got).unwrap();
            assert_eq!(got, bytes, "{name}");
        }
    }
}

#[tokio::test]
async fn one_who_may_only_keep_plays_what_a_device_keeps_and_takes_no_file_from_it() {
    let tmp = TempDir::new("offline-may-keep");
    let (dev, _state) = device_of_one_who_may("keep_offline", tmp.path()).await;
    keep(&dev, "1").await;
    let list = get(&format!("{dev}/api/v1/kept")).await;
    assert_eq!(list["permissions"], json!(["browse", "own_settings", "keep_offline"]), "as the server said: {list}");

    let base = format!("{dev}/api/v1/downloads/vault/film/1");
    for way in ["file/file%3A1", "bundle"] {
        let taken = palantarr_sdk::testing::client().get(format!("{base}/{way}")).send().await.unwrap();
        assert_eq!(taken.status(), StatusCode::FORBIDDEN, "{way}");
    }
    let grant = palantarr_sdk::testing::client().post(format!("{base}/grant/file%3A1")).send().await.unwrap();
    let grant: Value = grant.json().await.unwrap();
    let played =
        palantarr_sdk::testing::client().get(format!("{dev}{}", grant["url"].as_str().unwrap())).send().await.unwrap();
    assert_eq!(played.bytes().await.unwrap(), FILM);
}

#[tokio::test]
async fn one_who_may_only_download_is_refused_keeping_by_the_server() {
    let tmp = TempDir::new("offline-may-download");
    let (dev, _state) = device_of_one_who_may("download_media", tmp.path()).await;
    let r = palantarr_sdk::testing::client().put(format!("{dev}/api/v1/kept/vault/film/1")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::ACCEPTED);
    let list = async || get(&format!("{dev}/api/v1/kept")).await["items"][0]["progress"]["error"].clone();
    let why = palantarr_sdk::testing::eventually(list, Value::is_string).await;
    assert!(why.as_str().is_some_and(|why| why.contains("keep_offline")), "says what it takes: {why}");
}

/// The server wanting a login again (the app's access revoked, say) takes
/// nothing kept away: it's listed and plays as it does offline.
#[tokio::test]
async fn signed_out_of_the_server_what_is_kept_still_plays() {
    let tmp = TempDir::new("offline-signed-out");
    let mut followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    keep(&dev, "1").await;
    followed.stop().await;
    let at = tokio::net::TcpListener::bind(followed.ui.trim_start_matches("http://")).await.unwrap();
    let sign_in = palantarr_server::testing::login_proxy(axum::Router::new(), None, |_| false);
    common::spawn_on(at, sign_in).await;

    follow::pass(&state).await;
    assert!(follow::status(&state).await.unwrap().sign_in);
    assert_eq!(rows(&dev, "").await, titled(&[("Kept Film", true), ("Unkept Film", false)]));
    let file = palantarr_sdk::testing::client()
        .get(format!("{dev}/api/v1/downloads/vault/film/1/file/file%3A1"))
        .send()
        .await
        .unwrap();
    assert_eq!(file.bytes().await.unwrap(), FILM);
}

#[tokio::test]
async fn a_kept_item_whose_file_is_gone_is_not_available() {
    let tmp = TempDir::new("offline-gone");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    keep(&dev, "1").await;
    let item = tmp.path().join("kept").join("vault").join("film").join("1");
    let folder = std::fs::read_dir(&item).unwrap().flatten().find(|e| e.path().is_dir()).unwrap().path();
    assert!(folder.join("A Film.mkv").is_file(), "kept by plugin, media type and item");
    assert!(std::fs::read_dir(folder.join("art")).unwrap().count() == 1, "its art beside it");

    std::fs::remove_file(folder.join("A Film.mkv")).unwrap();
    // Started again: checked.
    let (again, _) = device(&followed.ui, tmp.path()).await;
    let list = get(&format!("{again}/api/v1/kept")).await;
    assert_eq!(list["items"][0]["missing"], json!(["A Film.mkv"]), "{list}");
    assert_eq!(rows(&again, "key=vault:film:1").await, titled(&[("Kept Film", false)]));
    let file = palantarr_sdk::testing::client()
        .get(format!("{again}/api/v1/downloads/vault/film/1/file/file%3A1"))
        .send()
        .await
        .unwrap();
    assert_eq!(file.status(), StatusCode::NOT_FOUND);

    // Removed: its folder gone, and the list empty.
    let r = palantarr_sdk::testing::client().delete(format!("{again}/api/v1/kept/vault/film/1")).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.status());
    assert!(!item.exists());
    assert_eq!(get(&format!("{again}/api/v1/kept")).await["items"], json!([]));
}

#[tokio::test]
async fn offline_the_library_shows_unkept_items_unavailable() {
    let tmp = TempDir::new("offline-library");
    let mut followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    keep(&dev, "1").await;
    followed.stop().await;

    let both = titled(&[("Kept Film", true), ("Unkept Film", false)]);
    assert_eq!(rows(&dev, "").await, both);
    // Started again offline: the listing as last seen.
    let (again, state) = device(&followed.ui, tmp.path()).await;
    assert!(follow::pass(&state).await.error.is_some(), "unreachable");
    assert_eq!(rows(&again, "").await, both);
    // An unkept item's art isn't kept here: the server's, out of reach.
    let page = get(&format!("{again}/api/v1/library/page?key=vault:film:2")).await;
    let image = page["rows"][0]["image"].as_str().unwrap();
    assert!(
        !palantarr_sdk::testing::client().get(format!("{again}{image}")).send().await.unwrap().status().is_success(),
        "{image}"
    );
}

#[tokio::test]
async fn available_offline_filters_to_kept_items() {
    let tmp = TempDir::new("offline-filter");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    keep(&dev, "1").await;

    assert_eq!(rows(&dev, "have=yes").await, titled(&[("Kept Film", true)]));
    assert_eq!(rows(&dev, "have=no").await, titled(&[("Unkept Film", false)]));
}

#[tokio::test]
async fn a_held_titles_art_is_never_cached() {
    let tmp = TempDir::new("offline-art");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    // Held there, not kept here: passed through, never kept.
    let page = get(&format!("{dev}/api/v1/library/page?key=vault:film:2")).await;
    let image = page["rows"][0]["image"].as_str().unwrap();
    let art = palantarr_sdk::testing::client().get(format!("{dev}{image}")).send().await.unwrap();
    assert_eq!(art.status(), StatusCode::OK, "{image}");
    assert_eq!(art.bytes().await.unwrap(), *POSTER, "the server's, whole");
    assert!(!tmp.path().join("kept").exists(), "nothing kept for it");
    // An upcoming title's is, and only it.
    let upcoming = upcoming_image(&dev).await;
    assert!(
        palantarr_sdk::testing::client().get(format!("{dev}{upcoming}")).send().await.unwrap().status().is_success()
    );
    assert_eq!(cached(tmp.path(), 1).await.len(), 1);
}

/// The calendar's one entry's image, on `device`.
async fn upcoming_image(device: &str) -> String {
    let calendar = get(&format!("{device}/api/v1/calendar")).await;
    let entry = &calendar["entries"][0];
    assert_eq!(entry["title"], "Upcoming Film", "{calendar}");
    entry["image"].as_str().unwrap().to_owned()
}

/// The thumbnails kept in `dir`, once there are `n` (or after a while).
async fn cached(dir: &Path, n: usize) -> Vec<PathBuf> {
    let at = dir.join(offline::ART_CACHE);
    let mut files = vec![];
    for _ in 0..1200 {
        files = std::fs::read_dir(&at)
            .map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jpg")))
            .map(Iterator::collect)
            .unwrap_or_default();
        if files.len() == n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    files
}

#[tokio::test]
async fn offline_the_calendar_shows_the_followed_servers_upcoming_titles() {
    let tmp = TempDir::new("offline-calendar");
    let mut followed = Followed::start().await;
    let (_, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    followed.stop().await;
    // Started again offline: the calendar as last seen.
    let (dev, _) = device(&followed.ui, tmp.path()).await;

    let calendar = get(&format!("{dev}/api/v1/calendar")).await;
    let entries = calendar["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{calendar}");
    assert_eq!((entries[0]["plugin"].as_str(), entries[0]["title"].as_str()), (Some("vault"), Some("Upcoming Film")));
    assert_eq!(entries[0]["available"], false);
    let none = |q: &str| {
        let url = format!("{dev}/api/v1/calendar?{q}");
        async move { get(&url).await["entries"].as_array().unwrap().len() }
    };
    assert_eq!(none("media_types=book").await, 0, "of the types asked");
    assert_eq!(none("start=2000-01-01&end=2000-01-31").await, 0, "in the days asked");
}

#[tokio::test]
async fn a_cached_thumbnail_answers_offline() {
    let tmp = TempDir::new("offline-thumbnail");
    let mut followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    let image = upcoming_image(&dev).await;
    let online = palantarr_sdk::testing::client().get(format!("{dev}{image}")).send().await.unwrap();
    assert_eq!(online.bytes().await.unwrap(), *POSTER, "online, the server's own");
    assert_eq!(cached(tmp.path(), 1).await.len(), 1, "and a thumbnail kept");
    followed.stop().await;

    let offline = palantarr_sdk::testing::client().get(format!("{dev}{image}")).send().await.unwrap();
    assert_eq!(offline.status(), StatusCode::OK, "{image}");
    assert_eq!(offline.headers()["content-type"], "image/jpeg");
    let thumbnail = image::load_from_memory(&offline.bytes().await.unwrap()).unwrap();
    assert_eq!((thumbnail.width(), thumbnail.height()), (228, 342));
    // Started again, still offline: the same.
    let (again, _) = device(&followed.ui, tmp.path()).await;
    let image = upcoming_image(&again).await;
    assert_eq!(
        palantarr_sdk::testing::client().get(format!("{again}{image}")).send().await.unwrap().status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn an_entry_is_dropped_once_its_title_is_held() {
    let tmp = TempDir::new("offline-held");
    let followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    let image = upcoming_image(&dev).await;
    assert!(palantarr_sdk::testing::client().get(format!("{dev}{image}")).send().await.unwrap().status().is_success());
    assert_eq!(cached(tmp.path(), 1).await.len(), 1);

    // Held there now: its art is beside it there, and dropped here at the next listing.
    followed.vault.held.store(true, Ordering::SeqCst);
    let (again, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    assert_eq!(cached(tmp.path(), 0).await, Vec::<PathBuf>::new());
    assert!(
        palantarr_sdk::testing::client().get(format!("{again}{image}")).send().await.unwrap().status().is_success()
    );
    assert_eq!(cached(tmp.path(), 0).await, Vec::<PathBuf>::new(), "and never kept again");
}

#[tokio::test]
async fn a_server_following_none_keeps_nothing() {
    let s = Server::start(None, false).await;
    let list = get(&format!("{}/api/v1/kept", s.ui)).await;
    let rules = json!({ "requested": false, "tags": [], "limit_bytes": 20_u64 << 30, "unmetered_only": false, "converted": false, "leave_out": ["copy"] });
    assert_eq!(
        list,
        json!({ "keeping": false, "items": [], "total_bytes": 0, "openers_bytes": 0, "permissions": [], "rules": rules, "metered": null,
                "passed_over": [], "did": [] })
    );
    let r = palantarr_sdk::testing::client().put(format!("{}/api/v1/kept/vault/film/1", s.ui)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let page = get(&format!("{}/api/v1/library/page", s.ui)).await;
    assert!(page.get("available_here").is_none(), "{page}");
}

#[tokio::test]
async fn offline_a_library_is_browsed_as_on_the_server_followed() {
    let tmp = TempDir::new("offline-browse");
    let films = vec![Film::new("1", "Film 1").tagged("holiday"), Film::new("2", "Film 2").tagged("winter")];
    let mut followed = Followed::with(Vault::of(films)).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    followed.stop().await;

    let types = get(&format!("{dev}/api/v1/media-types")).await;
    assert_eq!(types[0]["browse_by"], "tag", "{types}");
    let summary = get(&format!("{dev}/api/v1/library/summary")).await;
    let values = json!([{ "value": "holiday", "total": 1 }, { "value": "winter", "total": 1 }]);
    assert_eq!(summary["counts"][0]["browse"], json!({ "field": "tag", "values": values, "more": 0 }), "{summary}");
}

#[tokio::test]
async fn offline_the_counts_and_search_include_the_followed_items() {
    let tmp = TempDir::new("offline-counts");
    let mut followed = Followed::start().await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    keep(&dev, "1").await;
    followed.stop().await;
    // Started again offline: the listing as last seen.
    let (dev, _) = device(&followed.ui, tmp.path()).await;

    let summary = get(&format!("{dev}/api/v1/library/summary")).await;
    assert_eq!(summary["counts"], json!([{ "media_type": "film", "total": 2, "available": 1 }]), "{summary}");

    let found = |q: &str| {
        let url = format!("{dev}/api/v1/search?{q}");
        async move {
            let s = get(&url).await;
            let mut hits: Vec<(String, String, bool)> = s["results"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["plugin"].as_str().unwrap().into(),
                        r["title"].as_str().unwrap().into(),
                        r["available"].as_bool().unwrap(),
                    )
                })
                .collect();
            hits.sort();
            hits
        }
    };
    let hit = |title: &str, available| ("vault".to_owned(), title.to_owned(), available);
    assert_eq!(found("q=film").await, [hit("Kept Film", true), hit("Unkept Film", false)]);
    assert_eq!(found("q=UNKEPT").await, [hit("Unkept Film", false)]);
    assert_eq!(found("q=film&media_types=film").await.len(), 2);
    assert_eq!(found("q=film&media_types=book").await, []);
}

#[tokio::test]
async fn a_media_type_only_the_followed_server_has_is_listed() {
    let tmp = TempDir::new("offline-types");
    let mut followed = Followed::start().await;
    let (_, state) = device(&followed.ui, tmp.path()).await;
    follow::pass(&state).await;
    followed.stop().await;
    let (dev, _) = device(&followed.ui, tmp.path()).await;

    let types = get(&format!("{dev}/api/v1/media-types")).await;
    let types = types.as_array().unwrap();
    assert_eq!(types.len(), 1, "{types:?}");
    let film = &types[0];
    assert_eq!((film["id"].as_str(), film["name"].as_str()), (Some("film"), Some("Films")), "{film}");
    assert_eq!(film["plugins"], json!(["vault"]), "{film}");
    let services = film["services"].as_array().unwrap();
    for s in [service::LIBRARY, service::SEARCH] {
        assert!(services.iter().any(|x| x == s), "{s}: what this device can do with it: {film}");
    }
}
