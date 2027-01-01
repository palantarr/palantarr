//! Seed goals: a grab asks its client to seed to the indexer's goal, else
//! the manager's.

use std::sync::{Arc, Mutex};

use palantarr_manager::{hand_off, seed};
use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{BrokerAnswer, BrokerResponse, Release, Resolved, SeedGoal};
use serde_json::{Value, json};

#[test]
fn a_managers_goal_is_read_from_its_settings_blank_none() {
    let declared = seed::settings();
    let ids: Vec<&str> = declared.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["seedRatio", "seedMinutes"]);
    let read = |stored: &[(&str, Value)]| {
        let stored = stored.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        seed::read(&Resolved::from_env("manager-seed-test", &declared, &stored))
    };
    assert_eq!(read(&[]), None);
    assert_eq!(read(&[("seedRatio", json!(1.5))]), Some(SeedGoal { ratio: Some(1.5), minutes: None }));
    assert_eq!(
        read(&[("seedRatio", json!(0)), ("seedMinutes", json!(4320))]),
        Some(SeedGoal { ratio: None, minutes: Some(4320) })
    );
}

#[tokio::test]
async fn a_grab_carries_its_indexers_goal_whole_else_the_managers() {
    let server = FakeServer::start().await;
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = asked.clone();
    server.answer_broker(move |call| {
        seen.lock().unwrap().push(call.payload.clone());
        Ok(BrokerResponse {
            answers: vec![BrokerAnswer { plugin: "a-client".into(), payload: json!({}) }],
            failures: vec![],
        })
    });
    let host = server.host();
    let plain = Release {
        title: "Arrival.2016.1080p".into(),
        magnet_url: Some("magnet:?xt=urn:btih:ab".into()),
        ..Default::default()
    };
    let demanding = Release { seed_goal: Some(SeedGoal { ratio: Some(1.0), minutes: None }), ..plain.clone() };
    let ours = SeedGoal { ratio: Some(2.0), minutes: Some(4320) };

    for release in [&plain, &demanding] {
        hand_off(&host, "film", release, "arrival", "films", None, Some(&ours)).await.unwrap();
    }
    hand_off(&host, "film", &plain, "arrival", "films", None, None).await.unwrap();

    let goals: Vec<Value> = asked.lock().unwrap().iter().map(|p| p["seed_goal"].clone()).collect();
    assert_eq!(goals, [json!({ "ratio": 2.0, "minutes": 4320 }), json!({ "ratio": 1.0 }), Value::Null]);
}
