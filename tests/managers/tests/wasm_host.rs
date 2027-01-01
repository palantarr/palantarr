//! The managers' group as WebAssembly components in the server's plugin
//! host: a manager importing, a sidecar writer and a downloader writing in
//! the host's folders an admin gave them. Needs `--features plugin-host`.

#![cfg(feature = "plugin-host")]
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use palantarr_probe::testing::{In, noise, rar5, zip};
use palantarr_sdk::http::encode_component as encoded;
use palantarr_stack_tests::{
    components,
    hosted::{Hosted, On},
};
use reqwest::StatusCode;
use serde_json::Value;

/// The plugins these tests run as components.
const COMPONENTS: &[&str] = &[
    "palantarr-comics",
    "palantarr-games",
    "palantarr-movies",
    "palantarr-nfo",
    "palantarr-http-download",
    "yt-dlp-integration",
];

fn component(plugin: &str) -> PathBuf {
    components::component(COMPONENTS, plugin)
}

fn folder(p: &std::path::Path) -> String {
    p.to_string_lossy().into_owned()
}

#[tokio::test]
async fn a_hosted_manager_imports_a_finished_download_from_the_folders_an_admin_set() {
    let tmp = palantarr_sdk::testing::TempDir::new("wasm-import");
    let (downloads, library, recycle) =
        (tmp.path().join("downloads"), tmp.path().join("library"), tmp.path().join("recycle"));
    let release = "Some.Film.2001.1080p.BluRay.x264-GRP";
    // More than a hosted plugin answers at once.
    let film: Vec<u8> = (0..9_000_001_u32).map(|n| (n % 251) as u8).collect();
    std::fs::create_dir_all(downloads.join(release)).unwrap();
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(&recycle).unwrap();
    std::fs::write(downloads.join(release).join(format!("{release}.mkv")), &film).unwrap();

    let values = serde_json::json!({
        "libraryRoot": folder(&library), "downloadsRoot": folder(&downloads), "recycleDir": folder(&recycle),
    });
    let movies = Hosted::start("palantarr-movies", &component("palantarr-movies"), values).await;
    let event = serde_json::json!({
        "id": "e1",
        "kind": palantarr_sdk::events::DOWNLOAD_COMPLETED,
        "plugin": "a-download-client",
        "payload": palantarr_sdk::Download {
            id: "d1".into(),
            title: "Some Film".into(),
            status: "completed".into(),
            media_type: Some("movie".into()),
            path: Some(folder(&downloads.join(release))),
            ..Default::default()
        },
        "at": "2026-12-04T00:00:00Z",
    });
    let resp = movies
        .http
        .post(format!("{}/v1/events", movies.bridge))
        .header("x-palantarr-key", &movies.key)
        .json(&event)
        .send()
        .await
        .unwrap();
    // Acknowledged once read; the import is done after, in the same call.
    assert_eq!(resp.status(), StatusCode::ACCEPTED, "{}", resp.text().await.unwrap_or_default());

    let placed = || -> Vec<String> {
        std::fs::read_dir(&library)
            .unwrap()
            .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap())
            .map(|f| f.unwrap().path().strip_prefix(&library).unwrap().to_string_lossy().replace('\\', "/"))
            .collect()
    };
    let filed = ["Some Film (2001)/Some Film (2001) [Bluray 1080p].mkv"];
    assert_eq!(palantarr_sdk::testing::eventually(|| async { placed() }, |p| p == &filed).await, filed);

    // And hands the file over, whole or a part of it.
    let held = async || {
        let page = movies.http.get(format!("{}/api/v1/library/page", movies.base)).send().await.unwrap();
        page.json::<Value>().await.unwrap()["rows"][0]["id"].as_str().map(str::to_owned)
    };
    let id = palantarr_sdk::testing::eventually(held, Option::is_some).await.unwrap();
    let of_it = format!("{}/api/v1/downloads/palantarr-movies/movie/{}", movies.base, encoded(&id));
    let listed: Value = movies.http.get(format!("{of_it}/assets")).send().await.unwrap().json().await.unwrap();
    assert!(listed["assets"][0]["version"].is_string(), "which copy it is, for a device keeping it: {listed}");
    let file = format!("{of_it}/file/{}", encoded(listed["assets"][0]["id"].as_str().unwrap()));
    let whole = movies.http.get(&file).send().await.unwrap();
    assert_eq!(whole.status(), StatusCode::OK, "{}", whole.text().await.unwrap());
    assert!(whole.bytes().await.unwrap() == film, "the whole file, as it is on disk");
    let part = movies.http.get(&file).header("range", "bytes=1-2").send().await.unwrap();
    assert_eq!((part.status(), part.bytes().await.unwrap()), (StatusCode::PARTIAL_CONTENT, vec![1, 2].into()));
}

/// The hosted manager `id` of `media_type` with `archive`, the file `name`,
/// imported, and where its files are.
async fn holding(
    tmp: &std::path::Path,
    (id, media_type): (&str, &str),
    (name, archive): (&str, &[u8]),
) -> (Hosted, String) {
    let (downloads, library) = (tmp.join("downloads"), tmp.join("library"));
    std::fs::create_dir_all(downloads.join("got")).unwrap();
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(downloads.join("got").join(name), archive).unwrap();
    let values = serde_json::json!({ "libraryRoot": folder(&library), "downloadsRoot": folder(&downloads) });
    let manager = Hosted::start(id, &component(id), values).await;
    let event = serde_json::json!({
        "id": "e1",
        "kind": palantarr_sdk::events::DOWNLOAD_COMPLETED,
        "plugin": "a-download-client",
        "payload": palantarr_sdk::Download {
            id: "d1".into(),
            title: "Orbit Racer".into(),
            status: "completed".into(),
            media_type: Some(media_type.into()),
            path: Some(folder(&downloads.join("got"))),
            ..Default::default()
        },
        "at": "2026-12-04T00:00:00Z",
    });
    let to = format!("{}/v1/events", manager.bridge);
    let resp = manager.http.post(to).header("x-palantarr-key", &manager.key).json(&event).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::ACCEPTED, "{}", resp.text().await.unwrap_or_default());
    let held = async || {
        let page = manager.http.get(format!("{}/api/v1/library/page", manager.base)).send().await.unwrap();
        page.json::<Value>().await.unwrap()["rows"][0]["id"].as_str().map(str::to_owned)
    };
    let item = palantarr_sdk::testing::eventually(held, Option::is_some).await.unwrap();
    let of_it = format!("{}/api/v1/downloads/{id}/{media_type}/{}", manager.base, encoded(&item));
    (manager, of_it)
}

/// More than a component has, unpacked or not (64 MiB); and one that fits
/// but not beside what it's unpacked from.
#[tokio::test]
async fn a_hosted_manager_hands_over_what_is_in_a_zip_however_large() {
    for len in [31 << 20, 80 << 20] {
        let tmp = palantarr_sdk::testing::TempDir::new("wasm-entry");
        let game = noise(len);
        let archive = zip(&[In("Orbit Racer (USA).gba", &game, true)]);
        let (games, of_it) =
            holding(tmp.path(), ("palantarr-games", "game"), ("Orbit Racer (USA).zip", &archive)).await;
        let listed: Value = games.http.get(format!("{of_it}/assets")).send().await.unwrap().json().await.unwrap();
        let inside = listed["assets"].as_array().unwrap().iter().find(|a| !a["inside"].is_null());
        let id = inside.unwrap_or_else(|| panic!("{len} bytes aren't listed: {listed}"))["id"].as_str().unwrap();
        let file = format!("{of_it}/file/{}", encoded(id));
        let whole = games.http.get(&file).send().await.unwrap();
        assert_eq!(whole.status(), StatusCode::OK, "{len} bytes: {}", whole.text().await.unwrap());
        assert_eq!(whole.content_length(), Some(len as u64));
        assert!(whole.bytes().await.unwrap() == game, "{len} bytes, as they are in the zip");
        let last = format!("bytes={}-", len - 3);
        let part = games.http.get(&file).header("range", last).send().await.unwrap();
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(part.bytes().await.unwrap(), game[len - 3..]);
    }
}

/// Another archive's is unpacked whole: what fits is handed over, and what
/// doesn't is refused in words.
#[tokio::test]
async fn a_hosted_manager_refuses_what_it_cant_unpack_whole_and_says_why() {
    let tmp = palantarr_sdk::testing::TempDir::new("wasm-page");
    let (fits, large) = (noise(16 << 20), noise(17 << 20));
    let comic = rar5(&[In("1.jpg", &fits, false), In("2.jpg", &large, false)]);
    let (comics, of_it) =
        holding(tmp.path(), ("palantarr-comics", "comic"), ("Orbit Racer 001 (2001).cbr", &comic)).await;
    let listed: Value = comics.http.get(format!("{of_it}/assets")).send().await.unwrap().json().await.unwrap();
    let page = async |name: &str| {
        let page = listed["assets"].as_array().unwrap().iter().find(|a| a["filename"] == name);
        let id = page.unwrap_or_else(|| panic!("no {name}: {listed}"))["id"].as_str().unwrap();
        comics.http.get(format!("{of_it}/file/{}", encoded(id))).send().await.unwrap()
    };
    let answered = page("1.jpg").await;
    assert_eq!(answered.status(), StatusCode::OK, "{}", answered.text().await.unwrap());
    assert!(answered.bytes().await.unwrap() == fits);
    let refused = page("2.jpg").await;
    assert_eq!(refused.status(), StatusCode::BAD_GATEWAY);
    let why = refused.text().await.unwrap();
    assert!(why.contains("2.jpg is 17 MiB, and no more than 16 MiB"), "{why}");
}

#[tokio::test]
async fn a_hosted_sidecar_writer_writes_in_the_folder_an_admin_set() {
    let tmp = palantarr_sdk::testing::TempDir::new("wasm-nfo");
    let nfo = Hosted::start(
        "palantarr-nfo",
        &component("palantarr-nfo"),
        serde_json::json!({ "mediaRoot": folder(tmp.path()) }),
    )
    .await;
    assert_eq!(nfo.check("storage").await["ok"], true);

    let req = palantarr_sdk::SidecarWriteRequest {
        dir: "Films/Some Film (2001)".into(),
        kind: Some("movie".into()),
        title: "Some Film".into(),
        year: Some(2001),
        ..Default::default()
    };
    let written: palantarr_sdk::SidecarsWritten =
        serde_json::from_value(nfo.call("sidecar.write", serde_json::to_value(&req).unwrap()).await).unwrap();
    let file = tmp.path().join("Films").join("Some Film (2001)").join("movie.nfo");
    assert!(std::fs::read_to_string(&file).unwrap().contains("<title>Some Film</title>"));
    // Reported by the host's name for it.
    assert_eq!(written.files.len(), 1);
    assert_eq!(std::fs::read(&written.files[0].path).unwrap(), std::fs::read(&file).unwrap());
}

#[tokio::test]
async fn a_hosted_downloader_downloads_into_the_folder_an_admin_set() {
    use axum::{Router, routing::get};

    let upstream_app = Router::new()
        .route("/files/book.epub", get(|| async { b"epub-payload-bytes".to_vec() }))
        .route("/files/huge.bin", get(|| async { vec![b'x'; 2048] }));
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = format!("http://{}", upstream_listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(upstream_listener, upstream_app).await.unwrap() });
    let tmp = palantarr_sdk::testing::TempDir::new("wasm-http-download");
    let dir = tmp.path().to_owned();

    // The admin's allowed host, written as its URL, is what opens it.
    let values = serde_json::json!({ "downloadDir": folder(&dir), "allowedHosts": upstream, "maxBytes": 512 });
    let dl = Hosted::start("palantarr-http-download", &component("palantarr-http-download"), values).await;
    assert_eq!(dl.check("storage").await["ok"], true);

    let got = dl.call("download.submit", serde_json::json!({ "url": format!("{upstream}/files/book.epub") })).await;
    assert_eq!(got["status"], "completed", "{got}");
    assert_eq!(std::fs::read(dir.join("book.epub")).unwrap(), b"epub-payload-bytes");
    assert_eq!(std::fs::read(got["dest_path"].as_str().unwrap()).unwrap(), b"epub-payload-bytes");

    let over = dl.call("download.submit", serde_json::json!({ "url": format!("{upstream}/files/huge.bin") })).await;
    assert_eq!(over["status"], "failed", "{over}");
    assert!(over["error"].as_str().unwrap().contains("maxBytes"), "{over}");

    let removed = dl.call("download.remove", serde_json::json!({ "id": got["id"], "delete_files": true })).await;
    assert_eq!(removed["deleted_file"], true, "{removed}");
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(left.is_empty(), "nothing left: {left:?}");
}

#[tokio::test]
async fn hosted_yt_dlp_launches_through_the_server_and_says_what_stops_it() {
    let tmp = palantarr_sdk::testing::TempDir::new("wasm-yt-dlp");
    let values = serde_json::json!({ "downloadDir": folder(tmp.path()), "allowedHosts": "video.example" });
    let submit = serde_json::json!({ "url": "https://video.example/watch?v=1" });

    // A server in a container has no launcher: run the plugin's own image.
    let contained = Hosted::start("yt-dlp-integration", &component("yt-dlp-integration"), values.clone()).await;
    let got = contained.call("download.submit", submit.clone()).await;
    assert_eq!(got["status"], "failed", "{got}");
    let error = got["error"].as_str().unwrap();
    assert!(error.contains("no launcher here") && error.contains("own image"), "{error}");
    let check = contained.check("binary").await;
    assert_eq!(check["ok"], false, "{check}");

    // The desktop app's has one, which runs yt-dlp once an admin approves it.
    let desktop = Hosted::start_on(
        "yt-dlp-integration",
        &component("yt-dlp-integration"),
        values,
        On { launcher: true, ..On::default() },
    )
    .await;
    let got = desktop.call("download.submit", submit).await;
    assert_eq!(got["status"], "failed", "{got}");
    let error = got["error"].as_str().unwrap();
    assert!(error.contains("isn't approved to run yt-dlp") && error.contains("Plugins page"), "{error}");
}

/// A share whose machine went away: nothing that touches it returns.
#[tokio::test]
async fn a_folder_that_hangs_stops_neither_a_hosted_plugin_nor_its_server() {
    let tmp = palantarr_sdk::testing::TempDir::new("wasm-hung");
    let nfo = Hosted::start(
        "palantarr-nfo",
        &component("palantarr-nfo"),
        serde_json::json!({ "mediaRoot": folder(tmp.path()) }),
    )
    .await;
    let req = palantarr_sdk::SidecarWriteRequest {
        dir: "Films".into(),
        title: "Some Film".into(),
        overwrite: Some(true),
        ..Default::default()
    };
    let req = serde_json::to_value(&req).unwrap();
    nfo.call("sidecar.write", req.clone()).await;

    let hung = palantarr_sdk::testing::Hung::at(tmp.path()).await;
    let url = format!("{}/v1/capabilities/sidecar.write", nfo.bridge);
    for _ in 0..8 {
        let answered = nfo.http.post(&url).header("x-palantarr-key", &nfo.key).json(&req).send().await.unwrap();
        assert!(!answered.status().is_success(), "it was written in a folder that hangs");
    }
    let health = nfo.http.get(format!("{}/healthz", nfo.base)).send().await.unwrap();
    assert!(health.status().is_success());

    hung.back().await;
    nfo.call("sidecar.write", req).await;
}
