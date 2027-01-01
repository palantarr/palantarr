//! A downloader's jobs: each one recorded in the plugin's store (and held in
//! memory without a host), run up to so many at once, told as `queue`
//! and the download events tell it. The plugin says only how a job runs.
//!
//! A client that runs its own downloads watches them ([`DownloadWatch`]) to
//! tell each change once.

use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    BrokerRequest, Download, DownloadQueue, DownloadSubmitRequest, EmitEvent, JobOutcome, QueueRequest,
    events::{DOWNLOAD_COMPLETED, DOWNLOAD_FAILED, DOWNLOAD_STALLED},
    runtime::{self, Expect},
};

/// Hands `asked` to a download client (brokered `download.submit`), the
/// one for `protocol` where given: the client's answer, `None` when no
/// client offers it, or why it failed.
pub async fn submit(
    host: &runtime::Host,
    protocol: Option<&str>,
    asked: &DownloadSubmitRequest,
) -> Result<Option<Value>, String> {
    let resp = host
        .call_capability(
            &BrokerRequest::new(crate::service::DOWNLOAD_SUBMIT)
                .media_type(asked.media_type.clone())
                .tag(protocol)
                .payload(json!(asked)),
        )
        .await
        .map_err(|e| e.to_string())?;
    match resp.answers.into_iter().next() {
        Some(answer) => Ok(Some(answer.payload)),
        None if resp.failures.is_empty() => Ok(None),
        None => Err(resp.failures.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")),
    }
}

/// Where a job is (as the unified `queue` says it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// One download, as recorded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DownloadJob {
    pub id: String,
    pub url: String,
    pub title: String,
    /// The file it's saved as, when the downloader names it before it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The submitter's id for what it's downloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    pub status: JobStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub downloaded_bytes: u64,
    #[serde(default)]
    pub progress: f64,
    /// Where it was saved, once it's done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What to know of it, finished ([`Download::note`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// It failed because its source was away ([`Download::source_away`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_away: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl DownloadJob {
    /// A new job for `url`, queued or paused.
    pub fn new(id: impl Into<String>, url: impl Into<String>, title: impl Into<String>, paused: bool) -> Self {
        let now = Utc::now();
        Self {
            id: id.into(),
            url: url.into(),
            title: title.into(),
            filename: None,
            category: None,
            media_type: None,
            item_id: None,
            status: if paused { JobStatus::Paused } else { JobStatus::Queued },
            size_bytes: None,
            downloaded_bytes: 0,
            progress: 0.0,
            path: None,
            error: None,
            note: None,
            source_away: false,
            created_at: now,
            updated_at: now,
        }
    }

    /// Ended, with `error`.
    pub fn fail(&mut self, error: impl Into<String>) {
        self.status = JobStatus::Failed;
        self.error = Some(error.into());
        self.updated_at = Utc::now();
    }

    /// As `queue` and the download events tell it, fetched over
    /// `protocol`.
    pub fn download(&self, protocol: &str) -> Download {
        Download {
            id: self.id.clone(),
            title: self.title.clone(),
            status: self.status.as_str().into(),
            progress: self.progress,
            protocol: Some(protocol.into()),
            category: self.category.clone(),
            media_type: self.media_type.clone(),
            item_id: self.item_id.clone(),
            path: self.path.clone(),
            size_bytes: self.size_bytes,
            remaining_bytes: self.size_bytes.map(|s| s.saturating_sub(self.downloaded_bytes)),
            error: self.error.clone(),
            note: self.note.clone(),
            source_away: self.source_away,
            ..Default::default()
        }
    }
}

/// A downloader's jobs, kept in its store's `collection`; `protocol` and
/// `client` are how its downloads and queue name it.
#[derive(Clone)]
pub struct JobQueue {
    collection: &'static str,
    protocol: &'static str,
    client: &'static str,
    jobs: Arc<Mutex<BTreeMap<String, DownloadJob>>>,
    /// The jobs this process is running: one marked downloading that isn't
    /// here was left by a process that's gone. (No runner in wasm.)
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    running: Arc<Mutex<HashSet<String>>>,
    /// Whose turn it is; held while a pump chooses and starts, so one
    /// pump at a time reads the jobs as they are.
    #[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
    turns: Arc<tokio::sync::Mutex<Turns>>,
}

impl JobQueue {
    pub fn new(collection: &'static str, protocol: &'static str, client: &'static str) -> Self {
        Self {
            collection,
            protocol,
            client,
            jobs: Default::default(),
            running: Default::default(),
            #[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
            turns: Default::default(),
        }
    }

    /// Every job, newest first: the store's, or without one the ones held here.
    /// A failed read is logged, and lists those held here.
    pub async fn list(&self) -> Vec<DownloadJob> {
        let mut all: Vec<DownloadJob> = match runtime::host() {
            Some(host) => host
                .store()
                .list_all::<DownloadJob>(self.collection, "", None)
                .await
                .inspect_err(
                    |e| crate::log::warn!(error = e; "the downloads kept can't be read: those known here are listed"),
                )
                .map(|docs| docs.into_iter().map(|d| d.value).collect())
                .unwrap_or_default(),
            None => vec![],
        };
        if all.is_empty() {
            all = self.jobs.lock().map(|g| g.values().cloned().collect()).unwrap_or_default();
        } else if let Ok(mut held) = self.jobs.lock() {
            for job in &all {
                held.insert(job.id.clone(), job.clone());
            }
        }
        all.sort_by_key(|j| std::cmp::Reverse(j.created_at));
        all
    }

    /// Records `job`; an error if its store didn't take it.
    pub async fn save(&self, job: &DownloadJob) -> Result<(), crate::plugin::PluginError> {
        if let Some(host) = runtime::host() {
            let _ = host.store().put(self.collection, &job.id, job, Expect::Any).await?;
        }
        if let Ok(mut held) = self.jobs.lock() {
            held.insert(job.id.clone(), job.clone());
        }
        Ok(())
    }

    /// Forgets job `id`: what it was, if there was one; an error, and the
    /// job kept, if its store didn't forget it.
    pub async fn delete(&self, id: &str) -> Result<Option<DownloadJob>, crate::plugin::PluginError> {
        let held = self.jobs.lock().ok().and_then(|g| g.get(id).cloned());
        let mut removed = held;
        if let Some(host) = runtime::host() {
            if removed.is_none() {
                removed = host.store().get::<DownloadJob>(self.collection, id).await?.map(|d| d.value);
            }
            let _ = host.store().delete(self.collection, id, Expect::Any).await?;
        }
        if let Ok(mut g) = self.jobs.lock() {
            g.remove(id);
        }
        Ok(removed)
    }

    /// Emits `kind` about `job`, if there's a host to hear it; a failure is
    /// logged.
    pub async fn emit(&self, kind: &str, job: &DownloadJob) {
        crate::announce::emit_logged(&job.download(self.protocol).event(kind)).await;
    }

    /// Announces `job`'s end, if it has ended: `download.completed` or
    /// `download.failed`.
    pub async fn ended(&self, job: &DownloadJob) {
        match job.status {
            JobStatus::Completed => self.emit(DOWNLOAD_COMPLETED, job).await,
            JobStatus::Failed => self.emit(DOWNLOAD_FAILED, job).await,
            _ => {}
        }
    }

    /// The answer to `queue`.
    pub async fn queue(&self, payload: Value) -> Result<Value, crate::plugin::PluginError> {
        let asked = QueueRequest::from_payload(payload)
            .map_err(|e| crate::plugin::PluginError::BadRequest(format!("invalid queue request: {e}")))?;
        let items = self.list().await.iter().map(|j| j.download(self.protocol)).collect();
        Ok(json!(DownloadQueue { items }.for_queue(self.client, &asked)))
    }

    /// Takes `download.remove`'s job out: the request, and the job it named.
    pub async fn remove(
        &self,
        payload: Value,
    ) -> Result<(crate::DownloadRemoveRequest, DownloadJob), crate::plugin::PluginError> {
        let req: crate::DownloadRemoveRequest = serde_json::from_value(payload)
            .map_err(|e| crate::plugin::PluginError::BadRequest(format!("invalid download.remove body: {e}")))?;
        let id = req.id.trim().to_owned();
        if id.is_empty() {
            return Err(crate::plugin::PluginError::BadRequest("id is required".into()));
        }
        match self.delete(&id).await? {
            Some(job) => Ok((req, job)),
            None => Err(crate::plugin::PluginError::BadRequest(format!("{} job {id:?} not found", self.client))),
        }
    }
}

/// How a downloader runs one job: it's given the job, marked downloading,
/// and gives it back ended (completed or failed).
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
pub type Runner =
    Arc<dyn Fn(DownloadJob) -> std::pin::Pin<Box<dyn std::future::Future<Output = DownloadJob> + Send>> + Send + Sync>;

#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
impl JobQueue {
    /// Records `job` from work running in the background, where there's no
    /// caller to tell: a failure is logged.
    async fn keep(&self, job: &DownloadJob) {
        if let Err(e) = self.save(job).await {
            tracing::error!(job = %job.id, "couldn't record the job: {e}");
        }
    }

    /// Starts queued jobs until `max` run at once, each in the background
    /// through `run`, taking turns by category ([`next_up`]); a job left
    /// downloading by a process that's gone goes back in the queue first.
    /// Each ended job is recorded, announced (`download.completed` or
    /// `download.failed`), and pumps again. Goes on if its caller doesn't
    /// wait for it: whoever submitted a job may leave.
    pub fn pump(
        &self,
        max: usize,
        run: Runner,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        let starting = runtime::spawn(self.clone().start_queued(max, run));
        Box::pin(async move {
            if let Err(e) = starting.await {
                tracing::error!("the queued jobs couldn't be started: {e}");
            }
        })
    }

    async fn start_queued(self, max: usize, run: Runner) {
        let mut turns = self.turns.lock().await;
        let running = self.running.lock().map(|r| r.clone()).unwrap_or_default();
        let mut jobs = self.list().await;
        for job in jobs.iter_mut().filter(|j| j.status == JobStatus::Downloading && !running.contains(&j.id)) {
            job.status = JobStatus::Queued;
            job.updated_at = Utc::now();
            self.keep(job).await;
        }
        let free = max.saturating_sub(running.len());
        for mut job in next_up(jobs, &running, &turns, free) {
            let Some(place) = Place::taken(&self.running, &job.id) else {
                continue;
            };
            turns.taken(job.category.clone());
            job.status = JobStatus::Downloading;
            job.updated_at = Utc::now();
            self.keep(&job).await;
            let (me, run) = (self.clone(), run.clone());
            runtime::spawn(async move {
                let job = ended(&run, job).await;
                me.keep(&job).await;
                me.ended(&job).await;
                drop(place);
                me.pump(max, run).await;
            });
        }
    }
}

/// `job` as `run` leaves it; failed, if `run` panics.
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
async fn ended(run: &Runner, job: DownloadJob) -> DownloadJob {
    let mut left = job.clone();
    crate::under_way::to_its_end(async { run(job).await }).await.unwrap_or_else(|why| {
        tracing::error!(job = %left.id, "the download stopped on a fault of the plugin's own");
        left.fail(&why);
        left
    })
}

/// A running job's place among those run at once, free again however its
/// run ends.
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
struct Place {
    running: Arc<Mutex<HashSet<String>>>,
    id: String,
}

#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
impl Place {
    /// None if `id` is running already.
    fn taken(running: &Arc<Mutex<HashSet<String>>>, id: &str) -> Option<Place> {
        let new = running.lock().map(|mut r| r.insert(id.to_owned())).unwrap_or(false);
        new.then(|| Place { running: running.clone(), id: id.to_owned() })
    }
}

#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
impl Drop for Place {
    fn drop(&mut self) {
        if let Ok(mut r) = self.running.lock() {
            r.remove(&self.id);
        }
    }
}

/// Which category last had a job started, counted in starts: whose turn
/// it is next.
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
#[derive(Default)]
struct Turns {
    starts: u64,
    last: std::collections::HashMap<Option<String>, u64>,
}

#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
impl Turns {
    /// `category` has had a job started.
    fn taken(&mut self, category: Option<String>) {
        self.starts += 1;
        self.last.insert(category, self.starts);
    }
}

/// Up to `free` of `jobs`' queued ones to start, in turn: each place goes
/// to the category (opaque, as the submitter gave it) with the fewest
/// `running`, then the one whose turn was longest ago, then the one with
/// the oldest job waiting; within a category, oldest first. One
/// category's backlog holds no other back.
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
fn next_up(mut jobs: Vec<DownloadJob>, running: &HashSet<String>, turns: &Turns, free: usize) -> Vec<DownloadJob> {
    jobs.sort_by_key(|j| j.created_at);
    let mut busy = std::collections::HashMap::<Option<String>, usize>::new();
    let mut waiting = std::collections::HashMap::<Option<String>, std::collections::VecDeque<DownloadJob>>::new();
    for job in jobs {
        if running.contains(&job.id) {
            *busy.entry(job.category).or_default() += 1;
        } else if job.status == JobStatus::Queued {
            waiting.entry(job.category.clone()).or_default().push_back(job);
        }
    }
    let mut next = Vec::new();
    while next.len() < free {
        let Some(category) = waiting
            .iter()
            .filter_map(|(c, q)| q.front().map(|j| (c, j.created_at)))
            .min_by_key(|&(c, oldest)| (busy.get(c).copied().unwrap_or(0), turns.last.get(c).copied(), oldest, c))
            .map(|(c, _)| c.clone())
        else {
            break;
        };
        if let Some(job) = waiting.get_mut(&category).and_then(std::collections::VecDeque::pop_front) {
            *busy.entry(category).or_default() += 1;
            next.push(job);
        }
    }
    next
}

/// A download as its client has it now, and when it last moved if the client
/// knows (unix seconds); otherwise moving is its remaining bytes going down.
#[derive(Clone, Debug)]
pub struct Seen {
    pub download: Download,
    pub last_active: Option<i64>,
}

impl From<Download> for Seen {
    fn from(download: Download) -> Self {
        Seen { download, last_active: None }
    }
}

/// What a client's downloads were when last looked at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Watched {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub downloads: BTreeMap<String, Tracked>,
}

/// One download, as last looked at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tracked {
    /// The last event sent about it.
    #[serde(default)]
    pub last_event: Option<String>,
    #[serde(default)]
    pub remaining_bytes: Option<u64>,
    /// When it last moved (unix seconds).
    #[serde(default)]
    pub moved_at: i64,
}

impl Watched {
    /// What `seen` makes it, and the events for what changed: none the
    /// first time (what's there was there before), `download.completed` and
    /// `download.failed` once each, and `download.stalled` once a download
    /// hasn't moved in `stall_secs`. A download no longer seen is forgotten.
    pub fn observe(&self, seen: &[Seen], now: i64, stall_secs: i64) -> (Watched, Vec<EmitEvent>) {
        let mut next = Watched { initialized: true, downloads: BTreeMap::new() };
        let mut events = Vec::new();
        for Seen { download: d, last_active } in seen {
            let prior = self.downloads.get(&d.id);
            let moved = match (prior.and_then(|p| p.remaining_bytes), d.remaining_bytes) {
                (Some(was), Some(is)) => is < was,
                _ => prior.is_none(),
            };
            let waiting = matches!(d.status.as_str(), "paused" | "queued" | "importing");
            let moved_at = match last_active.filter(|at| *at > 0 && *at <= now) {
                _ if waiting => now,
                Some(at) => at,
                None if moved => now,
                None => prior.map_or(now, |p| p.moved_at),
            };
            let mut last_event = prior.and_then(|p| p.last_event.clone());
            let kind = match d.status.as_str() {
                "completed" => Some(DOWNLOAD_COMPLETED),
                "failed" => Some(DOWNLOAD_FAILED),
                "downloading" | "stalled" if now.saturating_sub(moved_at) >= stall_secs => Some(DOWNLOAD_STALLED),
                _ => None,
            };
            match kind {
                Some(kind) if last_event.as_deref() != Some(kind) => {
                    if self.initialized {
                        events.push(match kind {
                            DOWNLOAD_STALLED => Download {
                                status: "stalled".into(),
                                error: Some(format!(
                                    "Stalled for {} minute(s) with no progress",
                                    now.saturating_sub(moved_at) / 60
                                )),
                                ..d.clone()
                            }
                            .event(kind),
                            _ => d.event(kind),
                        });
                    }
                    last_event = Some(kind.into());
                }
                Some(_) => {}
                None if last_event.as_deref() == Some(DOWNLOAD_COMPLETED) => {}
                None => last_event = None,
            }
            next.downloads.insert(d.id.clone(), Tracked { last_event, remaining_bytes: d.remaining_bytes, moved_at });
        }
        (next, events)
    }
}

/// A download client's watch on its downloads, so it tells each change
/// once: kept in its store (held in memory without a host).
#[derive(Clone, Default)]
pub struct DownloadWatch {
    held: Arc<Mutex<Watched>>,
}

/// The job a download client watches its downloads with.
pub const HEALTH_JOB: &str = "download-health";

/// The setting saying how many minutes a download goes without moving
/// before it's stalled ([`DownloadWatch::tick`]).
pub const STALLED_MINUTES: &str = "stalledMinutes";

const DEFAULT_STALLED_MINUTES: i64 = 30;

/// The [`STALLED_MINUTES`] setting, described as its client says a stall.
pub fn stalled_setting(described: &str) -> crate::Setting {
    crate::Setting::new(STALLED_MINUTES, "Stalled threshold (minutes)", crate::SettingKind::Number)
        .default_value(DEFAULT_STALLED_MINUTES)
        .describe(described)
}

/// The minutes `s` sets for a stall ([`STALLED_MINUTES`]): whole, at least
/// one; else its default.
pub fn stalled_minutes(s: &crate::Resolved) -> i64 {
    s.number(STALLED_MINUTES).map_or(DEFAULT_STALLED_MINUTES, |v| (v as i64).max(1))
}

const WATCH_COLLECTION: &str = HEALTH_JOB;
const WATCH_KEY: &str = "state";

impl DownloadWatch {
    /// The job `id`: its [`HEALTH_JOB`], `run` at the time now (in Unix
    /// seconds, a [`DownloadWatch::tick`]'s); no other.
    pub async fn job(
        id: &str,
        run: impl AsyncFnOnce(i64) -> Result<(JobOutcome, Vec<EmitEvent>), runtime::PluginError>,
    ) -> Result<JobOutcome, runtime::PluginError> {
        if id != HEALTH_JOB {
            return Err(runtime::PluginError::Unsupported);
        }
        Ok(run(Utc::now().timestamp()).await?.0)
    }

    /// What it saw last: kept in the store, or in memory without a host.
    async fn load(&self) -> Result<Watched, String> {
        let Some(host) = runtime::host() else {
            return Ok(self.held.lock().map(|g| g.clone()).unwrap_or_default());
        };
        let kept = host.store().get::<Watched>(WATCH_COLLECTION, WATCH_KEY).await.map_err(|e| e.to_string())?;
        Ok(kept.map(|d| d.value).unwrap_or_default())
    }

    async fn save(&self, watched: &Watched) -> Result<(), String> {
        if let Ok(mut held) = self.held.lock() {
            *held = watched.clone();
        }
        let Some(host) = runtime::host() else { return Ok(()) };
        let put = host.store().put(WATCH_COLLECTION, WATCH_KEY, watched, Expect::Any).await;
        put.map_err(|e| e.to_string())?.map_err(|c| c.error)?;
        Ok(())
    }

    /// Looks at the client's downloads now (`stall_minutes` without moving is
    /// stalled): sends what changed ([`Watched::observe`]) and keeps what it
    /// saw. What changed is kept before it's sent, so nothing is sent twice
    /// (a restart reads it); when it can't be read or kept, nothing is sent
    /// and the job fails. An event that didn't go out is tried again next
    /// time.
    pub async fn tick(&self, seen: &[Seen], now: i64, stall_minutes: i64) -> (JobOutcome, Vec<EmitEvent>) {
        let prev = match self.load().await {
            Ok(prev) => prev,
            Err(e) => return (JobOutcome::failed(format!("couldn't read what it saw last: {e}")), vec![]),
        };
        let (mut next, events) = prev.observe(seen, now, stall_minutes.max(1) * 60);
        if let Err(e) = self.save(&next).await {
            return (JobOutcome::failed(format!("couldn't keep what it saw, so sent nothing: {e}")), vec![]);
        }
        let mut unsent = 0;
        if let Some(host) = runtime::host() {
            for ev in &events {
                if host.emit_event(ev).await.is_err() {
                    unsent += 1;
                    let id = ev.payload["id"].as_str().unwrap_or_default();
                    if let Some(t) = next.downloads.get_mut(id) {
                        t.last_event = prev.downloads.get(id).and_then(|p| p.last_event.clone());
                    }
                }
            }
        }
        let message = format!("Checked {} download(s); sent {} event(s)", seen.len(), events.len() - unsent);
        let outcome = match unsent {
            0 => JobOutcome::ok(message),
            n => match self.save(&next).await {
                Ok(()) => JobOutcome::failed(format!("{message}; {n} not sent")),
                Err(e) => JobOutcome::failed(format!("{message}; {n} not sent, and not kept to try again: {e}")),
            },
        };
        (outcome, events)
    }

    /// The downloads it last found stalled; none, if that can't be read
    /// (each is still listed as its client says).
    pub async fn stalled(&self) -> HashSet<String> {
        let watched = self.load().await;
        watched
            .inspect_err(|e| crate::log::warn!(error = e; "which downloads are stalled can't be read: none said to be"))
            .unwrap_or_default()
            .downloads
            .into_iter()
            .filter(|(_, t)| t.last_event.as_deref() == Some(DOWNLOAD_STALLED))
            .map(|(id, _)| id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_is_one_setting_in_whole_minutes_at_least_one() {
        let s = stalled_setting("Said stalled after this many minutes");
        assert_eq!((s.id.as_str(), s.default.clone()), (STALLED_MINUTES, Some(json!(30))));
        assert_eq!(s.description.as_deref(), Some("Said stalled after this many minutes"));
        let set = |v: Option<Value>| {
            let stored = v.map(|v| BTreeMap::from([(STALLED_MINUTES.to_owned(), v)])).unwrap_or_default();
            crate::Resolved::resolve("p", std::slice::from_ref(&s), &stored, |_| None)
        };
        assert_eq!(stalled_minutes(&set(Some(json!(10)))), 10);
        assert_eq!(stalled_minutes(&set(Some(json!(0)))), 1);
        assert_eq!(stalled_minutes(&set(None)), 30);
        assert_eq!(stalled_minutes(&crate::Resolved::default()), 30);
    }

    fn dl(id: &str, status: &str, remaining: u64) -> Seen {
        Download {
            id: id.into(),
            title: id.into(),
            status: status.into(),
            remaining_bytes: Some(remaining),
            ..Default::default()
        }
        .into()
    }

    fn kinds(events: &[EmitEvent]) -> Vec<(&str, &str)> {
        events.iter().map(|e| (e.kind.as_str(), e.payload["id"].as_str().unwrap_or_default())).collect()
    }

    const STALL: i64 = 30 * 60;

    #[test]
    fn the_first_look_sends_nothing() {
        let seen = [dl("done", "completed", 0), dl("broken", "failed", 5), dl("going", "downloading", 9)];
        let (w, events) = Watched::default().observe(&seen, 1_000, STALL);
        assert!(events.is_empty(), "{events:?}");
        assert!(w.initialized);
        let (_, events) = w.observe(&seen, 1_060, STALL);
        assert!(events.is_empty(), "what was there isn't news: {events:?}");
    }

    #[test]
    fn each_change_is_sent_once() {
        let (w, _) = Watched::default().observe(&[dl("a", "downloading", 9), dl("b", "downloading", 9)], 0, STALL);
        let seen = [dl("a", "completed", 0), dl("b", "failed", 9)];
        let (w, events) = w.observe(&seen, 60, STALL);
        assert_eq!(kinds(&events), [(DOWNLOAD_COMPLETED, "a"), (DOWNLOAD_FAILED, "b")]);
        let (_, events) = w.observe(&seen, 120, STALL);
        assert!(events.is_empty(), "{events:?}");
    }

    #[test]
    fn a_download_that_stops_moving_is_stalled_once() {
        let t0 = 10_000;
        let (w, _) = Watched::default().observe(&[dl("a", "downloading", 90)], t0, STALL);
        let (w, events) = w.observe(&[dl("a", "downloading", 90)], t0 + STALL - 60, STALL);
        assert!(events.is_empty());
        let (w, events) = w.observe(&[dl("a", "downloading", 90)], t0 + 31 * 60, STALL);
        assert_eq!(kinds(&events), [(DOWNLOAD_STALLED, "a")]);
        let stalled: Download = serde_json::from_value(events[0].payload.clone()).unwrap();
        assert_eq!(
            (stalled.status.as_str(), stalled.error.as_deref(), stalled.remaining_bytes),
            ("stalled", Some("Stalled for 31 minute(s) with no progress"), Some(90))
        );
        let (w, events) = w.observe(&[dl("a", "downloading", 90)], t0 + 40 * 60, STALL);
        assert!(events.is_empty(), "{events:?}");

        // It moves again, then stops again: stalled again.
        let (w, events) = w.observe(&[dl("a", "downloading", 50)], t0 + 41 * 60, STALL);
        assert!(events.is_empty());
        let (_, events) = w.observe(&[dl("a", "downloading", 50)], t0 + 72 * 60, STALL);
        assert_eq!(kinds(&events), [(DOWNLOAD_STALLED, "a")]);
    }

    #[test]
    fn the_clients_own_last_activity_counts() {
        let (w, _) = Watched::default().observe(&[], 0, STALL);
        let stuck = Seen { last_active: Some(100), ..dl("a", "stalled", 90) };
        let (_, events) = w.observe(&[stuck], 100 + 31 * 60, STALL);
        assert_eq!(kinds(&events), [(DOWNLOAD_STALLED, "a")], "seen for the first time, but idle a while");
    }

    #[test]
    fn waiting_isnt_stalling() {
        let (w, _) = Watched::default().observe(&[dl("a", "paused", 90), dl("b", "queued", 90)], 0, STALL);
        let (_, events) = w.observe(&[dl("a", "paused", 90), dl("b", "importing", 90)], 2 * STALL, STALL);
        assert!(events.is_empty(), "{events:?}");
    }

    #[test]
    fn a_finished_download_failing_later_is_sent_and_one_recovering_can_fail_again() {
        let (w, _) = Watched::default().observe(&[dl("a", "downloading", 9)], 0, STALL);
        let (w, _) = w.observe(&[dl("a", "completed", 0)], 60, STALL);
        let (w, events) = w.observe(&[dl("a", "downloading", 0)], 120, STALL);
        assert!(events.is_empty(), "rechecking isn't finishing again: {events:?}");
        let (w, events) = w.observe(&[dl("a", "failed", 0)], 180, STALL);
        assert_eq!(kinds(&events), [(DOWNLOAD_FAILED, "a")]);
        let (w, _) = w.observe(&[dl("a", "downloading", 5)], 240, STALL);
        let (_, events) = w.observe(&[dl("a", "failed", 5)], 300, STALL);
        assert_eq!(kinds(&events), [(DOWNLOAD_FAILED, "a")]);
    }

    #[test]
    fn a_download_gone_is_forgotten() {
        let (w, _) = Watched::default().observe(&[dl("a", "downloading", 9)], 0, STALL);
        let (w, _) = w.observe(&[], 60, STALL);
        assert!(w.downloads.is_empty());
    }

    #[tokio::test]
    async fn the_watch_keeps_what_it_saw_and_knows_whats_stalled() {
        let watch = DownloadWatch::default();
        let (outcome, events) = watch.tick(&[dl("a", "downloading", 9)], 0, 1).await;
        assert!(outcome.ok && events.is_empty());
        let (outcome, events) = watch.tick(&[dl("a", "downloading", 9)], 120, 1).await;
        assert!(outcome.ok, "{}", outcome.message);
        assert_eq!(kinds(&events), [(DOWNLOAD_STALLED, "a")]);
        assert_eq!(watch.stalled().await, HashSet::from(["a".to_owned()]));
    }

    #[tokio::test]
    async fn the_health_job_runs_now_and_no_other_job_is_there() {
        let watch = DownloadWatch::default();
        let ran = DownloadWatch::job(HEALTH_JOB, async |now| {
            assert!(now > 1_700_000_000, "{now}");
            Ok(watch.tick(&[], now, 1).await)
        })
        .await;
        assert!(ran.unwrap().ok);
        let other = DownloadWatch::job("other", async |_| panic!("not run")).await;
        assert!(matches!(other, Err(runtime::PluginError::Unsupported)));
    }
}
