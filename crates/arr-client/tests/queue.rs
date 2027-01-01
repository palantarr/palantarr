//! The *arr queue and history mappings, held to a corpus of the states the
//! *arr APIs report (`queue_cases.json`).
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_arr_client::queue::{StatusMessage, eta_secs, history_event, queue_error, queue_status};
use serde_json::Value;

fn cases(kind: &str) -> Vec<Value> {
    let all: Value = serde_json::from_str(include_str!("queue_cases.json")).unwrap();
    all[kind].as_array().unwrap().clone()
}

#[test]
fn queue_states_read_as_one_status() {
    for c in cases("status") {
        let got = queue_status(
            c["tracked_state"].as_str(),
            c["tracked_status"].as_str(),
            c["status"].as_str(),
            c["error"].as_str(),
        );
        assert_eq!(got, c["expect"], "{}", c["case"]);
    }
}

#[test]
fn time_left_reads_as_seconds() {
    for c in cases("timeleft") {
        assert_eq!(eta_secs(c["raw"].as_str()), c["expect"].as_i64(), "{}", c["raw"]);
    }
}

#[test]
fn history_events_read_as_one_kind() {
    for c in cases("history") {
        assert_eq!(history_event(c["raw"].as_str().unwrap()), c["expect"].as_str(), "{}", c["raw"]);
    }
}

#[test]
fn a_queue_error_says_each_thing_once() {
    let msgs: Vec<StatusMessage> = serde_json::from_value(serde_json::json!([
        { "title": "Film.2026.mkv", "messages": ["Not an upgrade", "Not an upgrade"] },
        { "title": "Sample only", "messages": [] },
        { "title": "", "messages": ["  "] }
    ]))
    .unwrap();
    assert_eq!(
        queue_error(Some(" Not an upgrade "), &msgs).as_deref(),
        Some("Not an upgrade; Film.2026.mkv; Sample only")
    );
    assert_eq!(queue_error(None, &[]), None);
}
