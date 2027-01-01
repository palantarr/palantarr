use palantarr_e2e_integration::{BootedQBittorrent, TestStack, boot_qbittorrent, says};
use serde_json::json;

#[tokio::test]
async fn qbittorrent_live_container() {
    let qbt = boot_qbittorrent(true).await;

    // A stopped magnet, added through qBittorrent's own API (as its UI does).
    let session = qbt.sign_in().await;
    let magnet =
        "magnet%3A%3Fxt%3Durn%3Abtih%3A5d1c3a7e9b2f40e68a1c7d3b9e5f2a4c6b8d0e1f%26dn%3DNight.of.the.Living.Dead.1968";
    let r = qbt.form(Some(&session), "torrents/add", format!("urls={magnet}&category=movies&stopped=true")).await;
    assert!(r.status().is_success(), "adding a torrent: {}", r.status());
    let BootedQBittorrent { container, password } = qbt;

    let mut stack = TestStack::start().await;
    stack
        .mount(
            "qbittorrent-integration",
            json!({
                "url": container.base_url,
                "username": "admin",
                "password": password,
                "publicUrl": container.base_url
            }),
        )
        .await;

    // Note: freshly booted qBittorrent with no peers may report "firewalled" or "connected"
    // (or occasionally "disconnected" before DHT starts); verify /app/version + login via app/torrents & dataset.
    let (st, torrents) = stack.get_json("plugins/qbittorrent-integration/app/torrents").await;
    assert_eq!(st, 200, "GET app/torrents failed: {torrents}\nLogs:\n{}", container.logs());
    assert!(says(&torrents["torrents"], "Night.of.the.Living.Dead.1968"), "the added torrent: {torrents}");
    assert!(torrents["dl_speed"].is_string(), "{torrents}");

    let (st, fill) = stack.get_json("fills/qbittorrent-integration/speed").await;
    assert_eq!(st, 200, "fill speed failed: {fill}");
    assert_eq!(fill["kind"], "stat");

    let (st, ds) = stack.get_json("datasets/qbittorrent-integration/torrents").await;
    assert_eq!(st, 200, "dataset torrents failed: {ds}");
    assert_eq!(ds["rows"][0]["category"], "movies", "the added torrent: {ds}");

    let count = stack.assert_all_canned_reports_run("qbittorrent-integration").await;
    assert_eq!(count, 3);
}
