#![cfg(feature = "testing")]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A downloader's jobs: recorded, run so many at once, ended and announced.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use palantarr_sdk::{
    downloads::{DownloadJob, JobQueue, JobStatus, Runner},
    plugin::PluginError,
    testing::{FakeServer, eventually, first_leaves},
};
use serde_json::json;

fn queue() -> JobQueue {
    JobQueue::new("jobs", "test", "tester")
}

/// Runs each job a moment, failing those whose url says so, and keeps the
/// most it saw at once.
fn runner(now: Arc<AtomicUsize>, most: Arc<AtomicUsize>) -> Runner {
    Arc::new(move |mut job: DownloadJob| {
        let (now, most) = (now.clone(), most.clone());
        Box::pin(async move {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            now.fetch_sub(1, Ordering::SeqCst);
            if job.url.contains("bad") {
                job.fail("no such file");
            } else {
                job.status = JobStatus::Completed;
                job.progress = 100.0;
            }
            job
        })
    })
}

async fn until_ended(q: &JobQueue) -> Vec<DownloadJob> {
    let ended = |jobs: &Vec<DownloadJob>| {
        jobs.iter().all(|j| matches!(j.status, JobStatus::Completed | JobStatus::Failed | JobStatus::Paused))
    };
    let jobs = eventually(|| q.list(), ended).await;
    assert!(ended(&jobs), "the jobs never ended: {jobs:?}");
    jobs
}

#[tokio::test]
async fn queued_jobs_run_so_many_at_once_and_are_announced() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let q = queue();
            for (i, url) in ["https://a/1", "https://a/2", "https://a/bad", "https://a/4"].iter().enumerate() {
                q.save(&DownloadJob::new(format!("j{i}"), *url, *url, false)).await.unwrap();
            }
            q.save(&DownloadJob::new("paused", "https://a/p", "p", true)).await.unwrap();
            let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            q.pump(2, runner(now, most.clone())).await;
            let jobs = until_ended(&q).await;

            assert_eq!(most.load(Ordering::SeqCst), 2, "never more than two at once");
            let status = |id: &str| jobs.iter().find(|j| j.id == id).unwrap().status;
            assert_eq!(
                [status("j0"), status("j1"), status("j2"), status("j3"), status("paused")],
                [
                    JobStatus::Completed,
                    JobStatus::Completed,
                    JobStatus::Failed,
                    JobStatus::Completed,
                    JobStatus::Paused
                ]
            );
        })
        .await;
    let kinds: Vec<_> = server.events().into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds.iter().filter(|k| *k == "download.completed").count(), 3, "{kinds:?}");
    assert_eq!(kinds.iter().filter(|k| *k == "download.failed").count(), 1, "{kinds:?}");
}

#[tokio::test]
async fn a_job_left_downloading_by_a_process_thats_gone_runs_again() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let mut left = DownloadJob::new("left", "https://a/1", "left", false);
            left.status = JobStatus::Downloading;
            queue().save(&left).await.unwrap();

            // A new process: nothing of its own is running.
            let q = queue();
            q.pump(1, runner(Default::default(), Default::default())).await;
            assert_eq!(until_ended(&q).await[0].status, JobStatus::Completed);
        })
        .await;
}

/// A queued job in `category`, made `secs` after the others.
fn in_category(id: &str, category: &str, secs: i64) -> DownloadJob {
    let mut job = DownloadJob::new(id, format!("https://a/{id}"), id, false);
    job.category = Some(category.into());
    job.created_at = chrono::DateTime::UNIX_EPOCH + chrono::Duration::seconds(secs);
    job
}

/// Runs each job at once, keeping the order they started in.
fn recorder(started: Arc<std::sync::Mutex<Vec<String>>>) -> Runner {
    Arc::new(move |mut job: DownloadJob| {
        let started = started.clone();
        Box::pin(async move {
            started.lock().unwrap().push(job.id.clone());
            job.status = JobStatus::Completed;
            job
        })
    })
}

/// The order `jobs` start in, given `max` places.
async fn start_order(jobs: &[DownloadJob], max: usize) -> Vec<String> {
    let q = queue();
    for job in jobs {
        q.save(job).await.unwrap();
    }
    let started = Arc::new(std::sync::Mutex::new(Vec::new()));
    q.pump(max, recorder(started.clone())).await;
    let all = jobs.len();
    eventually(|| async { started.lock().unwrap().len() }, |n| *n >= all).await;
    until_ended(&q).await;
    let order = started.lock().unwrap().clone();
    assert_eq!(order.len(), all, "each job starts once: {order:?}");
    order
}

#[tokio::test]
async fn a_free_place_goes_round_the_categories_not_to_the_oldest_job() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let jobs = [
                in_category("a1", "A", 1),
                in_category("a2", "A", 2),
                in_category("a3", "A", 3),
                in_category("b1", "B", 4),
            ];
            assert_eq!(start_order(&jobs, 1).await, ["a1", "b1", "a2", "a3"], "B's waits for one of A's, not all");
        })
        .await;
}

#[tokio::test]
async fn one_categorys_backlog_holds_no_other_back() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let mut jobs: Vec<DownloadJob> = (0..160).map(|i| in_category(&format!("a{i:03}"), "A", i)).collect();
            jobs.extend([in_category("b", "B", 200), in_category("c", "C", 201), in_category("d", "D", 202)]);
            let order = start_order(&jobs, 3).await;
            let mut first: Vec<&str> = order[..4].iter().map(String::as_str).collect();
            first.sort_unstable();
            assert_eq!(first, ["a000", "b", "c", "d"], "each category starts one before A starts a second");
            let a: Vec<&String> = order.iter().filter(|id| id.starts_with('a')).collect();
            assert!(a.windows(2).all(|w| w[0] < w[1]), "within a category, oldest first: {a:?}");
        })
        .await;
}

#[tokio::test]
async fn the_queue_and_removing_a_job_are_answered() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let q = queue();
            let mut job = DownloadJob::new("j", "https://a/1", "One", true);
            job.size_bytes = Some(10);
            job.downloaded_bytes = 4;
            q.save(&job).await.unwrap();

            let listed = q.queue(serde_json::Value::Null).await.unwrap();
            assert_eq!(listed["items"][0]["protocol"], "test");
            assert_eq!(listed["items"][0]["remaining_bytes"], 6);

            let (asked, removed) = q.remove(json!({ "id": "j", "delete_files": true })).await.unwrap();
            assert!(asked.delete_files);
            assert_eq!(removed.title, "One");
            assert!(q.list().await.is_empty());
            assert!(matches!(q.remove(json!({ "id": "j" })).await, Err(PluginError::BadRequest(_))));
        })
        .await;
}

#[tokio::test]
async fn a_failed_save_or_remove_is_an_error_and_the_job_stays() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let q = queue();
            q.save(&DownloadJob::new("j", "https://a/1", "One", true)).await.unwrap();
            server.fail_store(Some("disk full"));
            assert!(q.save(&DownloadJob::new("k", "https://a/2", "Two", true)).await.is_err());
            assert!(matches!(q.remove(json!({ "id": "j" })).await, Err(PluginError::Upstream(_))));
            server.fail_store(None);
            let left: Vec<String> = q.list().await.into_iter().map(|j| j.id).collect();
            assert_eq!(left, ["j"]);
        })
        .await;
}

/// A download as a client's watch sees it.
fn seen(id: &str, status: &str) -> palantarr_sdk::downloads::Seen {
    palantarr_sdk::Download { id: id.into(), title: id.into(), status: status.into(), ..Default::default() }.into()
}

#[tokio::test]
async fn a_watch_that_cant_keep_what_it_saw_sends_nothing_so_a_restart_repeats_nothing() {
    use palantarr_sdk::downloads::DownloadWatch;
    let server = FakeServer::start().await;
    server
        .within(async {
            DownloadWatch::default().tick(&[seen("a", "downloading")], 0, 30).await;

            // It can't write: nothing is sent, and the job says why.
            server.fail_store_writes(Some("disk full"));
            let (outcome, events) = DownloadWatch::default().tick(&[seen("a", "completed")], 60, 30).await;
            assert!(!outcome.ok && outcome.message.contains("disk full"), "{outcome:?}");
            assert!(events.is_empty() && server.events().is_empty(), "{events:?}");

            // It can't read: nothing is sent, nothing is overwritten.
            server.fail_store_writes(None);
            server.fail_store(Some("down"));
            let (outcome, events) = DownloadWatch::default().tick(&[seen("a", "completed")], 120, 30).await;
            assert!(!outcome.ok && outcome.message.contains("down"), "{outcome:?}");
            assert!(events.is_empty());

            // Kept again: sent once, and a new watch (a restart) sends it no more.
            server.fail_store(None);
            let (outcome, events) = DownloadWatch::default().tick(&[seen("a", "completed")], 180, 30).await;
            assert!(outcome.ok && events.len() == 1, "{outcome:?} {events:?}");
            let (_, events) = DownloadWatch::default().tick(&[seen("a", "completed")], 240, 30).await;
            assert!(events.is_empty(), "{events:?}");
            assert_eq!(server.events().len(), 1);
        })
        .await;
}

/// Whoever submits a download may be gone before it's answered, at any
/// point: its jobs, and those of whoever asked meanwhile, still run.
#[tokio::test]
async fn a_submitter_that_leaves_holds_up_no_job() {
    let server = FakeServer::start().await;
    let begin = async || {
        let q = queue();
        for id in ["one", "two"] {
            q.save(&DownloadJob::new(id, "https://a/1", id, false)).await.unwrap();
        }
        let pumped = move |q: JobQueue| async move { q.pump(1, runner(Default::default(), Default::default())).await };
        let ended = |q: JobQueue| async move {
            pumped(q.clone()).await;
            until_ended(&q).await
        };
        (pumped(q.clone()), vec![ended(q.clone()), ended(q)])
    };
    let points = first_leaves(begin, |all| {
        assert!(all.iter().flatten().all(|j| j.status == JobStatus::Completed), "{all:?}");
    });
    assert!(server.within(points).await > 1, "it left at least once while it waited");
}

#[tokio::test]
async fn a_job_whose_run_panics_has_failed_and_the_next_runs() {
    let server = FakeServer::start().await;
    let run: Runner = Arc::new(|mut job: DownloadJob| {
        Box::pin(async move {
            assert!(job.id != "bad", "it can't be run");
            job.status = JobStatus::Completed;
            job
        })
    });
    let jobs = server.within(async {
        let q = queue();
        for (i, id) in ["bad", "next"].iter().enumerate() {
            q.save(&in_category(id, "films", i as i64)).await.unwrap();
        }
        q.pump(1, run).await;
        until_ended(&q).await
    });
    let said: Vec<_> = jobs.await.into_iter().map(|j| (j.id, j.status)).collect();
    assert_eq!(said, [("next".into(), JobStatus::Completed), ("bad".into(), JobStatus::Failed)]);
}
