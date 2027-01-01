//! What passing big files on costs the server's memory, through a real
//! server: a file many times its container's memory, several readers slower
//! than its source, and readers that go; every byte the process holds
//! counted, its plugin's among them.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use async_trait::async_trait;
use palantarr_api::AssetGrantResponse;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Item, Manifest, MediaAsset, MediaType, OfferedCapability,
    http::byte_range,
    runtime::{AssetStream, Plugin, PluginError},
    service,
    testing::{comes, eventually, memory::Counting},
};

#[global_allocator]
static COUNTING: Counting = Counting;

const MIB: usize = 1 << 20;
/// Four times the server's memory in the chart (`limits.memory`).
const FILE: u64 = 2 << 30;
const PART: usize = 256 << 10;
/// Who reads at once.
const READERS: usize = 8;
/// The most each may have held for it, in the server and its plugin.
const EACH: usize = 8 * MIB;

/// What's read of its files now, and how much has been.
#[derive(Clone, Default)]
struct Read {
    open: Arc<AtomicUsize>,
    given: Arc<AtomicU64>,
}

/// Its title's file, made as it's read.
struct Reels(Read);

#[async_trait]
impl Plugin for Reels {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("reel", "Reels")],
            offers: vec![OfferedCapability::new(service::LOOKUP), OfferedCapability::new(service::ASSETS)],
            ..Manifest::new("reels", "Reels", "1")
        }
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(Some(Item { id: id.into(), media_type: media_type.into(), title: "Reel".into(), ..Default::default() }))
    }

    async fn assets(&self, _: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        Ok(AssetsResponse {
            assets: vec![MediaAsset::new("reel", AssetRole::Primary, "reel.bin", "application/x-reel")],
        })
    }

    async fn asset_stream(&self, _: &str, range: Option<&str>) -> Result<AssetStream, PluginError> {
        let range = byte_range(range, FILE).map_err(|()| PluginError::BadRequest("no such range".into()))?;
        let (from, to) = range.unwrap_or((0, FILE - 1));
        let (tx, chunks) = tokio::sync::mpsc::channel(1);
        let read = self.0.clone();
        read.open.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            let mut left = to + 1 - from;
            while left > 0 {
                let part = vec![7; left.min(PART as u64) as usize];
                let long = part.len() as u64;
                if tx.send(Ok(part)).await.is_err() {
                    break;
                }
                read.given.fetch_add(long, Ordering::SeqCst);
                left -= long;
            }
            read.open.fetch_sub(1, Ordering::SeqCst);
        });
        Ok(AssetStream {
            content_type: "application/x-reel".into(),
            total_size: range.is_none().then_some(FILE),
            content_range: range.map(|(from, to)| format!("bytes {from}-{to}/{FILE}")),
            chunks,
            ..Default::default()
        })
    }
}

/// `READERS` of `url` (a `range` of it), each taking a part now and then.
async fn slowly(url: &str, range: Option<&str>) -> Vec<reqwest::Response> {
    let http = reqwest::Client::new();
    let mut readers = vec![];
    for _ in 0..READERS {
        let asked = range.iter().fold(http.get(url), |r, range| r.header("range", *range));
        let r = asked.send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.status());
        readers.push(r);
    }
    for _ in 0..5 {
        for r in &mut readers {
            assert!(!comes("a part", r.chunk()).await.unwrap().unwrap().is_empty());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    readers
}

#[tokio::test(flavor = "multi_thread")]
async fn a_big_file_is_passed_on_as_its_read_and_let_go_with_its_reader() {
    let server = common::Server::start(None, false).await;
    let read = Read::default();
    assert!(server.register(Reels(read.clone()), None).await.status().is_success());
    let of = |what: &str| format!("{}/api/v1/downloads/reels/reel/1/{what}", server.ui);
    let granted = reqwest::Client::new().post(of("grant/reel")).send().await.unwrap();
    let granted: AssetGrantResponse = granted.json().await.unwrap();
    let granted = format!("{}{}", server.ui, granted.url);

    let from_far = format!("bytes={}-", FILE / 2);
    for (url, range) in [
        (of("file/reel"), None),
        (of("file/reel"), Some(from_far.as_str())),
        (granted.clone(), None),
        (granted, Some(&from_far)),
        (of("bundle"), None),
    ] {
        let held = Counting::from_here();
        read.given.store(0, Ordering::SeqCst);
        let readers = slowly(&url, range).await;
        assert_eq!(read.open.load(Ordering::SeqCst), READERS, "{url}");
        let most = Counting::most().saturating_sub(held);
        assert!(most < READERS * EACH, "{url} {range:?}: {} MiB held for {READERS} readers", most / MIB);
        assert!(read.given.load(Ordering::SeqCst) < FILE, "{url}: no reader was slower than its source");
        drop(readers);
        eventually(async || read.open.load(Ordering::SeqCst), |open| *open == 0).await;
    }
}
