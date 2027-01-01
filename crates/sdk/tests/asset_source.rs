#![cfg(feature = "testing")]
#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

//! A file passed on from the host that has it: a host that fails is asked
//! again, and one that goes on failing is named, with what it said.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use palantarr_sdk::{
    FailureKind,
    http::Client,
    plugin::{AssetSource, PluginError},
    testing::{Answer, Upstream},
};

/// A host whose first `failing` answers are `status`, then the file's
/// first bytes; and how often it's been asked.
async fn host(status: u16, failing: usize) -> (Upstream, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let up = Upstream::start(move |a| {
        if count.fetch_add(1, Ordering::Relaxed) < failing {
            return Answer::status(status);
        }
        assert_eq!(a.header("range"), Some("bytes=0-3"), "asked for the same part each time");
        Answer::text("application/pdf", "%PDF").with_status(206).with_header("content-range", "bytes 0-3/9")
    })
    .await;
    (up, asked)
}

fn file(url: &str) -> AssetSource {
    AssetSource::fetch(Client::new().get(format!("{url}/a.pdf?key=hunter2")), Some("bytes=0-3"), "text/plain")
}

async fn read(source: AssetSource, whole: bool) -> Result<Vec<u8>, PluginError> {
    if whole {
        return Ok(source.bytes().await?.bytes);
    }
    let mut stream = source.stream().await?;
    let mut read = Vec::new();
    while let Some(chunk) = stream.chunks.recv().await {
        read.extend(chunk.unwrap());
    }
    Ok(read)
}

#[tokio::test]
async fn a_host_that_fails_is_asked_again() {
    for whole in [true, false] {
        for status in [500, 502, 503, 504] {
            let (up, asked) = host(status, 1).await;
            assert_eq!(read(file(up.url()), whole).await.unwrap(), b"%PDF", "HTTP {status}, whole: {whole}");
            assert_eq!(asked.load(Ordering::Relaxed), 2);
        }
    }
}

#[tokio::test]
async fn a_host_that_goes_on_failing_is_named_with_what_it_said() {
    for whole in [true, false] {
        let (up, asked) = host(503, usize::MAX).await;
        let said = read(file(up.url()), whole).await.unwrap_err().to_string();
        let name = up.url().strip_prefix("http://").unwrap();
        assert!(said.contains(&format!("{name} returned HTTP 503")), "{said}");
        assert!(!said.contains("hunter2"), "{said}");
        assert_eq!(asked.load(Ordering::Relaxed), 3, "a bound to how often");
    }
}

#[tokio::test]
async fn an_answer_that_would_be_the_same_is_taken_the_first_time() {
    for (status, kind) in [(404, None), (401, Some(FailureKind::Refused)), (429, Some(FailureKind::Limited))] {
        let (up, asked) = host(status, usize::MAX).await;
        let failed = read(file(up.url()), false).await.unwrap_err();
        assert!(failed.to_string().contains(&format!("returned HTTP {status}")), "{failed}");
        let said = if let PluginError::Failed { why, .. } = &failed { Some(why.kind) } else { None };
        assert_eq!((said, asked.load(Ordering::Relaxed)), (kind, 1), "HTTP {status}");
    }
}

#[tokio::test]
async fn a_host_that_cant_be_reached_is_named() {
    let said = read(file("http://127.0.0.1:9"), false).await.unwrap_err().to_string();
    assert!(said.contains("127.0.0.1:9 failed: ") && !said.contains("hunter2"), "{said}");
}

/// How long the file of [`big_host`] is: several times what a hosted plugin
/// may hold in all.
const BIG: usize = 200 << 20;

/// A host with a file of `size` bytes, giving the part a `Range` asks for,
/// or knowing nothing of ranges.
async fn big_host(size: usize, ranges: bool) -> Upstream {
    Upstream::start(move |a| {
        let asked = a.header("range").filter(|_| ranges);
        match palantarr_sdk::http::byte_range(asked, size as u64) {
            Err(_) => Answer::status(416),
            Ok(None) => Answer::text("video/mp4", vec![7; size]),
            Ok(Some((from, to))) => Answer::text("video/mp4", vec![7; (to - from + 1) as usize])
                .with_status(206)
                .with_header("content-range", &format!("bytes {from}-{to}/{size}")),
        }
    })
    .await
}

fn film(up: &Upstream, range: Option<&str>) -> AssetSource {
    AssetSource::fetch(Client::new().get(format!("{}/film.mp4", up.url())), range, "video/mp4")
}

#[tokio::test]
async fn a_file_too_big_to_hold_is_held_a_part_at_a_time() {
    let up = big_host(BIG, true).await;
    for (range, from) in [(None, 0), (Some("bytes=0-"), 0), (Some("bytes=5-"), 5), (Some("bytes=5-199999999"), 5)] {
        let part = film(&up, range).bytes().await.unwrap();
        assert!(!part.bytes.is_empty() && part.bytes.len() <= 8 << 20, "{range:?}: {} bytes held", part.bytes.len());
        let said = format!("bytes {from}-{}/{BIG}", from + part.bytes.len() - 1);
        assert_eq!(part.content_range, Some(said), "{range:?}: said to be a part");
    }
    let few = film(&up, Some("bytes=5-9")).bytes().await.unwrap();
    assert_eq!((few.bytes.len(), few.content_range), (5, Some(format!("bytes 5-9/{BIG}"))));
}

#[tokio::test]
async fn a_small_file_asked_for_whole_is_given_whole() {
    for (size, ranges) in [(0, true), (10, true), (10, false)] {
        let up = big_host(size, ranges).await;
        let whole = film(&up, None).bytes().await.unwrap();
        assert_eq!((whole.bytes.len(), whole.content_range), (size, None), "ranges: {ranges}");
    }
}

#[tokio::test]
async fn a_file_too_big_to_hold_from_a_host_that_gives_no_part_is_refused() {
    let up = big_host(BIG, false).await;
    let said = film(&up, None).bytes().await.map(|f| f.bytes.len()).unwrap_err().to_string();
    assert!(said.contains("over the"), "{said}");
}
