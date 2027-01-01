#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! What a user follows is theirs: kept by their id, listed and unfollowed
//! by them alone.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    http::Method::{Get, Post},
    testing::FakeServer,
};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const FOLLOWER: Option<&str> = Some("request");

#[tokio::test]
async fn a_follow_is_the_followers_own() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    let item = json!({ "plugin": "shelf", "media_type": "thing", "item_id": "1", "title": "A thing",
                       "external_ids": { "ref": "alpha" } });
    let r = requests.call(Post, "/v1/app/follow", FOLLOWER, Some(&item)).await;
    assert_eq!(r.status(), 200, "{}", r.text());

    // Kept as Ada's, nowhere else.
    let host = server.host();
    let hers = host.store_of(ADA).list_all::<Value>("follows", "", None).await.unwrap();
    assert_eq!(hers.len(), 1);
    assert_eq!(hers[0].value["item_id"], "1");
    assert_eq!(hers[0].value["external_ids"], json!({ "ref": "alpha" }), "by which its other copies are known");
    assert!(host.store().list_all::<Value>("follows", "", None).await.unwrap().is_empty());
    assert_eq!(host.store_users("follows").await.unwrap(), [ADA]);

    let listed: Value = requests.call(Get, "/v1/app/follows", FOLLOWER, None).await.json().unwrap();
    let key = listed["follows"][0]["key"].as_str().unwrap().to_owned();
    assert_eq!(listed["follows"][0]["title"], "A thing");

    let r = requests.call(Post, "/v1/app/unfollow", FOLLOWER, Some(&json!({ "key": key }))).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert!(host.store_of(ADA).list_all::<Value>("follows", "", None).await.unwrap().is_empty());
}
