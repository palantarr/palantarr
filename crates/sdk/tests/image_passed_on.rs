#![cfg(feature = "testing")]

//! An upstream's answer to an image, passed on as a plugin's.

use palantarr_sdk::{
    http::Client,
    plugin::ImageResponse,
    testing::{Answer, Upstream},
};

#[tokio::test]
async fn an_image_keeps_its_type_and_caching_and_a_missing_one_is_none() {
    let up = Upstream::start(|asked| match asked.path.as_str() {
        "/cover" => Answer::text("image/webp", b"RIFF".to_vec())
            .with_header("cache-control", "max-age=60")
            .with_header("etag", "\"v1\""),
        "/bare" => Answer::text("", b"img".to_vec()),
        "/gone" => Answer::status(404),
        _ => Answer::status(500),
    })
    .await;
    let get = |path: &str| Client::new().get(format!("{}{path}", up.url())).send();

    let cover = ImageResponse::passed_on(get("/cover").await.unwrap(), "image/jpeg").unwrap().unwrap();
    assert_eq!(cover.content_type, "image/webp");
    assert_eq!(cover.body, b"RIFF");
    assert_eq!((cover.cache_control.as_deref(), cover.etag.as_deref()), (Some("max-age=60"), Some("\"v1\"")));

    let bare = ImageResponse::passed_on(get("/bare").await.unwrap(), "image/png").unwrap().unwrap();
    assert_eq!(bare.content_type, "image/png", "its fallback, with no type given");

    assert_eq!(ImageResponse::passed_on(get("/gone").await.unwrap(), "image/jpeg").unwrap(), None);
    assert!(ImageResponse::passed_on(get("/broken").await.unwrap(), "image/jpeg").is_err());
}
