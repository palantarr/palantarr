//! A torrent's seed goal: carried by a release and a download's submission
//! when there is one, and absent when there isn't.

use palantarr_sdk::{DownloadSubmitRequest, Release, SeedGoal};
use serde_json::json;

#[test]
fn a_seed_goal_is_carried_when_given_and_absent_when_not() {
    let asked: DownloadSubmitRequest = serde_json::from_value(json!({ "url": "magnet:?xt=urn:btih:ab" })).unwrap();
    assert_eq!(asked.seed_goal, None);
    assert!(json!(asked).get("seed_goal").is_none());
    let release: Release = serde_json::from_value(json!({ "title": "A" })).unwrap();
    assert_eq!(release.seed_goal, None);
    assert!(json!(release).get("seed_goal").is_none());

    let asked: DownloadSubmitRequest =
        serde_json::from_value(json!({ "url": "magnet:?xt=urn:btih:ab", "seed_goal": { "ratio": 1.5 } })).unwrap();
    assert_eq!(asked.seed_goal, Some(SeedGoal { ratio: Some(1.5), minutes: None }));
    assert_eq!(json!(asked)["seed_goal"], json!({ "ratio": 1.5 }));

    let goal: SeedGoal = serde_json::from_value(json!({ "minutes": 4320 })).unwrap();
    assert_eq!(goal, SeedGoal { ratio: None, minutes: Some(4320) });
}

#[test]
fn a_goal_with_nothing_in_it_is_none() {
    assert_eq!(SeedGoal::default().given(), None);
    assert_eq!(SeedGoal { ratio: Some(-1.0), minutes: None }.given(), None);
    let goal = SeedGoal { ratio: Some(2.0), minutes: Some(0) };
    assert_eq!(goal.given(), Some(SeedGoal { ratio: Some(2.0), minutes: None }));
}
