//! That the contract's check of how files are handed on tells a plugin that
//! holds one from a plugin that passes it on.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, Item, LibraryQuery, Manifest, MediaAsset, MediaType, OfferedCapability,
    http::Client,
    plugin::{AssetBytes, AssetSource},
    runtime::{self, AssetStream, Plugin, PluginError},
    service,
    testing::{Answer, Upstream},
};
use palantarr_stack_tests::contract::{READERS, passes_files_on};

/// Longer than what's let be held for all its readers together.
const FILE: u64 = 64 << 20;

/// Serves its one title's file, which is at `url`: held whole, or passed on.
struct Reel {
    url: String,
    holds: bool,
}

#[async_trait]
impl Plugin for Reel {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("reel", "Reels")],
            offers: vec![OfferedCapability::new(service::LIBRARY), OfferedCapability::new(service::ASSETS)],
            ..Manifest::new("reels", "Reels", "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item { id: "1".into(), media_type: "reel".into(), title: "Reel".into(), ..Default::default() }])
    }

    async fn assets(&self, _: &str, _: &str) -> Result<AssetsResponse, PluginError> {
        Ok(AssetsResponse { assets: vec![MediaAsset::new("a/reel", AssetRole::Primary, "reel.bin", "a/reel")] })
    }

    async fn asset_stream(&self, _: &str, _: Option<&str>) -> Result<AssetStream, PluginError> {
        let request = Client::new().get(&self.url);
        if !self.holds {
            return AssetSource::fetch(request, None, "a/reel").stream().await;
        }
        let whole = request.send().await.map_err(PluginError::upstream)?.into_bytes();
        Ok(AssetStream::whole(AssetBytes::new("a/reel", whole)))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_holds_a_file_is_told_from_one_that_passes_it_on() {
    let up = Upstream::start(|_| Answer::file("a/reel", FILE)).await;
    for holds in [false, true] {
        let url = palantarr_sdk::testing::serve(runtime::router(std::sync::Arc::new(Reel {
            url: up.url().to_owned(),
            holds,
        })))
        .await;
        let read = async || palantarr_conformance::read_slowly(&url, None, READERS).await;
        let said = passes_files_on(read, || up.sending()).await;
        if holds {
            let why = said.unwrap_err();
            assert!(why.contains("held for 8 slow readers"), "{why}");
        } else {
            assert_eq!(said, Ok(true));
        }
    }
}
