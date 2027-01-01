//! A path is what it says: one with a dot segment (`.` or `..`, raw or
//! percent-encoded) is refused, never routed as written. A proxy in front
//! resolves the segments to choose where a request goes, and the server
//! would route the unresolved path elsewhere: past a login the proxy
//! skipped for the path it resolved.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The status of a GET of `path` sent exactly as written (an HTTP client
/// would resolve its dot segments first).
async fn raw_get(base: &str, path: &str) -> u16 {
    let addr = base.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer.split(' ').nth(1).unwrap().parse().unwrap()
}

#[tokio::test]
async fn a_path_with_a_dot_segment_is_refused() {
    let s = common::Server::start(None, false).await;
    for path in [
        "/api/v1/public/../plugins",
        "/api/v1/asset-grants/x/../../plugins",
        "/api/v1/asset-grants/%2e%2e/plugins",
        "/api/v1/session-grants/x/../../plugins",
        "/api/v1/asset-grants/%2E%2e/plugins",
        "/api/v1/./plugins",
        "/api/v1/plugins/..",
        "/api/v1/plugins?x=1/../",
    ] {
        let want = if path.contains('?') { 200 } else { 400 };
        assert_eq!(raw_get(&s.ui, path).await, want, "{path}");
    }
    // Dots inside a segment are a name, not a step.
    assert_eq!(raw_get(&s.ui, "/api/v1/plugins").await, 200);
    assert_ne!(raw_get(&s.ui, "/api/v1/plugins/a..b").await, 400);
}
