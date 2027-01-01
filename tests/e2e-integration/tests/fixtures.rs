//! Real bytes are fetched once, held to their SHA-256 and kept by it.

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use palantarr_e2e_integration::fixtures::{Fixture, Head, fetch_head_into, fetch_into, keep};
use tokio::io::AsyncWriteExt;

const BYTES: &[u8] = b"a public-domain film, or near enough";
const SHA256: &str = "40e82870641b01cdae1dd969039f807883362e53fe4d2a28daa04167476c74b4";

async fn serve(hits: Arc<AtomicUsize>) -> String {
    let app = axum::Router::new().route(
        "/film",
        axum::routing::get(move || {
            hits.fetch_add(1, Ordering::SeqCst);
            async { BYTES }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/film")
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("palantarr-fixtures-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[tokio::test]
async fn a_fixture_is_fetched_once_and_kept_by_its_hash() {
    let hits = Arc::new(AtomicUsize::new(0));
    let url = serve(hits.clone()).await;
    let d = dir("once");
    let f = Fixture { url: &url, sha256: SHA256 };
    let first = fetch_into(&d, &f).await.unwrap();
    let second = fetch_into(&d, &f).await.unwrap();
    assert_eq!(first, d.join(SHA256));
    assert_eq!(first, second);
    assert_eq!(std::fs::read(&first).unwrap(), BYTES);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn bytes_that_are_not_the_hash_are_refused_and_not_kept() {
    let url = serve(Arc::default()).await;
    let d = dir("wrong");
    let wrong = "0".repeat(64);
    let err = fetch_into(&d, &Fixture { url: &url, sha256: &wrong }).await.unwrap_err();
    assert!(err.contains(&wrong) && err.contains(&sha256_hex(BYTES)), "{err}");
    assert_eq!(std::fs::read_dir(&d).map(|r| r.count()).unwrap_or(0), 0);
}

/// One that sends some of it and goes quiet, its connection left open, is
/// given up on, and nothing of it is kept.
#[tokio::test]
async fn a_server_gone_quiet_is_given_up_on() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/film", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut open, _) = listener.accept().await.unwrap();
        open.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 36\r\n\r\na pu").await.unwrap();
        std::future::pending::<()>().await;
    });
    let d = dir("quiet");
    let f = Fixture { url: &url, sha256: SHA256 };
    let asked = keep(&d, &f, None, Duration::from_millis(100));
    let err = tokio::time::timeout(Duration::from_secs(20), asked).await.expect("given up on").unwrap_err();
    assert!(err.contains(&url), "{err}");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
}

/// A server that ignores the range asked for sends the whole file: only
/// its head is kept, from where it's asked, and held to the hash.
#[tokio::test]
async fn a_fixtures_head_is_its_first_bytes_alone() {
    let url = serve(Arc::default()).await;
    let d = dir("head");
    for from in [0, 9] {
        let head = &BYTES[from..from + 8];
        let sha256 = sha256_hex(head);
        let asked = Head { of: Fixture { url: &url, sha256: &sha256 }, from: from as u64, bytes: 8 };
        let kept = fetch_head_into(&d, &asked).await.unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), head, "from {from}");
    }
}

fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(b))
}
