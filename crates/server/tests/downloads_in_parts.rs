//! A plugin that holds no more than a part of a file (a hosted one) answers
//! a whole file's request with its first part: whoever asked still gets the
//! whole file, or an error, never a part passed off as it.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Item, Manifest, MediaAsset, MediaType, OfferedCapability,
    runtime::{AssetBytes, Plugin, PluginError},
    service,
};

const FILE: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
/// The most it answers at once.
const PART: usize = 10;

/// Its one item's files: `film`, and `changed`, another file by its second
/// part.
#[derive(Default)]
struct InParts {
    asked: AtomicUsize,
}

#[async_trait]
impl Plugin for InParts {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "parts".into(),
            name: "Parts".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::LOOKUP), OfferedCapability::new(service::ASSETS)],
            ..Default::default()
        }
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(Some(Item { id: id.into(), media_type: media_type.into(), title: id.into(), ..Default::default() }))
    }

    async fn assets(&self, _media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        Ok(AssetsResponse {
            assets: vec![MediaAsset::new(item_id, AssetRole::Primary, format!("{item_id}.mkv"), "video/x-matroska")],
        })
    }

    async fn asset(&self, id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        let nth = self.asked.fetch_add(1, Ordering::SeqCst);
        let (start, end) =
            range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')).unwrap_or(("0", ""));
        let start: usize = start.parse().unwrap();
        let end = end.parse().unwrap_or(FILE.len() - 1).min(start + PART - 1).min(FILE.len() - 1);
        Ok(AssetBytes {
            bytes: FILE[start..=end].to_vec(),
            content_type: "video/x-matroska".into(),
            filename: None,
            total_size: Some(FILE.len() as u64),
            content_range: Some(format!("bytes {start}-{end}/{}", FILE.len())),
            etag: Some(if id == "changed" { format!("\"{nth}\"") } else { "\"one\"".into() }),
        })
    }
}

async fn asked(server: &common::Server, path: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().get(format!("{}/api/v1/downloads/parts/movie/{path}", server.ui))
}

async fn started() -> common::Server {
    let server = common::Server::start(None, false).await;
    assert!(server.register(InParts::default(), None).await.status().is_success());
    server
}

#[tokio::test]
async fn a_file_answered_in_parts_downloads_whole() {
    let server = started().await;
    let r = asked(&server, "film/file/film").await.send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-length"], FILE.len().to_string().as_str());
    assert!(!r.headers().contains_key("content-range"));
    assert_eq!(r.bytes().await.unwrap(), FILE);

    let bundle = asked(&server, "film/bundle").await.send().await.unwrap().bytes().await.unwrap();
    assert!(bundle.windows(FILE.len()).any(|w| w == FILE), "whole in a bundle too");
}

#[tokio::test]
async fn a_range_is_answered_with_the_part_the_plugin_gave() {
    let server = started().await;
    let r = asked(&server, "film/file/film").await.header("range", "bytes=5-").send().await.unwrap();
    assert_eq!(r.status(), 206);
    assert_eq!(r.headers()["content-range"], "bytes 5-14/36");
    assert_eq!(r.bytes().await.unwrap(), FILE[5..15]);
}

#[tokio::test]
async fn a_file_that_changes_between_its_parts_fails_rather_than_mix_two() {
    let server = started().await;
    let r = asked(&server, "changed/file/changed").await.send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.bytes().await.is_err());
}
