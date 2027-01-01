//! The library's paging, held to its corpus (`library_page_cases.json`),
//! which the demo's copy (`web/lib/library-page.js`) is held to as well.

use std::collections::BTreeMap;

use palantarr_sdk::{Field, FromPlugin, Item, ProgressItem};
use palantarr_server::{
    library_page::{PageQuery, page},
    media::{Shared, held},
    shelves::Places,
};
use serde_json::Value;

#[test]
fn the_library_page_matches_its_corpus() {
    let corpus: Value = serde_json::from_str(include_str!("library_page_cases.json")).unwrap();
    let items: Vec<FromPlugin<Item>> = serde_json::from_value(corpus["library"]["items"].clone()).unwrap();
    let items = held(items);
    let fields: Vec<Field> = serde_json::from_value(corpus["library"]["fields"].clone()).unwrap();
    let said: Vec<FromPlugin<ProgressItem>> = serde_json::from_value(corpus["library"]["places"].clone()).unwrap();
    let places = Places::new(&said);
    let mut failed = vec![];
    for case in corpus["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let raw: BTreeMap<String, String> = serde_json::from_value(case["query"].clone()).unwrap();
        let query = PageQuery::parse(&raw);
        let shared: Vec<Shared<'_>> = items.iter().map(Shared::from).collect();
        let shared = match query.shelf {
            Some(shelf) => shelf.of(shared, &places),
            None => shared,
        };
        let got = page(&shared, fields.clone(), vec![], &query);
        if case["total"].as_u64() != Some(got.total as u64) {
            failed.push(format!("{name}: total {} (want {})", got.total, case["total"]));
        }
        if let Some(want) = case.get("rows") {
            let rows: Value =
                got.rows.iter().map(|r| serde_json::json!([r.group, r.item.plugin, r.item.item.id])).collect();
            if &rows != want {
                failed.push(format!("{name}: rows {rows} (want {want})"));
            }
        }
        if let Some(want) = case.get("facets") {
            let facets = serde_json::to_value(&got.facets).unwrap();
            for (k, v) in want.as_object().unwrap() {
                if &facets[k] != v {
                    failed.push(format!("{name}: facets.{k} {} (want {v})", facets[k]));
                }
            }
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}
