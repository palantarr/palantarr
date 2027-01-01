#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A request's or a follow's cover is another plugin's image. A screen in a
//! frame shows only its own plugin's images: Requests keeps where the image
//! lives (the plugin serving it, and its reference there), hands it out as
//! its own, and streams it from that plugin through the server, as its
//! approved need of `artwork` allows.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    KEY_HEADER, http,
    http::Method::{Get, Post},
    runtime::{ImageResponse, Plugin},
    service,
    testing::{FakeServer, Serving},
};
use serde_json::{Value, json};

mod common;

const ADA: &str = "ada@example.com";
const FOLLOWER: Option<&str> = Some("request");
/// A cover as the browser has it: the films plugin's, through the server.
const SERVED: &str = "/api/v1/plugins/films/images/poster/d%201.jpg";
/// The same cover, as Requests hands it out.
const RELAYED: &str = "/api/v1/plugins/palantarr-requests/images/relay/artwork/movie/films/poster/d%201.jpg";

/// Follows a movie with `image`, as Ada.
async fn follow(requests: &Serving, item_id: &str, image: &str) {
    let item = json!({ "plugin": "films", "media_type": "movie", "item_id": item_id, "title": "Dune", "image": image });
    let r = requests.call(Post, "/v1/app/follow", FOLLOWER, Some(&item)).await;
    assert_eq!(r.status(), 200, "{}", r.text());
}

/// Requests' own image `reference` (`GET /v1/images/{reference}`), as the server reads it.
async fn image(plugin: &str, key: &str, reference: &str) -> http::Response {
    http::Client::new().get(format!("{plugin}/v1/images/{reference}")).header(KEY_HEADER, key).send().await.unwrap()
}

#[test]
fn it_declares_the_need_it_relays_covers_under() {
    assert!(Requests.manifest().needs.iter().any(|n| n.capability == service::ARTWORK && n.media_types.is_empty()));
}

#[tokio::test]
async fn a_followed_cover_is_kept_as_its_source_handed_out_as_its_own_and_streamed_from_the_source() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    let mut cover = ImageResponse::new("image/jpeg", b"jpeg bytes".to_vec());
    cover.cache_control = Some("public, max-age=86400".into());
    cover.etag = Some("\"v1\"".into());
    server.serve_image("films", "poster/d 1.jpg", cover);
    follow(&requests, "1", SERVED).await;

    // Kept as where it lives, not as a path to load.
    let kept = server.host().store_of(ADA).list_all::<Value>("follows", "", None).await.unwrap();
    assert_eq!(kept[0].value["cover"], json!({ "plugin": "films", "image": "plugin-image:poster/d 1.jpg" }));
    assert_eq!(kept[0].value.get("image"), None);

    let listed: Value = requests.call(Get, "/v1/app/follows", FOLLOWER, None).await.json().unwrap();
    assert_eq!(listed["follows"][0]["image"], RELAYED);

    let served = image(requests.url(), "fake-key", "relay/artwork/movie/films/poster/d%201.jpg").await;
    assert_eq!(served.status(), 200);
    assert_eq!(served.header("content-type"), Some("image/jpeg"));
    assert_eq!(served.header("cache-control"), Some("public, max-age=86400"), "the source's caching, passed on");
    assert_eq!(served.header("etag"), Some("\"v1\""));
    assert_eq!(served.bytes(), b"jpeg bytes");
    let (plugin, reference, query) = server.image_reads().pop().unwrap();
    assert_eq!((plugin.as_str(), reference.as_str()), ("films", "poster/d 1.jpg"));
    assert_eq!(query.get("capability").map(String::as_str), Some("artwork"));
    assert_eq!(query.get("media_type").map(String::as_str), Some("movie"));

    // Only what it relays: no other capability's images, nor one the source hasn't.
    assert_eq!(image(requests.url(), "fake-key", "relay/discover/movie/films/poster/d%201.jpg").await.status(), 404);
    assert_eq!(server.image_reads().len(), 1, "never asked");
    assert_eq!(image(requests.url(), "fake-key", "relay/artwork/movie/films/poster/gone.jpg").await.status(), 404);
}

#[tokio::test]
async fn a_cover_relayed_elsewhere_is_kept_as_its_source_a_url_as_it_is_and_anything_else_not_at_all() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    // Another plugin's relay of the films plugin's cover (a Discover card's).
    follow(&requests, "1", "/api/v1/plugins/activity/images/relay/discover/movie/films/poster/d%201.jpg").await;
    follow(&requests, "2", "https://img.example/2.jpg").await;
    follow(&requests, "3", "/elsewhere/3.png").await;

    let listed: Value = requests.call(Get, "/v1/app/follows", FOLLOWER, None).await.json().unwrap();
    let by_item =
        |id: &str| listed["follows"].as_array().unwrap().iter().find(|f| f["item_id"] == id).unwrap()["image"].clone();
    assert_eq!(by_item("1"), RELAYED);
    assert_eq!(by_item("2"), "https://img.example/2.jpg", "a URL is the browser's to load");
    assert_eq!(by_item("3"), Value::Null, "nothing a browser could be shown");
}

#[tokio::test]
async fn a_requests_cover_is_kept_as_its_source_and_handed_out_as_its_own() {
    let mock = common::start(&[], i64::MAX).await;

    let asked =
        json!({ "plugin": "films-b", "media_type": "movie", "item_id": "d1", "title": "Dune", "image": SERVED });
    let r = mock.ask(&asked).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let shown: Value = r.json().unwrap();
    assert_eq!(shown["image"], RELAYED);

    let key = shown["key"].as_str().unwrap();
    assert_eq!(mock.doc(key)["cover"], json!({ "plugin": "films", "image": "plugin-image:poster/d 1.jpg" }));

    mock.served.stop();
}
