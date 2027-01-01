#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Who takes requests is the server's answer for each media type: the
//! plugins offering `request` for it, set up and switched on, in the
//! admin's order. Not every media type a plugin has.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{runtime::Plugin, service};
use serde_json::{Value, json};

mod common;

#[test]
fn it_declares_it_asks_who_takes_requests() {
    assert!(Requests.manifest().needs.iter().any(|n| n.capability == service::REQUEST));
}

#[tokio::test]
async fn a_plugin_takes_requests_only_for_the_types_the_server_says() {
    let mock = common::start(&[], i64::MAX).await;

    let r = mock.get("takers").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let takers: Value = r.json().unwrap();
    assert_eq!(
        takers,
        json!({
            "films-a": { "name": "The films-a", "media_types": ["movie"], "parts": [] },
            "films-b": { "name": "The films-b", "media_types": ["movie"], "parts": [] },
        })
    );

    mock.served.stop();
}

#[tokio::test]
async fn the_types_to_ask_for_are_those_someone_takes_requests_for() {
    let mock = common::start(&[], i64::MAX).await;

    // Series are offered, but nobody takes requests for them.
    let r = mock.get("types").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let types: Value = r.json().unwrap();
    assert_eq!(types, json!({ "media_types": ["movie"] }));

    mock.served.stop();
}

#[tokio::test]
async fn a_request_naming_none_goes_to_the_admins_first_taker() {
    let mock = common::start(&[], i64::MAX).await;

    let r = mock.ask(&json!({"plugin": "auto", "media_type": "movie", "item_id": "7", "title": "Seven"})).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let asked: Value = r.json().unwrap();
    assert_eq!(asked["plugin"], "films-b");

    // Nobody takes series: refused, not kept.
    let r = mock.ask(&json!({"plugin": "auto", "media_type": "series", "item_id": "8", "title": "Eight"})).await;
    assert_eq!(r.status(), 422, "{}", r.text());
    assert!(r.text().contains("no plugin takes requests for series"), "{}", r.text());

    mock.served.stop();
}
