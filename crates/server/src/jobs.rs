//! The scheduled job runner and its UI API.
//!
//! Plugins declare interval or 5-field UTC cron jobs in `Manifest::jobs` and
//! answer `POST /v1/jobs/{id}`. The server (one replica: see the chart) takes
//! an SQLite lease per run (`palantarr_store::jobs`), so a run still going
//! isn't started again and a slot runs once across restarts; it records run
//! history and shows it beside the Doctor.
//!
//! A run cut off by its plugin or the server going away isn't the job's
//! failure: it's recorded as cut off, in those words, and the job runs again
//! once its plugin is back, [`RUNS_AGAIN`] times in a row at most. The lease
//! is renewed while a run goes on, so one that lapses is a run whose server
//! went away.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Duration as ChronoDuration, Timelike, Utc};
use palantarr_api::{JobRunDetails, JobRunView, JobsOverview, ScheduledJobView};
use palantarr_sdk::{
    API_VERSION, EmitEvent, JobOutcome, ScheduledJob,
    cron::CronSchedule,
    events::{JOB_COMPLETED, JOB_FAILED},
    sync::Locked as _,
};
use palantarr_store::jobs::{JobRun, LapsedLease};

use crate::{
    api::{AppState, error},
    registry::Plugin,
    users::{Can, ToBrowse, ToRunFixes},
};

const DEFAULT_JOB_TIMEOUT_SECS: u64 = 60;
/// How long a lease lasts unless it's renewed, as it is three times in that.
const LEASE: Duration = Duration::from_secs(60);
/// How often in a row a job cut off is run again before its next time.
pub(crate) const RUNS_AGAIN: u32 = 3;
const RECENT_RUNS_LIMIT: i64 = 100;

/// The scheduled job runner.
#[derive(Clone)]
pub struct JobScheduler {
    owner: String,
    /// The jobs running here, by plugin and id: never started again, even
    /// with their leases lapsed (a machine that slept).
    going: Arc<Mutex<HashSet<(String, String)>>>,
    /// The runs it started; closed when the server stops.
    running: tokio_util::task::TaskTracker,
}

impl Default for JobScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl JobScheduler {
    pub fn new() -> Self {
        Self::with_owner(crate::grants::token())
    }

    pub fn with_owner(owner: impl Into<String>) -> Self {
        JobScheduler { owner: owner.into(), going: Arc::default(), running: tokio_util::task::TaskTracker::new() }
    }

    /// Checks the declared jobs of the plugins that are on
    /// ([`crate::broker::on`]) at `now` and spawns any due, or owed another
    /// run, whose lease this server acquires. Returns the number of jobs
    /// dispatched.
    pub async fn tick(&self, state: &AppState, now: DateTime<Utc>) -> usize {
        if self.running.is_closed() {
            return 0;
        }
        self.record_lapsed(state, now).await;
        let due = self.claim_due_jobs(state, now).await;
        let count = due.len();
        for (turn, plugin, job) in due {
            let state = state.clone();
            self.running.spawn(async move {
                run(&state, &turn, &plugin, &job).await;
            });
        }
        count
    }

    /// Records the runs whose server went away as cut off, their jobs owed
    /// another.
    async fn record_lapsed(&self, state: &AppState, now: DateTime<Utc>) {
        let lapsed = state.store.lapsed_job_leases(now).await.unwrap_or_else(|e| {
            tracing::error!(error = %e, "the jobs cut off as a server stopped weren't read: tried again next time");
            vec![]
        });
        for LapsedLease { plugin, job_id, owner, started_at, leased_until } in lapsed {
            let Some(_turn) = self.turn(&plugin, &job_id, owner.clone()) else { continue };
            // Owed from its start: its plugin may never have gone.
            let Some(again) = cut_off(state, &plugin, &job_id, &owner, started_at).await else { continue };
            let said = cut_off_words("palantarr", "stopped", "", again);
            tracing::warn!(%plugin, job = %job_id, "a job was cut off as its server stopped: {said}");
            let outcome = JobOutcome::failed(said);
            if let Err(e) = state.store.record_job_run(&plugin, &job_id, started_at, leased_until, &outcome).await {
                tracing::error!(%plugin, job = %job_id, error = %e, "couldn't record a job run");
            }
        }
    }

    /// `owner`'s turn at a job, unless it's running here.
    fn turn(&self, plugin: &str, job: &str, owner: String) -> Option<Turn> {
        let key = (plugin.to_owned(), job.to_owned());
        let free = self.going.locked().insert(key.clone());
        free.then(|| Turn { owner, going: self.going.clone(), key })
    }

    /// Starts nothing more, and waits for the runs already going: a stopping
    /// server lets them finish (bounded by its drain; a run cut off is
    /// still covered by its lease).
    pub async fn stop(&self) {
        self.running.close();
        self.running.wait().await;
    }

    async fn claim_due_jobs(&self, state: &AppState, now: DateTime<Utc>) -> Vec<(Turn, Arc<Plugin>, ScheduledJob)> {
        let mut claimed = Vec::new();
        for plugin in crate::broker::on(state).await {
            if plugin.unconfigured().is_some() {
                continue;
            }
            for job in &plugin.manifest.jobs {
                let Some(turn) = self.turn(&plugin.manifest.id, &job.id, self.owner.clone()) else { continue };
                match self.claim(state, &plugin, job, now).await {
                    Ok(true) => claimed.push((turn, plugin.clone(), job.clone())),
                    Ok(false) => {}
                    Err(e) => {
                        tracing::error!(
                            plugin = %plugin.manifest.id,
                            job = %job.id,
                            error = %e,
                            "scheduled job lease acquisition failed"
                        );
                    }
                }
            }
        }
        claimed
    }

    /// Whether `job`'s lease is this server's now: it's due, or it's owed
    /// another run and `plugin` is back.
    async fn claim(
        &self,
        state: &AppState,
        plugin: &Plugin,
        job: &ScheduledJob,
        now: DateTime<Utc>,
    ) -> palantarr_store::Result<bool> {
        let (store, id, owner, until) = (&state.store, &plugin.manifest.id, &self.owner, now + LEASE);
        if let Some(due_before) = due_cutoff(job, now)
            && store.try_acquire_job_lease(id, &job.id, owner, now, until, Some(due_before)).await?
        {
            return Ok(true);
        }
        store.try_acquire_owed_job(id, &job.id, owner, now, until, state.registry.seen_at(plugin)).await
    }
}

/// One run's turn at a job here, until it's dropped.
struct Turn {
    owner: String,
    going: Arc<Mutex<HashSet<(String, String)>>>,
    key: (String, String),
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.going.locked().remove(&self.key);
    }
}

/// Computes the `last_run_at <= cutoff` threshold for a job at `now`, or `None`
/// if a cron job does not match `now`.
pub fn due_cutoff(job: &ScheduledJob, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if let Some(secs) = job.interval_secs {
        return Some(now - ChronoDuration::seconds(secs as i64));
    }
    if let Some(ref expr) = job.cron {
        let sched = CronSchedule::parse(expr).ok()?;
        if !sched.matches(now) {
            return None;
        }
        // Truncate `now` to the start of the current UTC minute and subtract 1us
        // so the job runs at most once during that matching minute.
        let minute_start = now.with_second(0)?.with_nanosecond(0)?;
        return Some(minute_start - ChronoDuration::microseconds(1));
    }
    None
}

fn job_timeout_secs(job: &ScheduledJob) -> u64 {
    job.timeout_secs.unwrap_or(DEFAULT_JOB_TIMEOUT_SECS).clamp(1, 3600)
}

fn to_view(r: JobRun) -> JobRunView {
    JobRunView {
        id: r.id,
        plugin: r.plugin,
        job_id: r.job_id,
        started_at: r.started_at,
        finished_at: r.finished_at,
        ok: r.ok,
        message: r.message,
        duration_ms: r.duration_ms,
        details: r.details,
    }
}

/// A scheduled run, recorded: one that ran but couldn't be recorded is
/// logged as an error.
async fn run(state: &AppState, turn: &Turn, plugin: &Plugin, job: &ScheduledJob) {
    if let Err(e) = execute_and_record(state, turn, plugin, job).await {
        tracing::error!(plugin = %plugin.manifest.id, job = %job.id, error = %e, "couldn't record a job run");
    }
}

/// How a run ended.
enum Ended {
    /// The job's own doing, however it went; and how it's counted.
    Itself(JobOutcome, &'static str),
    /// Its plugin went away: what the call came to.
    CutOff(String),
}

/// Runs `job`: failing as its plugin went away, it was cut off. One out of
/// time wasn't.
async fn ask(state: &AppState, plugin: &Plugin, job: &ScheduledJob) -> Ended {
    let url = format!("{}/{API_VERSION}/jobs/{}", plugin.url, palantarr_sdk::http::encode_component(&job.id));
    let timeout = Duration::from_secs(job_timeout_secs(job));
    let sent = plugin.call(state.registry.http(), reqwest::Method::POST, &url).timeout(timeout).send().await;
    let timed_out = sent.as_ref().is_err_and(reqwest::Error::is_timeout);
    let answer: Result<JobOutcome, _> = crate::body::plugin_answer(sent).await;
    let failed = !answer.as_ref().is_ok_and(|o| o.ok);
    let went_away = failed && !timed_out && !state.registry.still_runs(plugin).await;
    match answer {
        Ok(o) if o.ok => Ended::Itself(o, "ok"),
        Ok(o) if went_away => Ended::CutOff(o.message),
        Ok(o) => Ended::Itself(o, "error"),
        Err(e) if went_away => Ended::CutOff(e.error),
        Err(e) => {
            let counted = crate::telemetry::failed_call(&e);
            Ended::Itself(JobOutcome::failed(e.error), counted)
        }
    }
}

/// `running`'s end, `turn`'s lease on `job` renewed until then.
async fn holding<T>(state: &AppState, turn: &Turn, plugin: &str, job: &str, running: impl Future<Output = T>) -> T {
    tokio::pin!(running);
    loop {
        tokio::select! {
            ended = &mut running => return ended,
            () = tokio::time::sleep(LEASE / 3) => {}
        }
        if let Err(e) = state.store.renew_job_lease(plugin, job, &turn.owner, Utc::now() + LEASE).await {
            tracing::warn!(%plugin, %job, error = %e, "couldn't renew a job's lease: tried again shortly");
        }
    }
}

/// Gives back `owner`'s lease on a run cut off at `at`: whether the job
/// runs again by itself, or `None` when the lease isn't `owner`'s any more.
async fn cut_off(state: &AppState, plugin: &str, job: &str, owner: &str, at: DateTime<Utc>) -> Option<bool> {
    state.store.job_cut_off(plugin, job, owner, at, RUNS_AGAIN).await.unwrap_or_else(|e| {
        tracing::warn!(%plugin, %job, error = %e, "couldn't release a job's lease: it's owed a run once that lapses");
        None
    })
}

/// What a run cut off by `who` going away says: `what` it did, and whether
/// the job runs `again` by itself.
fn cut_off_words(who: &str, what: &str, back: &str, again: bool) -> String {
    let next = if again {
        format!("It runs again by itself{back}.")
    } else {
        format!("That was {} times in a row, so it isn't run again before its next time.", RUNS_AGAIN + 1)
    };
    format!("Cut off: {who} {what} before this finished. {next}")
}

async fn execute_and_record(
    state: &AppState,
    turn: &Turn,
    plugin: &Plugin,
    job: &ScheduledJob,
) -> Result<JobRunView, String> {
    let (id, name) = (&plugin.manifest.id, &plugin.manifest.name);
    let started_at = Utc::now();
    let started = Instant::now();
    tracing::info!(plugin = %id, job = %job.id, "scheduled job started");
    let span = tracing::info_span!("plugin.job", plugin = %id, job = %job.id, outcome = tracing::field::Empty);
    let ended = {
        use tracing::Instrument as _;
        holding(state, turn, id, &job.id, ask(state, plugin, job)).instrument(span.clone()).await
    };
    let finished_at = Utc::now();
    let (outcome, counted, runs_again) = match ended {
        Ended::Itself(outcome, counted) => {
            if let Err(e) = state.store.release_job_lease(id, &job.id, &turn.owner).await {
                tracing::warn!(plugin = %id, job = %job.id, error = %e, "couldn't release job lease");
            }
            (outcome, counted, false)
        }
        Ended::CutOff(why) => {
            let again = cut_off(state, id, &job.id, &turn.owner, finished_at).await.unwrap_or(true); // told: by cut_off
            let said = cut_off_words(name, "stopped or restarted", &format!(" once {name} is back"), again);
            (JobOutcome::failed(said).with_details(vec![why]), "cut_off", again)
        }
    };
    span.record("outcome", counted);
    crate::telemetry::record_plugin_call(id, "jobs", counted, started.elapsed());

    let run =
        state.store.record_job_run(id, &job.id, started_at, finished_at, &outcome).await.map_err(|e| e.to_string())?;
    let view = to_view(run);
    let JobOutcome { ok, message, .. } = outcome;

    // Notify connected browsers over SSE so Doctor/Jobs updates live.
    state.events.publish(
        &plugin.manifest.id,
        EmitEvent {
            kind: if ok { JOB_COMPLETED } else { JOB_FAILED }.into(),
            media_type: None,
            item_id: None,
            payload: serde_json::json!({
                "job_id": job.id,
                "label": job.label,
                "ok": ok,
                "message": message,
                "duration_ms": view.duration_ms,
                "runs_again": runs_again,
            }),
            ..Default::default()
        },
    );

    if ok {
        tracing::info!(plugin = %plugin.manifest.id, job = %job.id, duration_ms = view.duration_ms, %message, "scheduled job completed");
    } else {
        tracing::warn!(plugin = %plugin.manifest.id, job = %job.id, duration_ms = view.duration_ms, %message, "scheduled job failed");
    }

    Ok(view)
}

// ── UI API endpoints ─────────────────────────────────────────────────

/// `GET /api/v1/jobs`: declared jobs across live plugins and recent run history.
pub async fn list(_: Can<ToBrowse>, State(s): State<AppState>) -> Response {
    let read = tokio::try_join!(s.store.recent_job_runs(RECENT_RUNS_LIMIT), s.store.last_job_runs());
    let views = |runs: Vec<JobRun>| -> Vec<JobRunView> { runs.into_iter().map(to_view).collect() };
    let (runs, last) = match read {
        Ok((runs, last)) => (views(runs), views(last)),
        Err(e) => {
            tracing::error!(error = %e, "list job runs");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    };
    let mut jobs = Vec::new();
    for p in s.registry.live() {
        for j in &p.manifest.jobs {
            let last_run = last.iter().find(|r| r.plugin == p.manifest.id && r.job_id == j.id).cloned();
            jobs.push(ScheduledJobView {
                plugin: p.manifest.id.clone(),
                plugin_name: p.manifest.name.clone(),
                id: j.id.clone(),
                label: j.label.clone(),
                description: j.description.clone(),
                interval_secs: j.interval_secs,
                cron: j.cron.clone(),
                last_run,
            });
        }
    }
    Json(JobsOverview { jobs, runs }).into_response()
}

/// `GET /api/v1/jobs/runs/{id}` (admins with `run_fixes`): a run's details.
pub async fn run_details(_: Can<ToRunFixes>, State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    match s.store.job_run_details(id).await {
        Ok(Some(details)) => Json(JobRunDetails { details }).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, format!("no job run {id}")),
        Err(e) => {
            tracing::error!(error = %e, "read a job run's details");
            error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
        }
    }
}

/// `POST /api/v1/jobs/{plugin}/{id}/run` (admins with `run_fixes`): manually
/// runs one declared job immediately, respecting the cluster lease.
pub async fn run_now(
    Can(admin, _): Can<ToRunFixes>,
    State(s): State<AppState>,
    Path((plugin_id, job_id)): Path<(String, String)>,
) -> Response {
    let Some(plugin) = s.registry.find(&plugin_id) else {
        return error(StatusCode::NOT_FOUND, format!("no live plugin {plugin_id}"));
    };
    let Some(job) = plugin.manifest.jobs.iter().find(|j| j.id == job_id).cloned() else {
        return error(StatusCode::NOT_FOUND, format!("{plugin_id} has no scheduled job {job_id}"));
    };
    if let Some(why) = plugin.unconfigured() {
        return error(StatusCode::CONFLICT, format!("{plugin_id}: {why}"));
    }

    let now = Utc::now();
    let running = || error(StatusCode::CONFLICT, format!("{plugin_id}/{job_id} is already running"));
    let owner = format!("manual:{}", s.scheduler.owner);
    let Some(turn) = s.scheduler.turn(&plugin_id, &job_id, owner) else { return running() };
    match s.store.try_acquire_job_lease(&plugin_id, &job_id, &turn.owner, now, now + LEASE, None).await {
        Ok(true) => {}
        Ok(false) => return running(),
        Err(e) => {
            tracing::error!(%plugin_id, %job_id, error = %e, "manual job lease failed");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    }

    // Its own task: whoever asked for it may go, and it still finishes, lets
    // its lease go and is recorded.
    let running = s.scheduler.running.clone();
    let ran = running
        .spawn(async move {
            let ran = execute_and_record(&s, &turn, &plugin, &job).await;
            // Whoever asked for it looks for what it did next.
            s.changed(&plugin.manifest.id);
            if let Ok(run) = &ran {
                let what = format!("{}:{}", plugin.manifest.id, job.id);
                let came = format!("ok={} duration_ms={}", run.ok, run.duration_ms);
                crate::telemetry::audit(&admin.id, "job.run", "job", &what, &came);
            }
            ran
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    match ran {
        Ok(run) => Json(run).into_response(),
        Err(e) => {
            tracing::error!(%plugin_id, %job_id, error = %e, "manual job recording failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
        }
    }
}
