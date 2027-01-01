//! An *arr's file as an item's, held to a corpus of the files the *arr APIs
//! list (`file_cases.json`).
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_arr_client::files::ArrFile;
use serde_json::Value;

#[test]
fn an_arrs_file_reads_as_an_items_file_with_its_release() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("file_cases.json")).unwrap();
    for c in cases {
        let file: ArrFile = serde_json::from_value(c["file"].clone()).unwrap();
        let folders: Vec<&str> = c["folders"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
        let got = file.item_file(&folders);
        assert_eq!(serde_json::to_value(got).unwrap(), c["expect"], "{}", c["case"]);
    }
}
