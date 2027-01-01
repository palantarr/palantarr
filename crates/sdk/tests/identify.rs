//! `identify`'s payloads as they cross the wire, and its corpus cases: what's
//! left out defaults, an answer reads back as sent, and a case holds an
//! answer to its claim.

use std::collections::BTreeMap;

use palantarr_sdk::{
    Candidate, Evidence, Identified, IdentifiedItem, IdentifyCase, IdentifyHint, IdentifyHints, IdentifyRequest,
};
use serde_json::json;

#[test]
fn an_ask_needs_only_its_items_keys_and_names() {
    let asked: IdentifyRequest =
        serde_json::from_value(json!({ "items": [{ "key": "a", "name": "A.Film.2026.1080p.mkv" }] })).unwrap();
    let item = &asked.items[0];
    assert_eq!((item.key.as_str(), item.name.as_str()), ("a", "A.Film.2026.1080p.mkv"));
    assert_eq!(item.media_type, None);
    assert_eq!(item.path, None);
    assert_eq!(item.size_bytes, None);
    assert!(item.external_ids.is_empty());
    let sent = serde_json::to_value(&asked).unwrap();
    assert_eq!(sent, json!({ "items": [{ "key": "a", "name": "A.Film.2026.1080p.mkv" }] }));
}

fn answer() -> Identified {
    Identified {
        items: vec![IdentifiedItem {
            key: "a".into(),
            candidates: vec![Candidate {
                media_type: "film".into(),
                title: "A Film".into(),
                year: Some(2026),
                external_ids: BTreeMap::from([("filmref".into(), "1".into())]),
                parts: vec![],
                confidence: 90,
                evidence: vec![
                    Evidence { signal: "name".into(), detail: "title and year".into(), agrees: true },
                    Evidence { signal: "media_type".into(), detail: "grabbed as a film".into(), agrees: true },
                ],
            }],
        }],
    }
}

#[test]
fn an_answer_reads_back_as_sent() {
    let a = answer();
    let back: Identified = serde_json::from_value(serde_json::to_value(&a).unwrap()).unwrap();
    assert_eq!(back, a);
}

#[test]
fn not_mine_is_an_item_without_candidates() {
    let back: Identified = serde_json::from_value(json!({ "items": [{ "key": "a" }] })).unwrap();
    assert!(back.items[0].candidates.is_empty());
}

#[test]
fn a_case_holds_the_best_candidate_to_its_claim() {
    let case: IdentifyCase = serde_json::from_value(json!({
        "case": "a film with its catalogue id",
        "facts": { "key": "a", "name": "A.Film.2026.1080p.mkv", "media_type": "film" },
        "claim": { "media_type": "film", "title": "A Film", "year": 2026,
                   "external_ids": { "filmref": "1" }, "min_confidence": 80 }
    }))
    .unwrap();
    let a = answer();
    assert_eq!(case.check(&a.items[0]), Ok(()));

    let mut low = a.items[0].clone();
    low.candidates[0].confidence = 50;
    assert!(case.check(&low).unwrap_err().contains("confidence"));

    let mut other = a.items[0].clone();
    other.candidates[0].year = Some(1999);
    assert!(case.check(&other).unwrap_err().contains("year"));

    let mut none = a.items[0].clone();
    none.candidates.clear();
    assert!(case.check(&none).is_err());
}

#[test]
fn a_claims_ids_are_a_subset_and_its_absence_means_not_mine() {
    // The answer may know more ids than the case claims.
    let case: IdentifyCase = serde_json::from_value(json!({
        "case": "an id the name doesn't carry",
        "facts": { "key": "a", "name": "A Film (2026).mkv" },
        "claim": { "media_type": "film", "title": "A Film", "year": 2026 }
    }))
    .unwrap();
    assert_eq!(case.check(&answer().items[0]), Ok(()));

    let not_mine: IdentifyCase = serde_json::from_value(json!({
        "case": "an episode, to a film manager",
        "facts": { "key": "a", "name": "A.Show.S01E01.mkv" }
    }))
    .unwrap();
    assert!(not_mine.check(&answer().items[0]).is_err());
    assert_eq!(not_mine.check(&IdentifiedItem { key: "a".into(), candidates: vec![] }), Ok(()));
}

#[test]
fn a_claims_parts_are_the_candidates_parts() {
    let case: IdentifyCase = serde_json::from_value(json!({
        "case": "an episode",
        "facts": { "key": "a", "name": "A.Show.S01E02.mkv" },
        "claim": { "media_type": "series", "title": "A Show", "parts": ["s1e2"] }
    }))
    .unwrap();
    let mut item = IdentifiedItem {
        key: "a".into(),
        candidates: vec![Candidate {
            media_type: "series".into(),
            title: "A Show".into(),
            parts: vec!["s1e2".into()],
            ..Default::default()
        }],
    };
    assert_eq!(case.check(&item), Ok(()));
    item.candidates[0].parts = vec!["s1e3".into()];
    assert!(case.check(&item).unwrap_err().contains("parts"));
    // Left out, a candidate is the whole title.
    let whole: Candidate =
        serde_json::from_value(json!({ "media_type": "film", "title": "A", "confidence": 1 })).unwrap();
    assert!(whole.parts.is_empty());
}

#[test]
fn a_hint_needs_only_its_key_and_reads_back_as_sent() {
    let bare: IdentifyHints = serde_json::from_value(json!({ "items": [{ "key": "a" }] })).unwrap();
    assert!(bare.items[0].external_ids.is_empty());
    assert_eq!(bare.items[0].detail, "");

    let hints = IdentifyHints {
        items: vec![IdentifyHint {
            key: "a".into(),
            external_ids: BTreeMap::from([("titleref".into(), "t0000417".into())]),
            detail: "listed as A.Film.2026.1080p.BluRay.x264-GRP".into(),
        }],
    };
    let sent = serde_json::to_value(&hints).unwrap();
    assert_eq!(
        sent,
        json!({ "items": [{ "key": "a", "external_ids": { "titleref": "t0000417" },
                            "detail": "listed as A.Film.2026.1080p.BluRay.x264-GRP" }] })
    );
    assert_eq!(serde_json::from_value::<IdentifyHints>(sent).unwrap(), hints);
}
