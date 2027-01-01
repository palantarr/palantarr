//! The dev stack's real media (`deploy/dev/media.json`) is as its seed says:
//! the pictures and files its sources give are there, streamed from their own
//! sites.

use std::{collections::BTreeMap, time::Duration};

use palantarr_e2e_integration::TestStack;
use palantarr_sdk::testing::eventually_within;
use serde_json::json;

/// Every file the dev stack's open directories put in its library
/// (`deploy/dev/media.json`) shows a picture and opens, streamed from its
/// own site.
#[tokio::test]
async fn the_dev_stacks_open_directories_show_covers_and_open() {
    let seed: serde_json::Value = serde_json::from_str(include_str!("../../../deploy/dev/media.json")).unwrap();
    let mut settings = seed["settings"]["palantarr-http-directory"].clone();
    let shelved = |s: &serde_json::Value| s["library"] != json!(false);
    settings["sources"].as_array_mut().unwrap().retain(shelved);
    let mut stack = TestStack::start().await;
    stack.mount("palantarr-http-directory", settings.clone()).await;

    // A site slow to list its files is asked again.
    let shelf = || async { stack.get_json("library/page?limit=100").await.1 };
    let sources = settings["sources"].as_array().unwrap().len();
    let all = |l: &serde_json::Value| l["rows"].as_array().is_some_and(|r| r.len() == sources);
    let library = eventually_within(Duration::from_secs(180), Duration::from_secs(5), shelf, all).await;
    assert!(all(&library), "a file each: {library}");
    let items = library["rows"].as_array().unwrap();
    for item in items {
        let image = item["image"].as_str().unwrap_or_else(|| panic!("no cover: {item}"));
        let (content_type, bytes) = stack.image(image).await;
        assert!(
            content_type.starts_with("image/") && bytes.len() > 1000,
            "{image}: {content_type}, {} bytes",
            bytes.len()
        );
        assert_eq!(stack.first_bytes(item).await.len(), 16, "{item}");
    }
}

/// Every cover the dev stack's indexers give a manager for the files it
/// fetches, streamed from its own site.
#[tokio::test]
async fn the_dev_stacks_indexers_show_the_covers_of_what_they_offer() {
    let seed: serde_json::Value = serde_json::from_str(include_str!("../../../deploy/dev/media.json")).unwrap();
    let mut stack = TestStack::start().await;
    for (plugin, listed) in [("palantarr-http-directory", "sources"), ("github-integration", "projects")] {
        let mut settings = seed["settings"][plugin].clone();
        settings[listed].as_array_mut().unwrap().retain(|s| s["media_type"] == "game" && s["cover"].is_string());
        let given = settings[listed].as_array().unwrap().len();
        stack.mount(plugin, settings).await;

        let feed = || async { stack.call(plugin, "indexer.search", json!({ "query": "", "limit": 500 })).await };
        // One of each source.
        let ids = |found: &Result<serde_json::Value, _>| -> BTreeMap<String, String> {
            let results = found.as_ref().ok().and_then(|f| f["results"].as_array().cloned()).unwrap_or_default();
            let named = results.iter().filter_map(|r| r["external_ids"][plugin].as_str());
            named.map(|id| (id.split(':').next().unwrap_or(id).to_owned(), id.to_owned())).collect()
        };
        let enough = |found: usize| found >= given;
        let found = eventually_within(Duration::from_secs(180), Duration::from_secs(5), feed, |f| enough(ids(f).len()));
        let found = ids(&found.await);
        assert!(enough(found.len()), "{plugin}: {found:?} of {given}");
        for id in found.values() {
            let lookup =
                json!({ "items": [{ "media_type": "game", "external_ids": { plugin: id }, "roles": ["cover"] }] });
            let art = stack.call(plugin, "artwork", lookup).await.unwrap();
            let reference = art[0]["roles"]["cover"].as_str().unwrap_or_else(|| panic!("{id}: {art}"));
            let path = palantarr_sdk::parse_image_ref(reference).unwrap();
            let (content_type, bytes) = stack.image(&format!("/api/v1/plugins/{plugin}/images/{path}")).await;
            assert!(content_type.starts_with("image/") && bytes.len() > 1000, "{id}: {content_type}, {}", bytes.len());
        }
    }
}
