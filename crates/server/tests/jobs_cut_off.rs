//! A job cut off by its plugin, or the server, going away: said in words, and
//! run again by itself once the plugin is back, so many times and never twice
//! at once. One that failed for its own reasons isn't.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use chrono::Utc;
use common::Server;
use palantarr_sdk::{
    JobOutcome, Manifest, ScheduledJob,
    runtime::{self, Plugin, PluginError, Served},
    testing::eventually,
};
use palantarr_server::{api, jobs::JobScheduler, registry::Registry};
use palantarr_store::{Store, jobs::JobRun};

/// What a [`Sorter`]'s run does.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Ends,
    Hangs,
    /// Its server call is refused, as one is once it says it stopped.
    StopsAndFails,
    Fails,
    Panics,
    IsOutOfTime,
}

struct Sorter {
    does: Does,
    runs: Arc<AtomicUsize>,
}

#[async_trait]
impl Plugin for Sorter {
    fn manifest(&self) -> Manifest {
        Manifest {
            jobs: vec![ScheduledJob::every("sort", "Sort", 86400).timeout(if self.does == Does::IsOutOfTime {
                1
            } else {
                60
            })],
            ..Manifest::new("sorter", "Sorter", "0")
        }
    }

    async fn run_job(&self, _: &str) -> Result<JobOutcome, PluginError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        match self.does {
            Does::Ends => return Ok(JobOutcome::ok("sorted")),
            Does::Hangs => std::future::pending().await,
            Does::StopsAndFails => runtime::host().unwrap().stopped().await,
            Does::Fails => {}
            Does::Panics => panic!("a fault of its own"),
            Does::IsOutOfTime => tokio::time::sleep(Duration::from_secs(30)).await,
        }
        Err(PluginError::Upstream("HTTP 401".into()))
    }
}

struct Stage {
    server: Server,
    state: api::AppState,
    runs: Arc<AtomicUsize>,
}

impl Stage {
    async fn over(store: Store) -> Stage {
        let state = api::AppState::new(Registry::new(), store, None, false).with_scheduler(JobScheduler::new());
        Stage { server: Server::serve(state.clone()).await, state, runs: Arc::default() }
    }

    async fn new() -> Stage {
        Stage::over(Store::in_memory().await.unwrap()).await
    }

    /// A [`Sorter`] started at `port`, registered.
    async fn sorter(&self, does: Does, port: u16) -> (Served, u16) {
        let bound = runtime::bind_at(port).await.unwrap();
        let port = port_of(&bound.url);
        let served = bound.serve(Sorter { does, runs: self.runs.clone() }, &self.server.plugins, None);
        served.host.register().await.unwrap();
        (served, port)
    }

    /// Ticks once, and waits for the runs it started: how many.
    async fn tick(&self) -> usize {
        let before = self.recorded().await.len();
        let started = self.state.scheduler.tick(&self.state, Utc::now()).await;
        eventually(async || self.recorded().await.len(), |n| *n >= before + started).await;
        started
    }

    async fn recorded(&self) -> Vec<JobRun> {
        self.state.store.recent_job_runs(50).await.unwrap()
    }

    async fn last(&self) -> JobRun {
        self.recorded().await.remove(0)
    }

    /// A run cut off by its plugin's process ending midway: where it was.
    async fn cut_off(&self, port: u16) -> u16 {
        let process = Process::of(self, port).await;
        assert_eq!(tokio::join!(self.tick(), process.killed_running(self)).0, 1);
        process.port
    }
}

/// A [`Sorter`] that hangs, on a runtime of its own: ended, its connections
/// drop with it.
struct Process {
    runtime: std::sync::Mutex<Option<tokio::runtime::Runtime>>,
    port: u16,
    ran: usize,
}

impl Process {
    async fn of(stage: &Stage, port: u16) -> Process {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (plugins, runs) = (stage.server.plugins.clone(), stage.runs.clone());
        let ran = runs.load(Ordering::SeqCst);
        let started = runtime.spawn(async move {
            let bound = runtime::bind_at(port).await.unwrap();
            let port = port_of(&bound.url);
            bound.serve(Sorter { does: Does::Hangs, runs }, &plugins, None).host.register().await.unwrap();
            port
        });
        Process { port: started.await.unwrap(), runtime: std::sync::Mutex::new(Some(runtime)), ran }
    }

    /// Ended once its job runs.
    async fn killed_running(&self, stage: &Stage) {
        eventually(async || stage.runs.load(Ordering::SeqCst), |n| *n > self.ran).await;
        self.runtime.lock().unwrap().take().unwrap().shutdown_background();
    }
}

fn port_of(url: &str) -> u16 {
    url.rsplit(':').next().unwrap().parse().unwrap()
}

const AGAIN: &str =
    "Cut off: Sorter stopped or restarted before this finished. It runs again by itself once Sorter is back.";

#[tokio::test]
async fn a_job_cut_off_by_its_plugin_restarting_says_so_and_runs_again_once_its_back() {
    let stage = Stage::new().await;
    let port = stage.cut_off(0).await;
    let cut = stage.last().await;
    assert_eq!((cut.ok, cut.message.as_str(), cut.details), (false, AGAIN, 1));
    assert_eq!(stage.tick().await, 0, "it isn't back");

    let _back = stage.sorter(Does::Ends, port).await;
    assert_eq!(stage.tick().await, 1);
    assert_eq!(stage.last().await.message, "sorted");
    assert_eq!(stage.tick().await, 0, "once");
}

#[tokio::test]
async fn a_job_that_fails_as_its_plugin_stops_was_cut_off() {
    let stage = Stage::new().await;
    let _stopping = stage.sorter(Does::StopsAndFails, 0).await;
    assert_eq!(stage.tick().await, 1);
    assert_eq!(stage.last().await.message, AGAIN);
}

#[tokio::test]
async fn one_that_failed_or_ran_out_of_time_by_itself_isnt_run_again() {
    for does in [Does::Fails, Does::Panics, Does::IsOutOfTime] {
        let stage = Stage::new().await;
        let (sorter, _) = stage.sorter(does, 0).await;
        assert_eq!(stage.tick().await, 1);
        let run = stage.last().await;
        assert!(!run.ok && !run.message.contains("Cut off"), "{}", run.message);
        sorter.host.register().await.unwrap();
        assert_eq!(stage.tick().await, 0);
    }
}

#[tokio::test]
async fn one_cut_off_again_and_again_waits_for_its_next_time() {
    let stage = Stage::new().await;
    let mut port = 0;
    for _ in 0..4 {
        port = stage.cut_off(port).await;
    }
    assert_eq!(
        stage.last().await.message,
        "Cut off: Sorter stopped or restarted before this finished. That was 4 times in a row, so it isn't run again \
         before its next time."
    );
    let _back = stage.sorter(Does::Ends, port).await;
    assert_eq!(stage.tick().await, 0);
}

#[tokio::test]
async fn one_run_by_hand_and_cut_off_runs_again_too() {
    let stage = Stage::new().await;
    let process = Process::of(&stage, 0).await;
    let run = reqwest::Client::new().post(format!("{}/api/v1/jobs/sorter/sort/run", stage.server.ui)).send();
    let gone = async {
        eventually(async || stage.runs.load(Ordering::SeqCst), |n| *n > 0).await;
        assert_eq!(stage.state.scheduler.tick(&stage.state, Utc::now()).await, 0, "never twice at once");
        process.killed_running(&stage).await;
    };
    let (answer, ()) = tokio::join!(run, gone);
    assert!(answer.unwrap().text().await.unwrap().contains(AGAIN));
    let _back = stage.sorter(Does::Ends, process.port).await;
    assert_eq!(stage.tick().await, 1);
}

#[tokio::test]
async fn one_cut_off_by_the_server_stopping_runs_again_when_the_next_starts() {
    let store = Store::in_memory().await.unwrap();
    let was = Utc::now() - chrono::Duration::seconds(90);
    let until = was + chrono::Duration::seconds(60);
    assert!(store.try_acquire_job_lease("sorter", "sort", "the last server", was, until, None).await.unwrap());

    let stage = Stage::over(store).await;
    assert_eq!(stage.tick().await, 0, "its plugin isn't here yet");
    let cut = stage.last().await;
    assert_eq!(cut.message, "Cut off: palantarr stopped before this finished. It runs again by itself.");
    assert_eq!((cut.ok, cut.finished_at.timestamp()), (false, until.timestamp()));

    let _sorter = stage.sorter(Does::Ends, 0).await;
    assert_eq!(stage.tick().await, 1);
    assert_eq!((stage.last().await.message.as_str(), stage.tick().await), ("sorted", 0));
}
