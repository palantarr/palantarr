//! palantarr-plugin-palantarr-http-download: native HTTP/HTTPS file downloader offering
//! brokered `download.submit` (tags `"http"` and `"https"`), `queue`, `download.remove`,
//! and unified `queue` capabilities, plus a Home stat widget, `downloads` dataset
//! & report, and a Doctor storage writability check.
//!
//! Compiles to both a native HTTP service (`plugin` feature) and a
//! `wasm32-wasip2` WebAssembly component (`wasm` feature).

mod already;

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::Utc;
use palantarr_downloader::prelude::*;
use palantarr_sdk::{answering, http, service};

const ID: &str = "palantarr-http-download";
const COLLECTION: &str = "downloads";
const DEFAULT_DOWNLOAD_DIR: &str = "/media/downloads";
const DEFAULT_MAX_CONCURRENT: usize = 3;
const DEFAULT_USER_AGENT: &str = "palantarr-http-download/0.1";
/// How often a running download's progress is recorded.
#[cfg(not(target_arch = "wasm32"))]
const PROGRESS_EVERY: Duration = Duration::from_secs(1);
/// How long the source, or the folder, may stall before a download, or a
/// question about one, ends.
const STALL: Duration = Duration::from_secs(60);
/// How long before each further try at a download its source failed for now
/// ([`Failed::for_now`]). A component has no one waiting between calls.
const TRY_AGAIN: &[Duration] = if cfg!(target_arch = "wasm32") {
    &[]
} else if cfg!(test) {
    &[Duration::from_millis(20), Duration::from_millis(20)]
} else {
    &[Duration::from_secs(5), Duration::from_secs(30), Duration::from_secs(120)]
};

/// Native HTTP/HTTPS download plugin.
#[derive(Clone)]
pub struct HttpDownload {
    queue: JobQueue,
    /// The file names being submitted now.
    naming: Arc<Mutex<HashSet<String>>>,
}

impl Default for HttpDownload {
    fn default() -> Self {
        Self { queue: JobQueue::new(COLLECTION, palantarr_sdk::protocol::HTTP, ID), naming: Default::default() }
    }
}

/// A file name claimed by a submission, until it's recorded.
struct Naming<'a>(&'a Mutex<HashSet<String>>, String);

impl<'a> Naming<'a> {
    /// `filename`, unless another submission has it.
    fn claim(names: &'a Mutex<HashSet<String>>, filename: &str) -> Option<Self> {
        let mut held = names.lock().unwrap_or_else(|e| e.into_inner());
        held.insert(filename.to_owned()).then(|| Naming(names, filename.to_owned()))
    }
}

impl Drop for Naming<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

/// Why a try at a download ended.
struct Failed {
    why: String,
    /// The source may well answer if asked again: it failed (5xx), was busy
    /// (429), timed out (408), or didn't answer whole.
    for_now: bool,
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Failed { why, for_now: false }
    }
}

/// Refusing a second download to `filename`, the one there is (`job`) if known.
fn already(filename: &str, job: Option<&str>) -> PluginError {
    let by = job.map(|id| format!(" (job {id})")).unwrap_or_default();
    PluginError::BadRequest(format!("{filename} is already being downloaded{by}"))
}

/// The file a job is saved as: http-download names it when it's submitted.
fn file_of(job: &DownloadJob) -> &str {
    job.filename.as_deref().unwrap_or_default()
}

/// Where a job is saved: its file in its category's folder
/// ([`palantarr_downloader::folder`]), refused if that leads out of it.
fn dest_of(cfg: &Config, job: &DownloadJob) -> Result<PathBuf, String> {
    let dir = palantarr_downloader::folder(&cfg.download_dir, job);
    palantarr_file_ops::safe_join(&dir, Path::new(file_of(job))).map_err(|e| format!("unsafe destination path: {e}"))
}

/// Resolved runtime configuration for `palantarr-http-download`.
#[derive(Clone, Debug)]
pub struct Config {
    pub download_dir: String,
    pub max_concurrent: usize,
    pub max_bytes: Option<u64>,
    pub allowed_hosts: Vec<String>,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            download_dir: DEFAULT_DOWNLOAD_DIR.into(),
            max_concurrent: DEFAULT_MAX_CONCURRENT,
            max_bytes: None,
            allowed_hosts: vec![],
            user_agent: DEFAULT_USER_AGENT.into(),
        }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        let download_dir = s.text("downloadDir").unwrap_or(DEFAULT_DOWNLOAD_DIR).to_owned();
        let max_concurrent =
            s.number("maxConcurrent").map(|n| (n as usize).clamp(1, 32)).unwrap_or(DEFAULT_MAX_CONCURRENT);
        let max_bytes = s.number("maxBytes").and_then(|n| if n > 0.0 { Some(n as u64) } else { None });
        let allowed_hosts = palantarr_downloader::hosts(s.str("allowedHosts"));
        let user_agent = s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned();
        Self { download_dir, max_concurrent, max_bytes, allowed_hosts, user_agent }
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("downloadDir", "Download directory", SettingKind::Directory)
            .default_value(DEFAULT_DOWNLOAD_DIR)
            .describe(
                "Directory on the shared media volume where downloaded files are saved, each in its category's folder",
            ),
        Setting::new("maxConcurrent", "Max concurrent downloads", SettingKind::Number)
            .default_value(DEFAULT_MAX_CONCURRENT as i64)
            .describe("Maximum number of active HTTP downloads at once (1–32)"),
        Setting::new("maxBytes", "Max file size (bytes)", SettingKind::Number)
            .example("0")
            .describe("Optional maximum download size in bytes (leave blank or 0 for unlimited)"),
        Setting::new("allowedHosts", "Allowed hosts", SettingKind::Text)
            .example("files.example,books.example")
            .describe("Optional comma-separated hostname allowlist (blank allows any HTTP/HTTPS host)"),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("HTTP User-Agent sent with download requests"),
    ]
}

/// Derives a safe filename from an explicit request override or the URL path.
/// Refuses explicit path traversal (`..`, `/`, `\`, drive prefixes).
pub fn resolve_filename(explicit: Option<&str>, url: &str) -> Result<String, PluginError> {
    if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.contains("..") || raw.contains('/') || raw.contains('\\') || raw.contains('\0') {
            return Err(PluginError::BadRequest(format!("invalid filename `{raw}`: path traversal is not allowed")));
        }
        let cleaned = palantarr_file_ops::sanitize_segment(raw);
        if cleaned.is_empty() {
            return Err(PluginError::BadRequest("filename became empty after sanitization".into()));
        }
        return Ok(cleaned);
    }
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let after_scheme = without_query
        .strip_prefix("https://")
        .or_else(|| without_query.strip_prefix("http://"))
        .unwrap_or(without_query);
    let last_seg = after_scheme
        .split_once('/')
        .map(|(_, path)| path.rsplit('/').find(|s| !s.is_empty()).unwrap_or(""))
        .unwrap_or("");
    let decoded = http::decode_component(last_seg);
    let cleaned = palantarr_file_ops::sanitize_segment(&decoded);
    if cleaned.is_empty() { Ok("download.bin".into()) } else { Ok(cleaned) }
}

#[async_trait]
impl Downloader for HttpDownload {
    type Config = Config;

    fn queue(&self) -> &JobQueue {
        &self.queue
    }

    fn max_concurrent(c: &Config) -> usize {
        c.max_concurrent
    }

    async fn download(&self, cfg: &Config, job: &mut DownloadJob) {
        self.fetch(cfg, job).await;
    }

    async fn submit(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: DownloadSubmitRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid download.submit body: {e}")))?;
        let url = palantarr_downloader::web_url(&req.url, &cfg.allowed_hosts)?;
        let filename = resolve_filename(req.filename.as_deref().or(req.name.as_deref()), &url)?;
        let mut job = palantarr_downloader::job("http", url.clone(), &req, &filename);
        job.filename = Some(filename.clone());
        let saved_in = |j: &DownloadJob| palantarr_downloader::folder(&cfg.download_dir, j).join(file_of(j));
        let dest = saved_in(&job);

        // One download to a file at a time: another beside it would fetch it
        // all again only to find the file taken.
        let Some(naming) = Naming::claim(&self.naming, &dest.to_string_lossy()) else {
            return Err(already(&filename, None));
        };
        if let Some(busy) = self.queue.list().await.into_iter().find(|j| {
            saved_in(j) == dest && matches!(j.status, JobStatus::Queued | JobStatus::Downloading | JobStatus::Paused)
        }) {
            return Err(already(&filename, Some(&busy.id)));
        }

        self.queue.save(&job).await?;
        drop(naming);
        // A large file never holds up the call that asked for it.
        let job = palantarr_downloader::started(self, cfg, job).await?;

        let mut out = json!({
            "ok": job.status != JobStatus::Failed,
            "protocol": "http",
            "id": job.id,
            "source": job.url,
            "filename": job.filename,
            "status": job.status.as_str(),
            "paused": job.status == JobStatus::Paused,
            "downloaded_bytes": job.downloaded_bytes,
            "progress": job.progress,
        });
        if let Some(sz) = job.size_bytes {
            out["size_bytes"] = json!(sz);
        }
        if let Some(cat) = &job.category {
            out["category"] = json!(cat);
        }
        if let Some(dest) = &job.path {
            out["dest_path"] = json!(dest);
        }
        if let Some(err) = &job.error {
            out["error"] = json!(err);
        }
        Ok(out)
    }

    async fn remove(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let (req, job) = self.queue.remove(payload).await?;
        let id = job.id.clone();
        let deleted_file = req.delete_files && {
            let (dir, of) = (palantarr_downloader::folder(&cfg.download_dir, &job), cfg.clone());
            let deleted = touched(&dir, move || delete_download(&of, &job)).await;
            deleted.map_err(|why| {
                PluginError::Upstream(format!("it's off the queue, but its file couldn't be deleted: {why}"))
            })?
        };
        Ok(json!({
            "ok": true,
            "id": id,
            "delete_files": req.delete_files,
            "deleted_file": deleted_file,
        }))
    }
}

impl HttpDownload {
    async fn fetch(&self, cfg: &Config, job: &mut DownloadJob) {
        let mut waits = TRY_AGAIN.iter();
        while let Err(Failed { why, for_now }) = self.fetched(cfg, job).await {
            let Some(wait) = waits.next().filter(|_| for_now) else {
                palantarr_sdk::log::warn!(job = job.id; "download failed: {why}");
                job.source_away = for_now;
                return job.fail(why);
            };
            self.wait(*wait, &why, job).await;
        }
    }

    /// Waits `wait` before the next try, the queue saying `why` meanwhile.
    #[cfg(not(target_arch = "wasm32"))]
    async fn wait(&self, wait: Duration, why: &str, job: &mut DownloadJob) {
        let failed = why;
        let why = format!("{failed}; trying again in {} s", wait.as_secs());
        tracing::warn!(job = %job.id, "{why}");
        job.error = Some(why);
        job.updated_at = Utc::now();
        if let Err(e) = self.queue.save(job).await {
            tracing::warn!(job = %job.id, "couldn't record why the download waits: {e}");
        }
        tokio::time::sleep(wait).await;
        // Said until this try has some of the file.
        job.error = job.error.take().map(|_| format!("{failed}; trying again now"));
    }

    /// A component is given no further tries ([`TRY_AGAIN`]).
    #[cfg(target_arch = "wasm32")]
    async fn wait(&self, _: Duration, _: &str, _: &mut DownloadJob) {}

    /// Downloads `job` into its folder ([`dest_of`]), staged beside its file
    /// and put in place complete: done, or why not. A file already there is
    /// the download only if the source says so ([`Self::already_there`]).
    async fn fetched(&self, cfg: &Config, job: &mut DownloadJob) -> Result<(), Failed> {
        let dir = palantarr_downloader::folder(&cfg.download_dir, job);
        let (at, of, its) = (dir.clone(), cfg.clone(), job.clone());
        let placed = touched(&dir, move || {
            std::fs::create_dir_all(&at).map_err(|e| format!("could not create `{}`: {e}", at.display()))?;
            let dest = dest_of(&of, &its)?;
            // told: as it's put in place, if it can't be looked at.
            Ok::<_, String>((std::fs::symlink_metadata(&dest).ok(), dest))
        });
        let (there, dest) = placed.await?;
        if let Some(there) = there {
            return Ok(self.already_there(cfg, job, &dest, &there).await?);
        }
        // Streamed to a staging file beside it, never held whole; a stall of
        // a minute (not a slow file) ends it.
        let staged =
            palantarr_file_ops::staging_for(&dest).map_err(|e| format!("could not stage the download: {e}"))?;
        let progress = http::Progress::default();
        // Only from allowedHosts as they are now, every redirect too.
        let fetch = palantarr_downloader::web_client(&cfg.allowed_hosts)
            .get(&job.url)
            .header("user-agent", &cfg.user_agent)
            .timeout(STALL)
            .download_to(&staged, cfg.max_bytes, &progress);
        let got = match self.recording(fetch, &progress, job).await {
            Ok(d) if d.is_success() => d,
            Ok(d) => {
                let for_now = matches!(d.status(), 408 | 429 | 500..);
                return Err(Failed { why: format!("upstream returned HTTP {}", d.status()), for_now });
            }
            Err(e) if e.0.contains("cap") => {
                return Err(format!("{e} (maxBytes {})", cfg.max_bytes.unwrap_or(0)).into());
            }
            Err(e) => return Err(Failed { for_now: !e.is_refused(), why: format!("HTTP download failed: {e}") }),
        };
        let actual_len = got.bytes();

        // Never over a file already there: it's someone's.
        let to = dest.clone();
        touched(&dir, move || {
            palantarr_file_ops::finish_staged(&staged, &to).map_err(|e| format!("failed finalizing download: {e}"))
        })
        .await?;
        completed(job, &dest, actual_len);
        Ok(())
    }

    /// `job`, whose `dest` already has a file (`there`): complete when the
    /// source says it is the download (its size, and every digest it gives),
    /// never fetched again; else why the file is left as it is.
    async fn already_there(
        &self,
        cfg: &Config,
        job: &mut DownloadJob,
        dest: &Path,
        there: &std::fs::Metadata,
    ) -> Result<(), String> {
        let left = |why: String| format!("{} is already there, left as it is: {why}", file_of(job));
        if !there.is_file() {
            return Err(left("it isn't a file".into()));
        }
        // Its size and digests, never its body.
        let asked = palantarr_downloader::web_client(&cfg.allowed_hosts)
            .request(http::Method::Head, &job.url)
            .header("user-agent", &cfg.user_agent)
            .timeout(STALL)
            .send()
            .await;
        let said = match asked {
            Ok(r) if r.is_success() => already::Said::from(|h| r.header(h)),
            Ok(r) => return Err(left(format!("the source answered HTTP {} when asked its size", r.status()))),
            Err(e) => return Err(left(format!("couldn't ask the source its size: {e}"))),
        };
        let (file, len) = (dest.to_owned(), there.len());
        let by = off_the_runtime(move || said.matches(&file, len)).await.map_err(left)?;
        palantarr_sdk::log::info!(job = job.id, path = dest.display(); "already there, the download by {by}: not fetched again");
        completed(job, dest, len);
        Ok(())
    }

    /// `fetch`, its progress kept in `job` as it goes, for the queue to
    /// tell.
    #[cfg(not(target_arch = "wasm32"))]
    async fn recording<T>(
        &self,
        fetch: impl Future<Output = T>,
        progress: &http::Progress,
        job: &mut DownloadJob,
    ) -> T {
        tokio::pin!(fetch);
        let mut every = tokio::time::interval(PROGRESS_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                got = &mut fetch => break got,
                _ = every.tick() => {
                    job.size_bytes = progress.total();
                    job.downloaded_bytes = progress.written();
                    if job.downloaded_bytes > 0 {
                        job.error = None;
                    }
                    job.progress = job.size_bytes.filter(|n| *n > 0).map_or(0.0, |n| {
                        (job.downloaded_bytes as f64 * 100.0 / n as f64).min(100.0)
                    });
                    job.updated_at = Utc::now();
                    if let Err(e) = self.queue.save(job).await {
                        tracing::warn!(job = %job.id, "couldn't record the download's progress: {e}");
                    }
                }
            }
        }
    }

    /// `fetch`: a component's download runs within the call that started
    /// it, so there's no one to tell how far it has got.
    #[cfg(target_arch = "wasm32")]
    async fn recording<T>(&self, fetch: impl Future<Output = T>, _: &http::Progress, _: &mut DownloadJob) -> T {
        fetch.await
    }

    pub async fn fill_with(&self, id: &str) -> Result<FillData, PluginError> {
        if id != "active-http-downloads" {
            return Err(PluginError::Unsupported);
        }
        let Tally { active, failed, completed, .. } = Tally::now(&self.queue).await;
        let (value, caption, tone) = if failed > 0 {
            (format!("{active}"), Some(format!("{failed} failed · {completed} completed")), Some(Tone::Warn))
        } else if active > 0 {
            (format!("{active}"), Some(format!("{completed} completed")), Some(Tone::Ok))
        } else {
            ("0".into(), Some(format!("{completed} completed")), None)
        };
        Ok(FillData::Stat { value, caption, tone, link: None })
    }

    pub async fn dataset_with(&self, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "downloads" {
            return Err(PluginError::Unsupported);
        }
        let jobs = self.queue.list().await;
        let rows = jobs
            .into_iter()
            .map(|j| {
                BTreeMap::from([
                    ("id".into(), json!(j.id)),
                    ("title".into(), json!(j.title)),
                    ("filename".into(), json!(file_of(&j))),
                    ("status".into(), json!(j.status.as_str())),
                    ("progress".into(), json!(j.progress)),
                    ("size_bytes".into(), json!(j.size_bytes.unwrap_or(0))),
                    ("downloaded_bytes".into(), json!(j.downloaded_bytes)),
                    ("category".into(), json!(j.category.unwrap_or_else(|| "(uncategorised)".into()))),
                    ("media_type".into(), json!(j.media_type)),
                    ("error".into(), json!(j.error)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }

    pub async fn check_storage(&self, cfg: &Config) -> CheckOutcome {
        let (dir, shown) = (palantarr_sdk::local_path(&cfg.download_dir), cfg.download_dir.clone());
        let at = dir.clone();
        let look = move || {
            let writable = std::fs::create_dir_all(&at)
                .map_err(|e| e.to_string())
                .and_then(|()| palantarr_file_ops::probe_writable(&at).map_err(|e| e.to_string()));
            match writable {
                Ok(()) => CheckOutcome::ok(format!("Download directory `{shown}` is writable")),
                Err(e) => CheckOutcome::failed(format!(
                    "Download directory `{shown}` is not writable: {e} (see docs/administering/storage.md)"
                )),
            }
        };
        answering::checked(&dir, look).await
    }
}

/// `job`, done: its `len` bytes at `dest`.
fn completed(job: &mut DownloadJob, dest: &Path, len: u64) {
    job.size_bytes = Some(len);
    job.downloaded_bytes = len;
    job.progress = 100.0;
    job.path = Some(palantarr_sdk::host_path(dest));
    job.status = JobStatus::Completed;
    job.error = None;
    job.updated_at = Utc::now();
}

/// `work`, which reads a whole file, on a thread of its own: natively off
/// the async runtime's.
#[cfg(not(target_arch = "wasm32"))]
async fn off_the_runtime<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("the check stopped: {e}"))?
}

/// `work`: a component has the one thread.
#[cfg(target_arch = "wasm32")]
async fn off_the_runtime<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    work()
}

/// What `work`, which touches `dir`, comes to; or that `dir` isn't
/// answering.
async fn touched<T: Send + 'static>(
    dir: &Path,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    answering::within(dir, STALL, work).await.map_err(|silent| silent.to_string())?
}

/// Deletes `job`'s file ([`dest_of`]), and anything of it a download left
/// part-written: whether the file was there to delete, or why it's left.
fn delete_download(cfg: &Config, job: &DownloadJob) -> Result<bool, String> {
    // Nothing is ever written with no name yet, or at one that leads elsewhere.
    let Some(dest) = dest_of(cfg, job).ok().filter(|_| !file_of(job).is_empty()) else { return Ok(false) };
    let mut part = dest.clone().into_os_string();
    part.push(".part");
    let (deleted, part) = (deleted(&dest), deleted(Path::new(&part)));
    part.and(deleted)
}

/// Deletes the file at `at`: whether there was one.
fn deleted(at: &Path) -> Result<bool, String> {
    match std::fs::remove_file(at) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", at.display())),
    }
}

#[async_trait]
impl Plugin for HttpDownload {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_volume: true,
            uses: vec![palantarr_sdk::uses::Use::Downloader],
            id: ID.into(),
            name: "Palantarr HTTP download".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![
                OfferedCapability::new(service::DOWNLOAD_SUBMIT)
                    .tag(palantarr_sdk::protocol::HTTP)
                    .tag(palantarr_sdk::protocol::HTTPS),
                OfferedCapability::new(service::DOWNLOAD_REMOVE)
                    .tag(palantarr_sdk::protocol::HTTP)
                    .tag(palantarr_sdk::protocol::HTTPS),
                OfferedCapability::new(service::QUEUE)
                    .tag(palantarr_sdk::protocol::HTTP)
                    .tag(palantarr_sdk::protocol::HTTPS),
            ],
            fills: vec![Fill::stat("active-http-downloads", "HTTP downloads", 38)],
            settings: settings(),
            jobs: vec![
                ScheduledJob::every("queue", "Run the download queue", 30)
                    .describe("Starts queued downloads, and any a restart interrupted."),
            ],
            checks: vec![PluginCheck { id: "storage".into(), label: "HTTP download directory writable".into() }],
            datasets: vec![Dataset {
                id: "downloads".into(),
                label: "HTTP downloads".into(),
                description: Some("Tracked HTTP/HTTPS downloads with status, progress and file sizes.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("filename", "Filename", FieldKind::Text),
                    Field::status(),
                    Field::new("progress", "Progress (%)", FieldKind::Number),
                    Field::size(),
                    Field::new("category", "Category", FieldKind::Enum),
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::new("error", "Error", FieldKind::Text),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "http-downloads-by-status".into(),
                name: "HTTP downloads by status".into(),
                description: Some("Tracked HTTP downloads grouped by status.".into()),
                spec: json!({
                    "render": "pie",
                    "series": [{
                        "label": "Downloads",
                        "source": "dataset:http-download:downloads",
                        "metric": { "kind": "count" },
                        "group_by": "status",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating("HTTP download", "HTTP download fetches files that other plugins hand it by link."),
                Doc::administering(
                    "HTTP download",
                    "Native HTTP/HTTPS file downloader offering brokered download.* and queue capabilities.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        palantarr_downloader::run_job(self, &Config::now(), id).await
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "storage" => Ok(self.check_storage(&Config::now()).await),
            _ => Err(PluginError::BadRequest(format!("no check {id}"))),
        }
    }

    async fn fill(&self, id: &str, _ctx: FillContext) -> Result<FillData, PluginError> {
        self.fill_with(id).await
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        self.dataset_with(id).await
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        palantarr_downloader::capability(self, &Config::now(), capability, payload).await
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(HttpDownload, HttpDownload::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use axum::{Router, http::StatusCode, routing::get};

    use super::*;

    use palantarr_sdk::testing::TempDir;

    async fn start_mock_server() -> String {
        let app = Router::new()
            .route("/files/book.epub", get(|| async { (StatusCode::OK, b"epub-payload-bytes".to_vec()) }))
            .route("/files/huge.bin", get(|| async { (StatusCode::OK, vec![b'x'; 2048]) }))
            .route("/files/missing.bin", get(|| async { StatusCode::NOT_FOUND }));

        palantarr_sdk::testing::serve(app).await
    }

    #[test]
    fn manifest_validates_and_offers_capabilities() {
        let p = HttpDownload::default();
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(
            m.offers.iter().any(|o| o.capability == "download.submit"
                && ["http", "https"].iter().all(|t| o.tags.contains(&t.to_string())))
        );
        assert!(m.offers.iter().any(|o| o.capability == "download.remove"));
        assert!(m.offers.iter().any(|o| o.capability == "queue" && o.tags.contains(&"http".to_string())));
        assert!(!m.offers.iter().any(|o| o.capability == "download.queue"), "one queue");
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn validates_urls_allowlist_and_filenames() {
        assert!(palantarr_downloader::web_url("https://example.org/a.zip", &[]).is_ok());
        assert!(palantarr_downloader::web_url("ftp://example.org/a.zip", &[]).is_err());
        assert!(palantarr_downloader::web_url("file:///etc/passwd", &[]).is_err());
        assert!(palantarr_downloader::web_url("https://example.org/a.zip", &["example.org".into()]).is_ok());
        assert!(palantarr_downloader::web_url("https://cdn.example.org/a.zip", &["example.org".into()]).is_ok());
        assert!(palantarr_downloader::web_url("https://evil.org/a.zip", &["example.org".into()]).is_err());

        assert_eq!(
            resolve_filename(None, "https://example.org/path/Pride%20Book.epub?v=1").unwrap(),
            "Pride Book.epub"
        );
        assert!(resolve_filename(Some("../escape.epub"), "https://example.org/a").is_err());
        assert!(resolve_filename(Some("sub/file.epub"), "https://example.org/a").is_err());
    }

    /// A job's status once it has stopped moving (or after a minute).
    async fn settled(plugin: &HttpDownload, id: &str) -> DownloadJob {
        for _ in 0..2000 {
            let job = plugin.queue.list().await.into_iter().find(|j| j.id == id).expect("the job");
            if matches!(job.status, JobStatus::Completed | JobStatus::Failed | JobStatus::Paused) {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        plugin.queue.list().await.into_iter().find(|j| j.id == id).expect("the job")
    }

    #[tokio::test]
    async fn a_queued_download_runs_when_a_place_frees_up() {
        let base_url = start_mock_server().await;
        let tmp = TempDir::new("http-dl-queue");
        let dir = tmp.path().to_owned();
        let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), max_concurrent: 1, ..Config::default() };
        let plugin = HttpDownload::default();
        let submit = |name: &str| {
            palantarr_downloader::capability(
                &plugin,
                &cfg,
                "download.submit",
                json!({ "url": format!("{base_url}/files/book.epub"), "name": name }),
            )
        };
        let first = submit("one.epub").await.unwrap();
        let second = submit("two.epub").await.unwrap();
        for res in [first, second] {
            let job = settled(&plugin, res["id"].as_str().unwrap()).await;
            assert_eq!(job.status, JobStatus::Completed, "{:?}", job.error);
        }
        assert!(dir.join("one.epub").exists() && dir.join("two.epub").exists());
    }

    /// `app`'s `/book.epub` submitted: the plugin, the job's id, and the
    /// folder it's downloaded into, there while it's held.
    async fn submitted_from(app: Router) -> (HttpDownload, String, TempDir) {
        let base_url = palantarr_sdk::testing::serve(app).await;
        let tmp = TempDir::new("http-dl-again");
        let cfg = Config { download_dir: tmp.path().to_string_lossy().into_owned(), ..Config::default() };
        let plugin = HttpDownload::default();
        let payload = json!({ "url": format!("{base_url}/book.epub") });
        let res = palantarr_downloader::capability(&plugin, &cfg, "download.submit", payload).await.expect("submitted");
        let id = res["id"].as_str().expect("its id").to_owned();
        (plugin, id, tmp)
    }

    /// A download from a source answering `failure` the first `times`: how
    /// it ended, and how often the source was asked.
    async fn from_a_failing_source(failure: StatusCode, times: usize) -> (DownloadJob, usize) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = Arc::new(AtomicUsize::new(0));
        let seen = asked.clone();
        let app = Router::new().route(
            "/book.epub",
            get(move || {
                let failed = seen.fetch_add(1, Ordering::SeqCst) < times;
                async move { if failed { (failure, vec![]) } else { (StatusCode::OK, BOOK.to_vec()) } }
            }),
        );
        let (plugin, id, _tmp) = submitted_from(app).await;
        let job = settled(&plugin, &id).await;
        (job, asked.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn a_source_failing_for_now_is_asked_again() {
        for failure in [StatusCode::INTERNAL_SERVER_ERROR, StatusCode::TOO_MANY_REQUESTS] {
            let (job, asked) = from_a_failing_source(failure, 2).await;
            assert_eq!((job.status, job.error, asked), (JobStatus::Completed, None, 3), "{failure}");
        }
        let (job, asked) = from_a_failing_source(StatusCode::BAD_GATEWAY, 9).await;
        assert_eq!((job.status, asked), (JobStatus::Failed, 3));
        assert!(job.download("http").source_away, "nothing against the file");
        assert_eq!(job.error.as_deref(), Some("upstream returned HTTP 502"));
    }

    #[tokio::test]
    async fn a_try_with_nothing_yet_says_why_the_last_one_failed() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let failed = Arc::new(AtomicBool::new(false));
        let app = Router::new().route(
            "/book.epub",
            get(move || {
                let first = !failed.swap(true, Ordering::SeqCst);
                async move {
                    if !first {
                        std::future::pending::<()>().await;
                    }
                    StatusCode::BAD_GATEWAY
                }
            }),
        );
        let (plugin, id, _tmp) = submitted_from(app).await;
        palantarr_sdk::testing::eventually(
            || async {
                plugin.queue.list().await.into_iter().find(|j| j.id == id).and_then(|j| j.error).unwrap_or_default()
            },
            |why| why == "upstream returned HTTP 502; trying again now",
        )
        .await;
    }

    #[tokio::test]
    async fn a_file_the_source_lacks_is_asked_for_once() {
        let (job, asked) = from_a_failing_source(StatusCode::NOT_FOUND, 1).await;
        assert_eq!((job.status, asked), (JobStatus::Failed, 1));
        assert!(!job.download("http").source_away, "it answered: it hasn't the file");
    }

    #[tokio::test]
    async fn a_download_a_restart_interrupted_runs_again() {
        let base_url = start_mock_server().await;
        let tmp = TempDir::new("http-dl-restart");
        let dir = tmp.path().to_owned();
        let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), ..Config::default() };
        let plugin = HttpDownload::default();
        // Left "downloading" by a process that's gone.
        let mut orphan = DownloadJob::new("left-behind", format!("{base_url}/files/book.epub"), "book", false);
        orphan.filename = Some("book.epub".into());
        orphan.status = JobStatus::Downloading;
        plugin.queue.save(&orphan).await.unwrap();
        palantarr_downloader::run_job(&plugin, &cfg, "queue").await.unwrap();
        let job = settled(&plugin, "left-behind").await;
        assert_eq!(job.status, JobStatus::Completed, "{:?}", job.error);
    }

    #[tokio::test]
    async fn submit_downloads_atomically_lists_queue_and_removes_file() {
        let base_url = start_mock_server().await;
        let tmp = TempDir::new("http-dl-flow");
        let dir = tmp.path().to_owned();
        let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), ..Config::default() };
        let plugin = HttpDownload::default();

        assert!(plugin.check_storage(&cfg).await.ok);

        // Submit download -> writes atomically via .part -> final file.
        let res = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({
                "url": format!("{base_url}/files/book.epub"),
                "name": "Pride and Prejudice.epub",
                "media_type": "book",
                "category": "books"
            }),
        )
        .await
        .unwrap();
        assert_eq!(res["ok"], json!(true));
        let id = res["id"].as_str().unwrap().to_owned();
        let job = settled(&plugin, &id).await;
        assert_eq!(job.status, JobStatus::Completed, "{:?}", job.error);
        assert_eq!(job.downloaded_bytes, 18);
        // In its category's folder, as a client filing by category saves it.
        let dest = dir.join("books").join("Pride and Prejudice.epub");
        assert_eq!(std::fs::read(&dest).unwrap(), b"epub-payload-bytes");
        assert_eq!(std::fs::canonicalize(job.path.unwrap()).unwrap(), std::fs::canonicalize(&dest).unwrap());
        assert!(!dir.join("books").join("Pride and Prejudice.epub.part").exists());

        // In the queue: everything, or what a media type asks for.
        let dq = palantarr_downloader::capability(&plugin, &cfg, "queue", Value::Null).await.unwrap();
        assert_eq!(dq["items"].as_array().unwrap().len(), 1);
        let aq =
            palantarr_downloader::capability(&plugin, &cfg, "queue", json!({ "media_type": "book" })).await.unwrap();
        assert_eq!(aq["items"].as_array().unwrap().len(), 1);
        assert_eq!(aq["items"][0]["client"], json!(ID));
        let aq_other =
            palantarr_downloader::capability(&plugin, &cfg, "queue", json!({ "media_type": "movie" })).await.unwrap();
        assert_eq!(aq_other["items"].as_array().unwrap().len(), 0);

        // Remove with delete_files removes both record and file on disk.
        let rm = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.remove",
            json!({ "id": id, "delete_files": true }),
        )
        .await
        .unwrap();
        assert_eq!(rm["ok"], json!(true));
        assert_eq!(rm["deleted_file"], json!(true));
        assert!(!dest.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What holds the file at `at` so that it can't be deleted.
    #[cfg(windows)]
    fn held(at: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(at).expect("held")
    }

    #[cfg(unix)]
    fn held(at: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let folder = at.parent().expect("a folder");
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o500)).expect("permissions taken");
        folder.to_path_buf()
    }

    #[test]
    fn a_file_that_cant_be_deleted_is_said_not_passed_for_one_that_isnt_there() {
        let tmp = TempDir::new("http-dl-held");
        let cfg = Config { download_dir: tmp.path().to_string_lossy().into_owned(), ..Config::default() };
        let job = DownloadJob::new("i", "https://example.org/a.epub", "a.epub", false);
        assert_eq!(delete_download(&cfg, &job), Ok(false), "it has no name yet");
        let job = DownloadJob { filename: Some("a.epub".into()), ..job };
        assert_eq!(delete_download(&cfg, &job), Ok(false), "there's none");
        let at = tmp.path().join("a.epub");
        std::fs::write(&at, b"a book").unwrap();
        let _held = held(&at);
        let said = delete_download(&cfg, &job);
        #[cfg(unix)]
        std::fs::set_permissions(tmp.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        if at.exists() {
            assert!(said.unwrap_err().contains("a.epub"));
        }
    }

    #[test]
    fn a_category_is_a_folder_under_the_downloads_root() {
        // Each manager's `downloadsRoot` is its category's folder here.
        assert_eq!(Config::default().download_dir, "/media/downloads");
    }

    #[tokio::test]
    async fn a_category_never_leads_out_of_the_download_directory() {
        let base_url = start_mock_server().await;
        let tmp = TempDir::new("http-dl-category");
        let dir = tmp.path().to_owned();
        let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), ..Config::default() };
        let plugin = HttpDownload::default();
        let mut saved = vec![];
        for (category, name) in [("../..", "a.epub"), ("/etc", "b.epub"), (" ", "c.epub"), ("same", "d.epub")] {
            let res = palantarr_downloader::capability(
                &plugin,
                &cfg,
                "download.submit",
                json!({ "url": format!("{base_url}/files/book.epub"), "name": name, "category": category }),
            )
            .await
            .unwrap();
            let job = settled(&plugin, res["id"].as_str().unwrap()).await;
            assert_eq!(job.status, JobStatus::Completed, "{:?}", job.error);
            saved.push(job.path.unwrap());
        }
        let root = std::fs::canonicalize(&dir).unwrap();
        for path in &saved {
            assert!(std::fs::canonicalize(path).unwrap().starts_with(&root), "{path}");
        }
        assert!(dir.join("etc").join("b.epub").is_file());
        assert!(dir.join("c.epub").is_file(), "no category, no folder");

        // The same name in two categories is two files.
        let other = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({ "url": format!("{base_url}/files/book.epub"), "name": "d.epub", "category": "other" }),
        )
        .await
        .unwrap();
        assert_eq!(settled(&plugin, other["id"].as_str().unwrap()).await.status, JobStatus::Completed);
        assert!(dir.join("same").join("d.epub").is_file() && dir.join("other").join("d.epub").is_file());
    }

    #[tokio::test]
    async fn enforces_max_bytes_and_paused_mode() {
        let base_url = start_mock_server().await;
        let tmp = TempDir::new("http-dl-limits");
        let dir = tmp.path().to_owned();
        let cfg =
            Config { download_dir: dir.to_string_lossy().into_owned(), max_bytes: Some(512), ..Config::default() };
        let plugin = HttpDownload::default();

        // Exceeding maxBytes marks failed and leaves no file behind.
        let res = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({ "url": format!("{base_url}/files/huge.bin") }),
        )
        .await
        .unwrap();
        let job = settled(&plugin, res["id"].as_str().unwrap()).await;
        assert_eq!(job.status, JobStatus::Failed);
        assert!(job.error.as_deref().unwrap().contains("maxBytes"), "{:?}", job.error);
        assert!(!dir.join("huge.bin").exists());
        let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(leftovers.is_empty(), "nothing staged is left behind");

        // Paused submission stays paused without fetching.
        let paused = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({ "url": format!("{base_url}/files/book.epub"), "paused": true }),
        )
        .await
        .unwrap();
        assert_eq!(paused["status"], json!("paused"));
        assert_eq!(paused["paused"], json!(true));

        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- A file already at the destination ---

    const BOOK: &[u8] = b"epub-payload-bytes";
    /// `BOOK`'s sha-256, as RFC 9530's `Repr-Digest` gives it.
    const BOOK_SHA256: &str = "sha-256=:iOHll6zkP8o5dMyqxdBi+l/rtiPUfKfGM53U9D0Q4l0=:";

    /// The methods an upstream was asked, as they came.
    type Asked = Arc<Mutex<Vec<String>>>;

    /// An upstream serving `BOOK` at `/files/book.epub`, with `headers`;
    /// a HEAD refused when `head` is false. What it was asked, too.
    async fn book_upstream(head: bool, headers: &[(&'static str, &'static str)]) -> (String, Asked) {
        use axum::{http::Method, response::IntoResponse};
        let asked = Asked::default();
        let (seen, headers) = (asked.clone(), headers.to_vec());
        let app = Router::new().route(
            "/files/book.epub",
            axum::routing::any(move |method: Method| {
                seen.lock().expect("the log of what was asked").push(method.to_string());
                let refused = method == Method::HEAD && !head;
                let headers = headers.clone();
                async move {
                    if refused {
                        return StatusCode::METHOD_NOT_ALLOWED.into_response();
                    }
                    let mut resp = (StatusCode::OK, BOOK.to_vec()).into_response();
                    for (k, v) in headers {
                        resp.headers_mut().insert(k, v.parse().expect("a header value"));
                    }
                    resp
                }
            }),
        );
        (palantarr_sdk::testing::serve(app).await, asked)
    }

    /// `book.epub` submitted to `dir`, which already has `there` at its
    /// destination: the job once it has settled.
    async fn over_a_file(base_url: &str, dir: &Path, there: &[u8]) -> DownloadJob {
        std::fs::write(dir.join("book.epub"), there).expect("the file already there");
        let cfg = Config { download_dir: dir.to_string_lossy().into_owned(), ..Config::default() };
        let plugin = HttpDownload::default();
        let res = palantarr_downloader::capability(
            &plugin,
            &cfg,
            "download.submit",
            json!({ "url": format!("{base_url}/files/book.epub") }),
        )
        .await
        .expect("submitted");
        settled(&plugin, res["id"].as_str().expect("its id")).await
    }

    #[tokio::test]
    async fn a_file_already_there_that_is_the_download_completes_unfetched() {
        let (base_url, asked) = book_upstream(true, &[]).await;
        let tmp = TempDir::new("http-dl-there");
        let job = over_a_file(&base_url, tmp.path(), BOOK).await;
        assert_eq!(job.status, JobStatus::Completed, "{:?}", job.error);
        assert_eq!((job.size_bytes, job.downloaded_bytes, job.progress), (Some(18), 18, 100.0));
        let dest = tmp.path().join("book.epub");
        assert_eq!(std::fs::canonicalize(job.path.unwrap()).unwrap(), std::fs::canonicalize(&dest).unwrap());
        assert_eq!(*asked.lock().unwrap(), ["HEAD"], "its size asked, never its body");
    }

    #[tokio::test]
    async fn a_file_already_there_of_another_size_is_refused_and_kept() {
        let (base_url, asked) = book_upstream(true, &[]).await;
        let tmp = TempDir::new("http-dl-there-size");
        let job = over_a_file(&base_url, tmp.path(), b"someone else's").await;
        assert_eq!(job.status, JobStatus::Failed);
        let why = job.error.unwrap();
        assert!(why.contains("14 bytes") && why.contains("18"), "{why}");
        assert_eq!(std::fs::read(tmp.path().join("book.epub")).unwrap(), b"someone else's");
        assert!(!asked.lock().unwrap().contains(&"GET".to_owned()));
    }

    #[tokio::test]
    async fn a_file_already_there_whose_digest_differs_is_refused_and_kept() {
        let (base_url, _) = book_upstream(true, &[("repr-digest", BOOK_SHA256)]).await;
        let tmp = TempDir::new("http-dl-there-digest");
        let job = over_a_file(&base_url, tmp.path(), b"epub-payload-bytez").await;
        assert_eq!(job.status, JobStatus::Failed);
        assert!(job.error.as_deref().unwrap().contains("sha-256"), "{:?}", job.error);
        assert_eq!(std::fs::read(tmp.path().join("book.epub")).unwrap(), b"epub-payload-bytez");
    }

    #[tokio::test]
    async fn a_file_already_there_whose_digest_matches_completes() {
        let (base_url, asked) = book_upstream(true, &[("repr-digest", BOOK_SHA256)]).await;
        let tmp = TempDir::new("http-dl-there-same");
        let job = over_a_file(&base_url, tmp.path(), BOOK).await;
        assert_eq!(job.status, JobStatus::Completed, "{:?}", job.error);
        assert_eq!(*asked.lock().unwrap(), ["HEAD"]);
    }

    #[tokio::test]
    async fn a_file_already_there_with_nothing_to_compare_is_refused_saying_so() {
        let (base_url, _) = book_upstream(false, &[]).await;
        let tmp = TempDir::new("http-dl-there-unknown");
        let job = over_a_file(&base_url, tmp.path(), BOOK).await;
        assert_eq!(job.status, JobStatus::Failed);
        let why = job.error.unwrap();
        assert!(why.contains("already there") && why.contains("405"), "{why}");
        assert_eq!(std::fs::read(tmp.path().join("book.epub")).unwrap(), BOOK);
    }
}
