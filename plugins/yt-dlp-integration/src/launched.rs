//! Running yt-dlp through the server's launcher (`palantarr_sdk::programs`),
//! as it runs hosted: a component runs no process. The server runs it only
//! where it's the user's own machine, once an admin approved yt-dlp (and
//! the ffmpeg and deno it runs) with their paths; each refusal says so,
//! and is what the download, the search or the Doctor check tells.
//!
//! A download's launch outlives the call that starts it: its id and how
//! far it's been read are kept in the plugin's store ([`LAUNCHES`]), and
//! the queue job follows it to its end, asking it how it's going as it
//! runs ([`follow`]).

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use palantarr_downloader::prelude::*;
use palantarr_sdk::{
    Launch, LaunchRequest, LaunchState,
    runtime::{Expect, Host, HostError},
};
use serde::{Deserialize, Serialize};

use crate::{Ran, YtDlpConfig};

/// The store collection of hosted downloads' launches, by job id.
const LAUNCHES: &str = "launches";
/// How long between asking a launch how it's going.
const EVERY: Duration = Duration::from_millis(500);
/// How many of a launch's last error lines are kept to tell.
const ERRORS_KEPT: usize = 20;
/// The program it launches.
const YT_DLP: &str = "yt-dlp";

/// A hosted download's launch, as far as it's been read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Following {
    launch: String,
    /// The last line read.
    after: u64,
    /// What it's written on standard output so far that isn't progress:
    /// the last line, where the file went.
    out: Option<String>,
    /// Its last lines on standard error.
    errors: Vec<String>,
}

impl Following {
    /// Takes in what `now` adds, `job`'s progress from it.
    fn read(&mut self, now: &Launch, job: &mut DownloadJob) {
        for line in &now.lines {
            self.after = line.n;
            if let Some(progress) = crate::ran::progress_of(&line.text) {
                job.progress = progress;
            } else if line.stderr {
                self.errors.push(line.text.clone());
                let over = self.errors.len().saturating_sub(ERRORS_KEPT);
                self.errors.drain(..over);
            } else if !line.text.trim().is_empty() {
                self.out = Some(line.text.trim().to_owned());
            }
        }
    }
}

/// A launch, asked how it's going until it ends or `until` passes.
struct Poll<'a> {
    host: &'a Host,
    id: String,
    after: u64,
    until: Instant,
    asked: bool,
    ended: bool,
}

impl<'a> Poll<'a> {
    /// Launch `id`, from line `after`, followed for `budget`: asked once at
    /// least.
    fn new(host: &'a Host, id: &str, after: u64, budget: Duration) -> Self {
        Poll { host, id: id.to_owned(), after, until: Instant::now() + budget, asked: false, ended: false }
    }

    /// How it's going now, with the lines since it was last asked; none once
    /// it's ended or `until` has passed. Waits a while between asking.
    async fn next(&mut self) -> Result<Option<Launch>, HostError> {
        if self.ended || (self.asked && Instant::now() + EVERY > self.until) {
            return Ok(None);
        }
        if self.asked {
            runtime::sleep(EVERY).await;
        }
        self.asked = true;
        let now = self.host.launch_status(&self.id, self.after).await?;
        self.after = now.lines.last().map_or(self.after, |l| l.n);
        self.ended = !now.running();
        Ok(Some(now))
    }
}

impl Ran {
    /// How `launch` ended, given what it wrote to standard output and error.
    fn ended(launch: &Launch, out: Vec<String>, errors: Vec<String>) -> Self {
        let ended = match (launch.state, launch.exit_code, &launch.error) {
            (_, _, Some(error)) => format!("failed: {error}"),
            (LaunchState::Exited, Some(code), _) => format!("exited with {code}"),
            (LaunchState::Stopped, ..) => "was stopped".into(),
            _ => "ended".into(),
        };
        let ok = launch.state == LaunchState::Exited && launch.exit_code == Some(0);
        Ran { ok, ended, out, errors, launched: true }
    }
}

/// Why a launch couldn't be asked for or about, as a job, a search or a
/// check tells it: the server's own words, where it gives a reason.
fn refused(e: HostError) -> String {
    match e {
        HostError::PermissionDenied { message, .. } => message,
        HostError::Server(why) if why.contains("no launcher here") => {
            format!("yt-dlp not run: {why}: run yt-dlp-integration's own image, which has yt-dlp, ffmpeg and deno")
        }
        other => format!("yt-dlp not run: {other}"),
    }
}

/// The server, as this call reaches it.
fn host() -> Result<Host, String> {
    runtime::host().ok_or_else(|| "yt-dlp not run: no server to launch it through".to_owned())
}

/// Starts `template` with `values`: its launch.
async fn launch(host: &Host, template: &str, values: BTreeMap<String, String>) -> Result<Launch, String> {
    let req = LaunchRequest { values, ..LaunchRequest::new(YT_DLP, template) };
    host.launch(&req).await.map_err(refused)
}

/// Runs `template` with `values` for `budget` at most: how it ended,
/// stopped there if it hadn't.
async fn run(template: &str, values: BTreeMap<String, String>, budget: Duration) -> Result<Ran, String> {
    let host = host()?;
    let started = launch(&host, template, values).await?;
    let mut poll = Poll::new(&host, &started.id, 0, budget);
    let (mut out, mut errors) = (vec![], vec![]);
    while let Some(now) = poll.next().await.map_err(refused)? {
        for l in &now.lines {
            if l.stderr { &mut errors } else { &mut out }.push(l.text.clone());
        }
        if !now.running() {
            return Ok(Ran::ended(&now, out, errors));
        }
    }
    if let Err(e) = host.stop_launch(&started.id).await {
        palantarr_sdk::log::warn!(launch = started.id, error = e; "a launch past its time wasn't stopped");
    }
    Err(format!("yt-dlp didn't finish within {}s", budget.as_secs()))
}

/// What yt-dlp reads `url` as, within `budget`.
pub async fn probe(url: &str, budget: Duration) -> Result<Ran, PluginError> {
    let values = BTreeMap::from([("url".to_owned(), url.to_owned())]);
    run("probe", values, budget).await.map_err(PluginError::Upstream)
}

/// Whether yt-dlp runs through the launcher: its version.
pub async fn version(budget: Duration) -> Result<Ran, String> {
    run("version", BTreeMap::new(), budget).await
}

/// Takes hosted `job` a step on (the call that submits it): launches it,
/// or asks the launch it has how it's going once, its progress and launch
/// recorded, and finishes it once the launch has ended. A launch that
/// can't be started or followed fails the job, saying why, and is stopped.
pub async fn download(queue: &JobQueue, cfg: &YtDlpConfig, job: &mut DownloadJob) {
    if let Err(why) = step(queue, cfg, job).await {
        job.fail(why);
        stop(&job.id).await;
    }
}

async fn step(queue: &JobQueue, cfg: &YtDlpConfig, job: &mut DownloadJob) -> Result<(), String> {
    let mut f = following(queue, cfg, job).await?;
    if ask(&mut f, job).await? {
        forget(&job.id).await;
        return Ok(());
    }
    keep(&job.id, &f).await
}

/// Follows hosted `jobs` (each downloading) until each has ended or
/// `budget` has passed, asking each one's launch how it's going every
/// [`EVERY`] (launching one that has none): a job is recorded as its
/// progress moves, and recorded and announced as it ends. One that can't be
/// followed fails, saying why, its launch stopped; one removed meanwhile
/// (its launch record gone) is let go.
pub async fn follow(queue: &JobQueue, cfg: &YtDlpConfig, jobs: Vec<DownloadJob>, budget: Duration) {
    let until = Instant::now() + budget;
    let mut going = Vec::new();
    for mut job in jobs {
        match following(queue, cfg, &mut job).await {
            Ok(f) => going.push((job, f)),
            Err(why) => failed(queue, job, why).await,
        }
    }
    loop {
        let mut still = Vec::with_capacity(going.len());
        for (job, f) in going {
            still.extend(round(queue, job, f).await);
        }
        going = still;
        if going.is_empty() || Instant::now() + EVERY > until {
            break;
        }
        runtime::sleep(EVERY).await;
    }
    for (job, f) in going {
        if let Err(why) = keep(&job.id, &f).await {
            palantarr_sdk::log::warn!(job = job.id, error = why; "a hosted download's launch wasn't recorded");
        }
        record(queue, &job).await;
    }
}

/// One round of [`follow`] for `job`: it again if its launch is still
/// running and it's still wanted.
async fn round(queue: &JobQueue, mut job: DownloadJob, mut f: Following) -> Option<(DownloadJob, Following)> {
    let was = job.progress;
    let ended = match ask(&mut f, &mut job).await {
        Ok(ended) => ended,
        Err(why) => {
            failed(queue, job, why).await;
            return None;
        }
    };
    if (ended || job.progress != was) && !launched(&job.id).await {
        return None;
    }
    if !ended {
        if job.progress != was {
            record(queue, &job).await;
        }
        return Some((job, f));
    }
    record(queue, &job).await;
    queue.ended(&job).await;
    forget(&job.id).await;
    None
}

/// `job`'s launch as recorded, or, with none, launched now and recorded,
/// the job then downloading and saved.
async fn following(queue: &JobQueue, cfg: &YtDlpConfig, job: &mut DownloadJob) -> Result<Following, String> {
    let host = host()?;
    if let Some(doc) = host.store().get::<Following>(LAUNCHES, &job.id).await.map_err(refused)? {
        return Ok(doc.value);
    }
    let started = launch(&host, "download", crate::download_values(cfg, job)).await?;
    let f = Following { launch: started.id, ..Default::default() };
    keep(&job.id, &f).await?;
    job.status = JobStatus::Downloading;
    job.updated_at = chrono::Utc::now();
    queue.save(job).await.map_err(|e| e.to_string())?;
    Ok(f)
}

/// Asks `f`'s launch how it's going, once, taking in what it's written
/// since: whether it has ended, `job` then finished.
async fn ask(f: &mut Following, job: &mut DownloadJob) -> Result<bool, String> {
    let now = host()?.launch_status(&f.launch, f.after).await.map_err(|e| match e {
        HostError::Server(why) if why.contains("HTTP 404") => {
            format!("its launch is gone (the server restarted, or forgot it): submit it again ({why})")
        }
        e => refused(e),
    })?;
    f.read(&now, job);
    job.updated_at = chrono::Utc::now();
    if now.running() {
        return Ok(false);
    }
    crate::finish(job, &Ran::ended(&now, f.out.iter().cloned().collect(), f.errors.clone()));
    Ok(true)
}

/// `job`, failed with `why`: its launch stopped, recorded and announced.
async fn failed(queue: &JobQueue, mut job: DownloadJob, why: String) {
    job.fail(why);
    stop(&job.id).await;
    record(queue, &job).await;
    queue.ended(&job).await;
}

/// Records `job`; a failure is logged.
async fn record(queue: &JobQueue, job: &DownloadJob) {
    if let Err(e) = queue.save(job).await {
        palantarr_sdk::log::warn!(job = job.id, error = e; "a hosted download's progress wasn't recorded");
    }
}

/// Records job `id`'s launch `f`.
async fn keep(id: &str, f: &Following) -> Result<(), String> {
    host()?
        .store()
        .put(LAUNCHES, id, f, Expect::Any)
        .await
        .map(drop)
        .map_err(|e| format!("its launch can't be recorded: {e}"))
}

/// Forgets job `id`'s launch; a failure is logged.
async fn forget(id: &str) {
    let Some(host) = runtime::host() else { return };
    if let Err(e) = host.store().delete(LAUNCHES, id, Expect::Any).await {
        palantarr_sdk::log::warn!(job = id, error = e; "a download's launch record wasn't forgotten");
    }
}

/// Whether job `id` has a launch recorded.
pub async fn launched(id: &str) -> bool {
    let Some(host) = runtime::host() else { return false };
    matches!(host.store().get::<Following>(LAUNCHES, id).await, Ok(Some(_)))
}

/// Stops job `id`'s launch, if it has one, and forgets it; a failure is
/// logged.
pub async fn stop(id: &str) {
    let Some(host) = runtime::host() else { return };
    let Ok(Some(doc)) = host.store().get::<Following>(LAUNCHES, id).await else { return };
    if let Err(e) = host.stop_launch(&doc.value.launch).await {
        palantarr_sdk::log::warn!(job = id, launch = doc.value.launch, error = e; "a download's launch wasn't stopped");
    }
    forget(id).await;
}
