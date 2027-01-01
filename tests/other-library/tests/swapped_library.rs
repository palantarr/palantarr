//! The library plugin swapped for another of another id: nothing left names
//! the one that's gone. A real server and real plugins, `library` not among
//! them.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_plugin_calendar::Calendar;
use palantarr_plugin_demo_books::DemoBooks;
use palantarr_plugin_other_library::{ID, OtherLibrary, VIEW};
use palantarr_plugin_search::Search;
use palantarr_sdk::testing::eventually;
use palantarr_stack_tests::Server;
use serde_json::Value;

async fn get(s: &Server, path: &str) -> Value {
    let answer = reqwest::get(format!("{}/api/v1/{path}", s.ui)).await.unwrap();
    assert!(answer.status().is_success(), "{path}: {}", answer.status());
    answer.json().await.unwrap()
}

/// Every plugin but the usual library, and the contributions once all are in.
async fn swapped() -> (Server, Value) {
    let s = Server::start(None, false).await;
    s.run(OtherLibrary).await;
    s.run(Calendar).await;
    s.run(Search).await;
    s.run(DemoBooks::default()).await;
    let has = |c: &Value, list: &str, plugin: &str| {
        c[list].as_array().is_some_and(|l| l.iter().any(|x| x["plugin"] == plugin))
    };
    let c = eventually(
        || get(&s, "contributions"),
        |c| {
            has(c, "views", ID)
                && has(c, "views", "calendar")
                && has(c, "views", "search")
                && has(c, "fills", "demo-books")
        },
    )
    .await;
    (s, c)
}

/// The value of `name` in a `#view?` link.
fn param<'a>(link: &'a str, name: &str) -> Option<&'a str> {
    link.strip_prefix("#view?")?.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
}

/// Whether view `v` takes a media type and reads `what`, as the app finds
/// the one a `#view?reads=` link opens (`web/lib/reading.js`).
fn browses(v: &Value, what: &str) -> bool {
    v["by_media_type"] == true && v["reads"].as_array().is_some_and(|r| r.iter().any(|r| r == what))
}

/// Every `link` anywhere in `v`.
fn links(v: &Value, into: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            into.extend(o.get("link").and_then(Value::as_str).map(String::from));
            o.values().for_each(|v| links(v, into));
        }
        Value::Array(a) => a.iter().for_each(|v| links(v, into)),
        _ => {}
    }
}

#[tokio::test]
async fn the_one_view_browsing_the_library_is_the_replacement() {
    let (_s, c) = swapped().await;
    let browsing: Vec<_> = c["views"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| browses(v, "library"))
        .map(|v| (v["plugin"].as_str().unwrap(), v["id"].as_str().unwrap()))
        .collect();
    assert_eq!(browsing, [(ID, VIEW)]);
}

#[tokio::test]
async fn the_merged_library_still_answers() {
    let (s, _) = swapped().await;
    assert!(get(&s, "library/page?limit=5").await["total"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn every_home_tile_opens_and_links_to_a_view_that_is_here() {
    let (s, c) = swapped().await;
    let views = c["views"].as_array().unwrap();
    let mut checked = 0;
    for f in c["fills"].as_array().unwrap().iter().filter(|f| f["slot"] == "home.widget") {
        if f["content"]["kind"] == "component" {
            continue;
        }
        let (plugin, id) = (f["plugin"].as_str().unwrap(), f["id"].as_str().unwrap());
        let mut found = vec![];
        links(&get(&s, &format!("fills/{plugin}/{id}")).await, &mut found);
        for link in found {
            let (named, reads) = (param(&link, "plugin"), param(&link, "reads"));
            let opens = |v: &&Value| match (named, reads) {
                (Some(plugin), _) => v["plugin"] == plugin && v["id"].as_str() == param(&link, "id"),
                (None, Some(what)) => browses(v, what),
                (None, None) => false,
            };
            if named.is_none() && reads.is_none() {
                continue;
            }
            checked += 1;
            assert_eq!(views.iter().filter(opens).count(), 1, "{plugin}/{id} links to {link}: one view here opens it");
        }
    }
    assert!(checked > 0, "no tile had a link to check");
}
