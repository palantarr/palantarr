//! A merged call's failure, and why it failed in words any view can say.

use chrono::{TimeZone, Utc};
use palantarr_sdk::{ErrorBody, Failure, FailureKind, Why};
use serde_json::json;

#[test]
fn a_failure_without_a_kind_reads_as_one_that_didnt_answer() {
    let old: Failure = serde_json::from_value(json!({ "plugin": "shelf", "error": "HTTP 502" })).unwrap();
    assert_eq!(old, Failure::new("shelf", "HTTP 502"));
    assert_eq!(old.why.kind, FailureKind::Unanswered);
    // Written as before: an old reader sees nothing new.
    assert_eq!(serde_json::to_value(&old).unwrap(), json!({ "plugin": "shelf", "error": "HTTP 502" }));
}

#[test]
fn why_it_failed_round_trips() {
    let f = Failure::not_set_up("shelf", "not configured: URL");
    assert_eq!(f.why.kind, FailureKind::NotSetUp);
    let json = serde_json::to_value(&f).unwrap();
    assert_eq!(json["kind"], "not_set_up");
    assert_eq!(serde_json::from_value::<Failure>(json).unwrap(), f);
}

#[test]
fn each_kind_round_trips_by_its_name() {
    let until = Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap();
    let kinds = [
        (Why::timed_out(), json!({ "kind": "timed_out" })),
        (Why::refused(), json!({ "kind": "refused" })),
        (Why::limited(None), json!({ "kind": "limited" })),
        (Why::limited(Some(until)), json!({ "kind": "limited", "retry_after": "2026-12-14T12:00:00Z" })),
    ];
    for (why, said) in kinds {
        let f = Failure::because("shelf", "x", why.clone());
        let mut expected = json!({ "plugin": "shelf", "error": "x" });
        expected.as_object_mut().unwrap().extend(said.as_object().unwrap().clone());
        let json = serde_json::to_value(&f).unwrap();
        assert_eq!(json, expected, "{why:?}");
        assert_eq!(serde_json::from_value::<Failure>(json).unwrap(), f, "{why:?}");
    }
}

#[test]
fn a_kind_from_a_newer_contract_reads_as_one_that_didnt_answer() {
    let newer: Failure = serde_json::from_value(json!({ "plugin": "shelf", "error": "x", "kind": "on_fire" })).unwrap();
    assert_eq!(newer.why.kind, FailureKind::Unanswered);
}

#[test]
fn an_error_answer_says_why_beside_its_words_and_an_old_one_reads_as_before() {
    let old: ErrorBody = serde_json::from_value(json!({ "error": "HTTP 502" })).unwrap();
    assert_eq!(old, ErrorBody::new("HTTP 502"));
    assert_eq!(serde_json::to_value(&old).unwrap(), json!({ "error": "HTTP 502" }));

    let until = Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap();
    let limited = ErrorBody { why: Why::limited(Some(until)), ..ErrorBody::new("upstream: HTTP 429") };
    let json = serde_json::to_value(&limited).unwrap();
    assert_eq!(
        json,
        json!({ "error": "upstream: HTTP 429", "kind": "limited", "retry_after": "2026-12-14T12:00:00Z" })
    );
    assert_eq!(serde_json::from_value::<ErrorBody>(json).unwrap(), limited);
}
