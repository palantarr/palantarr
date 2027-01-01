#![cfg(feature = "testing")]
#![allow(clippy::unwrap_used)]

//! An image is held whole, so only so much of one is read, whatever answers
//! it: past it, it's refused, saying so.

use std::sync::Arc;

use palantarr_sdk::{
    IMAGE_MAX_BYTES, ImageSize, Manifest,
    http::Client,
    plugin::{ImageResponse, Plugin, PluginError},
    runtime,
    testing::{self, Answer, Upstream},
};

/// Passes on the image its upstream has, but `made`, which is its own.
struct Pictures(String);

#[async_trait::async_trait]
impl Plugin for Pictures {
    fn manifest(&self) -> Manifest {
        Manifest { id: "pictures".into(), name: "Pictures".into(), version: "1".into(), ..Default::default() }
    }

    async fn image(&self, reference: &str, _: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        if reference == "made" {
            return Ok(Some(ImageResponse::new("image/png", vec![1; IMAGE_MAX_BYTES + 1])));
        }
        let answer =
            Client::new().get(format!("{}/{reference}", self.0)).send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(answer, "image/png")
    }
}

#[tokio::test]
async fn an_image_over_the_limit_is_refused_and_says_so() {
    let up = Upstream::start(|asked| {
        let bytes = if asked.path == "/most" { IMAGE_MAX_BYTES } else { IMAGE_MAX_BYTES + 1 };
        Answer::text("image/png", vec![1; bytes])
    })
    .await;
    let url = testing::serve(runtime::router(Arc::new(Pictures(up.url().to_owned())))).await;
    let image = async |reference: &str| reqwest::get(format!("{url}/v1/images/{reference}")).await.unwrap();
    for over in ["over", "made"] {
        let refused = image(over).await;
        assert_eq!(refused.status(), 502, "{over}");
        let why = refused.text().await.unwrap();
        assert!(why.contains("the image is over 16 MiB"), "{over}: {why}");
    }
    assert_eq!(image("most").await.bytes().await.unwrap().len(), IMAGE_MAX_BYTES);
    let whole = Client::new().get(format!("{}/over", up.url())).send().await.unwrap();
    assert_eq!(whole.into_bytes().len(), IMAGE_MAX_BYTES + 1, "anything else is read as before");
}
