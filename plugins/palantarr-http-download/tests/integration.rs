#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use axum::{Router, http::StatusCode, routing::get};
use palantarr_plugin_palantarr_http_download::{Config, HttpDownload};
use palantarr_sdk::{
    FillData, Tone,
    runtime::PluginError,
    testing::{TempDir, eventually},
};
use serde_json::json;
use tokio::net::TcpListener;

/// A download's queue entry once it has stopped moving: downloads run in the
/// background.
async fn settled(plugin: &HttpDownload, cfg: &Config, id: &str) -> serde_json::Value {
    eventually(|| queued(plugin, cfg, id), |j| matches!(j["status"].as_str(), Some("completed" | "failed" | "paused")))
        .await
}

/// A download's queue entry now.
async fn queued(plugin: &HttpDownload, cfg: &Config, id: &str) -> serde_json::Value {
    let q = palantarr_downloader::capability(plugin, cfg, "queue", json!({})).await.unwrap();
    q["items"].as_array().unwrap().iter().find(|i| i["id"] == id).cloned().expect("the job")
}

async fn start_mock_upstream() -> String {
    let app = Router::new()
        .route("/v1/sample.epub", get(|| async { (StatusCode::OK, b"version-one".to_vec()) }))
        .route("/v2/sample.epub", get(|| async { (StatusCode::OK, b"version-two-updated".to_vec()) }))
        .route("/missing.bin", get(|| async { StatusCode::NOT_FOUND }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn a_download_never_replaces_a_file_and_delete_files_false_keeps_it() {
    let base = start_mock_upstream().await;
    let tmp = TempDir::new("http-dl-overwrite");
    let dir = tmp.path().to_owned();
    let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), ..Config::default() };
    let plugin = HttpDownload::default();

    let first = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({ "url": format!("{base}/v1/sample.epub"), "name": "sample.epub",
                    "media_type": "book", "item_id": "b1" }),
    )
    .await
    .unwrap();
    assert_eq!(first["ok"], json!(true));
    let done: palantarr_sdk::Download =
        serde_json::from_value(settled(&plugin, &cfg, first["id"].as_str().unwrap()).await).unwrap();
    assert_eq!(done.status, "completed");
    assert_eq!((done.media_type.as_deref(), done.item_id.as_deref()), (Some("book"), Some("b1")), "what it's for");
    assert!(done.path.as_deref().is_some_and(|p| p.ends_with("sample.epub")), "{:?}", done.path);
    assert!(!done.seeding, "it doesn't seed: it can go once it's imported");
    assert_eq!(std::fs::read(dir.join("sample.epub")).unwrap(), b"version-one");

    // A file already there under that name that isn't the download (another
    // size) is someone's: the download fails and says why, the file untouched.
    let second = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({ "url": format!("{base}/v2/sample.epub"), "name": "sample.epub" }),
    )
    .await
    .unwrap();
    let second = settled(&plugin, &cfg, second["id"].as_str().unwrap()).await;
    assert_eq!(second["status"], json!("failed"), "{second}");
    assert!(second["error"].as_str().is_some_and(|e| e.contains("already there") && e.contains("bytes")), "{second}");
    assert_eq!(std::fs::read(dir.join("sample.epub")).unwrap(), b"version-one");

    // Removing with delete_files=false clears the queue entry but leaves the file intact on disk.
    let id = second["id"].as_str().unwrap().to_owned();
    let rm =
        palantarr_downloader::capability(&plugin, &cfg, "download.remove", json!({ "id": id, "delete_files": false }))
            .await
            .unwrap();
    assert_eq!(rm["ok"], json!(true));
    assert_eq!(rm["deleted_file"], json!(false));
    assert!(dir.join("sample.epub").exists());

    // Removing an unknown id returns BadRequest.
    let err = palantarr_downloader::capability(&plugin, &cfg, "download.remove", json!({ "id": "does-not-exist" }))
        .await
        .unwrap_err();
    assert!(matches!(err, PluginError::BadRequest(_)));

    let _ = std::fs::remove_dir_all(&dir);
}

const SLOW_CHUNKS: usize = 8;
const SLOW_CHUNK: usize = 512;

/// An upstream sending a file of `SLOW_CHUNKS * SLOW_CHUNK` bytes, its
/// length said first, a chunk every 300 ms.
fn start_slow_upstream() -> String {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut asked = [0u8; 4096];
                let _ = conn.read(&mut asked);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    SLOW_CHUNKS * SLOW_CHUNK
                );
                if conn.write_all(head.as_bytes()).is_err() {
                    return;
                }
                for _ in 0..SLOW_CHUNKS {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    if conn.write_all(&[b'f'; SLOW_CHUNK]).and_then(|()| conn.flush()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn a_download_says_how_far_it_has_got_while_it_runs() {
    let base = start_slow_upstream();
    let tmp = TempDir::new("http-dl-progress");
    let cfg = Config { download_dir: tmp.path().to_string_lossy().into_owned(), ..Config::default() };
    let plugin = HttpDownload::default();
    let total = (SLOW_CHUNKS * SLOW_CHUNK) as u64;

    let res = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({ "url": format!("{base}/film.mov") }),
    )
    .await
    .unwrap();
    let id = res["id"].as_str().unwrap().to_owned();

    let part_way = |i: &palantarr_sdk::Download| i.remaining_bytes.is_some_and(|r| r < total);
    let moving: palantarr_sdk::Download = eventually(
        || async { serde_json::from_value(queued(&plugin, &cfg, &id).await).unwrap() },
        |i: &palantarr_sdk::Download| i.status != "downloading" || part_way(i),
    )
    .await;
    assert!(moving.status == "downloading" && part_way(&moving), "progress shown before it finished: {moving:?}");
    assert_eq!(moving.size_bytes, Some(total), "the length the upstream said");
    assert!(moving.progress > 0.0 && moving.progress < 100.0, "{}", moving.progress);
    let rows = plugin.dataset_with("downloads").await.unwrap().rows;
    let got = rows[0]["downloaded_bytes"].as_u64().unwrap();
    assert!(got > 0 && got < total, "{got}");

    let done = settled(&plugin, &cfg, &id).await;
    assert_eq!(done["status"], json!("completed"), "{done}");
    assert_eq!(done["progress"], json!(100.0));
    assert_eq!(std::fs::read(tmp.path().join("film.mov")).unwrap().len() as u64, total);
}

#[tokio::test]
async fn a_file_already_being_downloaded_isnt_downloaded_again_beside_it() {
    let base = start_slow_upstream();
    let tmp = TempDir::new("http-dl-twice");
    let cfg = Config { download_dir: tmp.path().to_string_lossy().into_owned(), ..Config::default() };
    let plugin = HttpDownload::default();
    let submit = || {
        palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({ "url": format!("{base}/film.mov"), "name": "Film.1903.mov" }),
        )
    };

    let first = submit().await.unwrap();
    let again = submit().await.unwrap_err();
    assert!(matches!(&again, PluginError::BadRequest(why) if why.contains("already being downloaded")), "{again:?}");
    let q = palantarr_downloader::capability(&plugin, &cfg, "queue", json!({})).await.unwrap();
    assert_eq!(q["items"].as_array().unwrap().len(), 1, "one job");

    let done = settled(&plugin, &cfg, first["id"].as_str().unwrap()).await;
    assert_eq!(done["status"], json!("completed"), "{done}");
    let file = std::fs::read(tmp.path().join("Film.1903.mov")).unwrap();
    assert_eq!(file, vec![b'f'; SLOW_CHUNKS * SLOW_CHUNK], "one download's bytes, whole");
    let left: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "nothing staged is left behind");
}

#[tokio::test]
async fn upstream_404_marks_failed_surfaces_warn_widget_and_populates_dataset() {
    let base = start_mock_upstream().await;
    let tmp = TempDir::new("http-dl-failure");
    let dir = tmp.path().to_owned();
    let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), ..Config::default() };
    let plugin = HttpDownload::default();

    let res = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({ "url": format!("{base}/missing.bin"), "category": "isos", "media_type": "file" }),
    )
    .await
    .unwrap();
    let res = settled(&plugin, &cfg, res["id"].as_str().unwrap()).await;
    assert_eq!(res["status"], json!("failed"));
    assert!(res["error"].as_str().unwrap().contains("404"));

    // Home stat widget switches to Warn tone when a download has failed.
    let fill = plugin.fill_with("active-http-downloads").await.unwrap();
    match fill {
        FillData::Stat { tone, caption, .. } => {
            assert_eq!(tone, Some(Tone::Warn));
            assert!(caption.unwrap().contains("1 failed"));
        }
        other => panic!("expected Stat fill, got {other:?}"),
    }

    // Dataset exposes the failed row with category, media type, status and why.
    let ds = plugin.dataset_with("downloads").await.unwrap();
    assert_eq!(ds.rows.len(), 1);
    assert_eq!(ds.rows[0]["status"], json!("failed"));
    assert_eq!(ds.rows[0]["category"], json!("isos"));
    assert_eq!(ds.rows[0]["media_type"], json!("file"));
    assert!(ds.rows[0]["error"].as_str().is_some_and(|e| e.contains("404")), "{:?}", ds.rows[0]);

    // Allowed host enforcement blocks disallowed hostnames before any request is sent.
    let restricted = Config {
        download_dir: dir.to_string_lossy().into_owned(),
        allowed_hosts: vec!["trusted.example".into()],
        ..Config::default()
    };
    let err = palantarr_downloader::capability(
        &plugin,
        &restricted,
        "download.submit",
        json!({ "url": format!("{base}/v1/sample.epub") }),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, PluginError::BadRequest(_)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_redirect_to_a_host_outside_allowed_hosts_is_refused() {
    let base = start_mock_upstream().await;
    let port = base.rsplit(':').next().unwrap().to_owned();
    // Two names for this machine: `127.0.0.1` is allowed, `localhost` isn't.
    let to = format!("http://localhost:{port}/v1/sample.epub");
    let app = Router::new().route(
        "/go.epub",
        get(move || {
            let to = to.clone();
            async move { axum::response::Redirect::temporary(&to) }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bouncer = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });

    let tmp = TempDir::new("http-dl-redirect");
    let cfg = Config {
        download_dir: tmp.path().to_string_lossy().into_owned(),
        allowed_hosts: vec!["127.0.0.1".into()],
        ..Config::default()
    };
    let plugin = HttpDownload::default();
    let res = palantarr_downloader::capability(
        &plugin,
        &cfg,
        "download.submit",
        json!({ "url": format!("{bouncer}/go.epub"), "name": "go.epub" }),
    )
    .await
    .unwrap();
    let job = settled(&plugin, &cfg, res["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], json!("failed"), "{job}");
    assert!(job["error"].as_str().is_some_and(|e| e.contains("not allowed")), "{job}");
    assert!(!tmp.path().join("go.epub").exists());
}
