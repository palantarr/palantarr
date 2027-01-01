//! Stopping the server ends promptly, even with a browser listening for
//! live updates, and lets a scheduled job that is running finish.

use std::time::Duration;

use async_trait::async_trait;
use palantarr_sdk::{
    JobOutcome, Manifest, ScheduledJob,
    runtime::{self, Plugin, PluginError},
};
use palantarr_server::{api, registry::Registry};

#[tokio::test]
async fn stopping_ends_open_event_streams() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let ui = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugins = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", ui.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(palantarr_server::serve(
        (ui, api::router(state.clone())),
        (plugins, api::plugin_router(state.clone())),
        state,
        async move {
            let _ = stopped.await;
        },
    ));

    // A browser listening.
    let mut events = reqwest::get(format!("{url}/api/v1/events")).await.unwrap();
    assert_eq!(events.status(), 200);

    let _ = stop.send(());
    palantarr_sdk::testing::comes("the server's end, not waiting on the open stream", server).await.unwrap().unwrap();
    // And the browser's stream ended, so it reconnects to the next server.
    palantarr_sdk::testing::comes("the end of the stream", async { while let Ok(Some(_)) = events.chunk().await {} })
        .await;
}

/// A job that takes a while.
struct SlowJob;

#[async_trait]
impl Plugin for SlowJob {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "slow".into(),
            name: "Slow".into(),
            version: "1.0.0".into(),
            jobs: vec![ScheduledJob::every("slow", "Slow", 3600)],
            ..Default::default()
        }
    }

    async fn run_job(&self, _id: &str) -> Result<JobOutcome, PluginError> {
        tokio::time::sleep(Duration::from_millis(800)).await;
        Ok(JobOutcome::ok("done"))
    }
}

#[tokio::test]
async fn stopping_lets_a_running_job_finish() {
    let state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, false);
    let ui = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugins = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plugins_url = format!("http://{}", plugins.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(palantarr_server::serve(
        (ui, api::router(state.clone())),
        (plugins, api::plugin_router(state.clone())),
        state.clone(),
        async move {
            let _ = stopped.await;
        },
    ));
    let plugin = runtime::bind().await.unwrap().serve(SlowJob, &plugins_url, None);
    plugin.host.register().await.unwrap();

    assert_eq!(state.scheduler.tick(&state, chrono::Utc::now()).await, 1);
    let _ = stop.send(());
    server.await.unwrap().unwrap();

    let runs = state.store.recent_job_runs(10).await.unwrap();
    assert_eq!(runs.len(), 1, "the running job was cut off");
    // And once stopping, nothing new starts.
    assert_eq!(state.scheduler.tick(&state, chrono::Utc::now() + chrono::Duration::hours(2)).await, 0);
}
