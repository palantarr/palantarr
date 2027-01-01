//! The jobs as an admin is shown them: each with how its last run went.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use chrono::Utc;
use common::{Fixed, Server};
use palantarr_sdk::{JobOutcome, Manifest, ScheduledJob};
use palantarr_server::{api::AppState, registry::Registry};
use palantarr_store::Store;
use serde_json::Value;

#[tokio::test]
async fn a_job_run_seldom_shows_its_last_run_however_often_others_run() {
    let store = Store::in_memory().await.unwrap();
    let server = Server::serve(AppState::new(Registry::new(), store.clone(), None, false)).await;
    let jobs = ["hourly", "often", "never"].map(|id| ScheduledJob::every(id, id, 86400)).to_vec();
    let plugin = Fixed(Manifest { jobs, ..Manifest::new("sorter", "Sorter", "0") });
    assert!(server.register(plugin, None).await.status().is_success());

    let now = Utc::now();
    store.record_job_run("sorter", "hourly", now, now, &JobOutcome::ok("sorted 3")).await.unwrap();
    for _ in 0..250 {
        store.record_job_run("sorter", "often", now, now, &JobOutcome::ok("nothing new")).await.unwrap();
    }

    let shown: Value = reqwest::get(format!("{}/api/v1/jobs", server.ui)).await.unwrap().json().await.unwrap();
    let last = |id: &str| {
        let job = shown["jobs"].as_array().unwrap().iter().find(|j| j["id"] == id).unwrap();
        job["last_run"]["message"].as_str()
    };
    assert_eq!(last("hourly"), Some("sorted 3"));
    assert_eq!(last("often"), Some("nothing new"));
    assert_eq!(last("never"), None);
}
