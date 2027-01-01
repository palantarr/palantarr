//! A real torrent, downloaded: NASA's "Zvezda" animation (public domain),
//! from the Internet Archive's web seed, through qBittorrent and its plugin.
//! The torrent (`torrents/`) is of the item's original file alone: the
//! Archive's own torrents carry its metadata files, whose bytes change.

use std::time::Duration;

use palantarr_e2e_integration::{BootedQBittorrent, TestStack, boot_qbittorrent, fixtures::ZVEZDA, serve_files};
use palantarr_sdk::testing::eventually_within;
use serde_json::{Value, json};

#[tokio::test]
async fn a_public_domain_torrent_downloads_from_its_web_seeds() {
    let torrents = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("torrents");
    let files = serve_files(&torrents, None).await;
    let qbt = boot_qbittorrent(true).await;
    // Its sources are the torrent's own; a finished one stops at ratio 0.
    let prefs = qbt.preferences().await;
    assert_eq!(prefs["max_ratio_enabled"], true, "{prefs}");
    assert_eq!(prefs["max_ratio"].as_f64(), Some(0.0), "{prefs}");
    for off in ["dht", "pex", "lsd", "upnp"] {
        assert_eq!(prefs[off], false, "{off}: {prefs}");
    }
    let BootedQBittorrent { container, password } = qbt;
    let mut stack = TestStack::start().await;
    let id = stack
        .mount(
            "qbittorrent-integration",
            json!({ "url": container.base_url, "username": "admin", "password": password }),
        )
        .await;

    let url = format!("http://{}/zvezda.mpg.torrent", files.bridge_ip());
    let receipt = stack
        .call(&id, "download.submit", json!({ "url": url, "category": "e2e" }))
        .await
        .unwrap_or_else(|e| panic!("submitting: {e}"));
    assert_eq!(receipt["ok"], true, "{receipt}");

    let queue = || async { stack.call(&id, "queue", json!({})).await.unwrap() };
    let completed = |q: &Value| q["items"][0]["status"] == "completed";
    let queue = eventually_within(Duration::from_secs(300), Duration::from_secs(2), queue, completed).await;
    assert!(completed(&queue), "not downloaded in time: {queue}\nLogs:\n{}", container.logs());
    let done: Value = queue["items"][0].clone();
    assert_eq!(done["title"], "zvezda.mpg", "{done}");
    let path = done["path"].as_str().expect("a completed download's path");
    let sum = container.exec(&["sha256sum", path]).unwrap();
    assert!(sum.starts_with(ZVEZDA.sha256), "the video's bytes: {sum}");
}
