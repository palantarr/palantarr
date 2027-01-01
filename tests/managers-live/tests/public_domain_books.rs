//! Public-domain books as real files, paired with the catalogue entries
//! they come from: Project Gutenberg's EPUB and LibriVox's recording (both
//! as the Internet Archive keeps them, originals whose bytes don't change)
//! and Standard Ebooks' EPUB, shelved in Audiobookshelf. Each file is named
//! for nothing, so what Audiobookshelf calls it is read from its bytes.
//! LibriVox's own download, a zip made on request, fetched by palantarr's
//! HTTP downloader, holds the recording its pinned zip does.

use std::time::Duration;

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{Fixture, GUTENBERG_EPUB, STANDARD_EBOOKS_EPUB, fetch},
    seed,
};
use palantarr_sdk::testing::eventually_within;
use serde_json::{Value, json};

/// Project Gutenberg's "Viewpoint" ([`GUTENBERG_EPUB`]), its EBook #23563.
const GUTENBERG_ITEM: &str = "23563";

/// LibriVox's Gettysburg Address (its catalogue's 389), the recording the
/// reader uploaded.
const LIBRIVOX_BOOK: &str = "389";
const LIBRIVOX_ITEM: &str = "gettysburg_shurtagal_librivox";
const LIBRIVOX_MP3: Fixture = Fixture {
    url: "https://archive.org/download/gettysburg_shurtagal_librivox/Gettysburg_Address_Lincoln.mp3",
    sha256: "b5469e97cb23748429a5c94ef4e7223e2907cc90ffc1ce4fb34670a3f3cd003d",
};
/// LibriVox's download is a zip the Archive makes on request, stamped with
/// the time it's made, so its bytes differ each time. The item's own zip
/// of the same recording (made in 2006) is pinned instead, and what the
/// download holds is held to it.
const LIBRIVOX_ZIP: Fixture = Fixture {
    url: "https://archive.org/download/gettysburg_shurtagal_librivox/gettysburg_shurtagal_librivox_64kb_mp3.zip",
    sha256: "88a305b64d1653323ccea6fbf4c507245cdefc2b63b1954e3d3b1deb8d22543b",
};

#[tokio::test]
async fn public_domain_books_are_read_from_their_own_bytes() {
    let shelf = std::env::temp_dir().join(format!("palantarr-books-{}", std::process::id()));
    for (folder, file, fixture) in [
        ("1", "book.epub", &GUTENBERG_EPUB),
        ("2", "book.epub", &STANDARD_EBOOKS_EPUB),
        ("3", "book.mp3", &LIBRIVOX_MP3),
    ] {
        std::fs::create_dir_all(shelf.join(folder)).unwrap();
        std::fs::copy(fetch(fixture).await, shelf.join(folder).join(file)).unwrap();
    }
    let up = seed::audiobookshelf_of(shelf).await;

    let mut stack = TestStack::start().await;
    let shelf = stack.mount("audiobookshelf-integration", json!({ "url": up.url(), "token": up.secret })).await;
    let gutenberg = stack.mount("gutenberg-integration", json!({})).await;
    let librivox = stack.mount("librivox-integration", json!({})).await;

    let library = stack.call(&shelf, "library", json!({})).await.unwrap();
    let held = |title: &str| {
        let items = library.as_array().unwrap();
        items.iter().find(|i| i["title"] == title).unwrap_or_else(|| panic!("no {title} in {library:#}")).clone()
    };

    // The EPUBs are books, titled by their own metadata.
    let viewpoint = held("Viewpoint");
    assert_eq!(viewpoint["media_type"], "book", "{viewpoint}");
    let screw = held("The Turn of the Screw");
    assert_eq!(screw["media_type"], "book", "{screw}");
    assert_eq!(screw["fields"]["author"], json!(["Henry James"]), "{screw}");

    // The recording is an audiobook, titled by its tags, its length its own.
    let speech = held("Speeches of Lincoln");
    assert_eq!(speech["media_type"], "audiobook", "{speech}");
    assert!(speech["fields"]["runtime"].as_u64() > Some(0), "a real stream has a length: {speech}");

    // Each catalogue names the item its file came from.
    let lookup = |media_type: &str, id: &str| json!({ "media_type": media_type, "item_id": id });
    let book = stack.call(&gutenberg, "lookup", lookup("book", GUTENBERG_ITEM)).await.unwrap();
    assert_eq!(book["title"], "Viewpoint", "{book}");
    let audiobook = stack.call(&librivox, "lookup", lookup("audiobook", LIBRIVOX_BOOK)).await.unwrap();
    assert_eq!(audiobook["title"], "Gettysburg Address", "LibriVox's 389: {audiobook}");
    let zip = audiobook["fields"]["download_url"].as_str().unwrap_or_default();
    assert!(zip.contains(&format!("/{LIBRIVOX_ITEM}/")), "LibriVox's download: {audiobook}");

    // Downloaded by palantarr's own downloader, it holds the pinned zip's
    // recording: its name, size and CRC.
    let saved = std::env::temp_dir().join(format!("palantarr-librivox-{}", std::process::id()));
    std::fs::create_dir_all(&saved).unwrap();
    let http = stack.mount("palantarr-http-download", json!({ "downloadDir": saved.to_string_lossy() })).await;
    let submit = json!({ "url": zip, "name": "librivox.zip", "media_type": "audiobook", "category": "e2e" });
    let receipt = stack.call(&http, "download.submit", submit).await.unwrap();
    assert_eq!(receipt["ok"], true, "{receipt}");
    let queue = || async { stack.call(&http, "queue", json!({})).await.unwrap() };
    let settled = |q: &Value| matches!(q["items"][0]["status"].as_str(), Some("completed" | "failed"));
    let queue = eventually_within(Duration::from_secs(300), Duration::from_secs(2), queue, settled).await;
    assert_eq!(queue["items"][0]["status"], "completed", "LibriVox's download, {zip}: {queue}");
    let path = queue["items"][0]["path"].as_str().expect("a completed download's path");
    let requested = std::fs::read(path).unwrap();
    let pinned = std::fs::read(fetch(&LIBRIVOX_ZIP).await).unwrap();
    let held = |bytes: &[u8]| {
        palantarr_probe::archive_reader(&mut std::io::Cursor::new(bytes), bytes.len() as u64)
            .unwrap()
            .expect("a zip")
            .entries
    };
    let recording = held(&pinned);
    assert_eq!(recording.len(), 1, "{recording:?}");
    assert_eq!(held(&requested), recording, "LibriVox's download, {zip}");
}
