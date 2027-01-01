//! A real Usenet download: a public-domain text posted (yEnc) to an NNTP
//! server built here (INN), its NZB generated, and SABnzbd downloading it
//! through its plugin, to the same bytes.

use std::time::Duration;

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{Fixture, fetch},
    serve_files, usenet,
};
use palantarr_sdk::testing::eventually_within;
use serde_json::json;

/// Project Gutenberg's "Viewpoint" (EBook #23563) as plain text, in its
/// Archive mirror.
const TEXT: Fixture = Fixture {
    url: "https://archive.org/download/viewpoint23563gut/23563.txt",
    sha256: "6ad3b7900cc9dfba201f0f9353ae343b56b83bea02a3b9c1bb1c2ac462dbde12",
};

/// A release's kind of name: SABnzbd renames one it takes for obfuscated.
const NAME: &str = "Viewpoint.Randall.Garrett.txt";

#[tokio::test]
async fn a_posted_file_downloads_through_sabnzbd_from_its_nzb() {
    let text = std::fs::read(fetch(&TEXT).await).unwrap();
    let nntp = usenet::boot_nntp().await;
    // Three articles, so SABnzbd joins parts.
    let articles = usenet::articles(NAME, &text, 16 * 1024);
    assert_eq!(articles.len(), 3);
    nntp.post(&articles).await;

    let shared = std::env::temp_dir().join(format!("palantarr-nzb-{}", std::process::id()));
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("viewpoint.nzb"), usenet::nzb(&articles)).unwrap();
    let files = serve_files(&shared, None).await;
    let sab = usenet::boot_sabnzbd(&nntp.bridge_ip()).await;

    let mut stack = TestStack::start().await;
    let id = stack.mount("sabnzbd-integration", json!({ "url": sab.container.base_url, "apiKey": sab.api_key })).await;
    // Its download-health job, run as the scheduler runs it: the download
    // events it has sent, as a subscriber hears them.
    let tick = async || {
        let run = stack.run_job(&id, "download-health").await;
        assert_eq!(run["ok"], true, "download-health: {run}");
        stack.events().into_iter().filter(|e| e.plugin == id && e.kind.starts_with("download."))
    };
    // What was there before isn't news.
    assert_eq!(tick().await.count(), 0);

    let url = format!("http://{}/viewpoint.nzb", files.bridge_ip());
    let receipt =
        stack.call(&id, "download.submit", json!({ "url": url })).await.unwrap_or_else(|e| panic!("submitting: {e}"));
    assert_eq!(receipt["ok"], true, "{receipt}");

    let news = || async { tick().await.find(|e| e.kind != "download.stalled") };
    let done = eventually_within(Duration::from_secs(120), Duration::from_secs(2), news, Option::is_some)
        .await
        .unwrap_or_else(|| panic!("not downloaded in time\nLogs:\n{}", sab.container.logs()));
    assert_eq!(done.kind, "download.completed", "{:?}\nLogs:\n{}", done.payload, sab.container.logs());
    let path = done.payload["path"].as_str().expect("a completed download's path");
    // One file's download is that file, as it was named.
    assert!(path.ends_with(&format!("/{NAME}")), "{}", done.payload);
    let sum = sab.container.exec(&["sha256sum", path]).unwrap();
    assert!(sum.starts_with(TEXT.sha256), "the text's bytes: {sum}");
    let _ = std::fs::remove_dir_all(&shared);
}
