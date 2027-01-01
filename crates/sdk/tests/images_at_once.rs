#![cfg(feature = "testing")]
#![allow(clippy::unwrap_used)]

//! A page of pictures asked for together: each is held whole, so a plugin
//! has only so many in hand.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use palantarr_sdk::{
    ImageSize, Manifest,
    plugin::{ImageResponse, Plugin, PluginError},
    runtime::{self, IMAGES_AT_ONCE},
    testing,
};

const BYTES: usize = 200_000;

#[derive(Default)]
struct Pictures {
    now: AtomicUsize,
    most: AtomicUsize,
}

#[async_trait::async_trait]
impl Plugin for Pictures {
    fn manifest(&self) -> Manifest {
        Manifest { id: "pictures".into(), name: "Pictures".into(), version: "1".into(), ..Default::default() }
    }

    async fn image(&self, _: &str, _: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.most.fetch_max(self.now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(20)).await;
        self.now.fetch_sub(1, Ordering::SeqCst);
        Ok(Some(ImageResponse::new("image/png", vec![7; BYTES])))
    }
}

#[tokio::test]
async fn a_page_of_pictures_is_answered_so_many_at_a_time_and_each_whole() {
    let plugin = Arc::new(Pictures::default());
    let url = testing::serve(runtime::router(plugin.clone())).await;
    let http = reqwest::Client::new();
    let asked = (0..IMAGES_AT_ONCE * 5).map(async |n| {
        let answer = http.get(format!("{url}/v1/images/cover/{n}")).send().await.unwrap();
        assert_eq!(answer.headers()["content-length"], BYTES.to_string());
        assert_eq!(answer.bytes().await.unwrap(), vec![7; BYTES]);
    });
    futures::future::join_all(asked).await;
    assert_eq!(plugin.most.load(Ordering::SeqCst), IMAGES_AT_ONCE);
}
