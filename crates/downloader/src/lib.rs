//! Shared parts of palantarr's own downloaders: the jobs a
//! [`Downloader`] keeps in its queue, made from a submission
//! ([`job`]), started ([`started`]) and run ([`pump`], [`run_job`]),
//! where they're saved ([`folder`]), the capabilities that reach them
//! ([`capability`]), the URLs it takes
//! ([`web_url`], [`web_client`], [`hosts`], [`public`]) and a count of
//! them ([`Tally`]). The proxy a tool that fetches by itself goes through
//! is the SDK's ([`palantarr_sdk::outbound::Egress`]).

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

/// What a downloader's plugin names throughout: its [`Downloader`] and
/// [`Tally`], the SDK's jobs and what a plugin declares and answers.
pub mod prelude {
    pub use async_trait::async_trait;
    pub use palantarr_sdk::{
        CheckOutcome, Dataset, DatasetRows, Doc, DownloadSubmitRequest, Field, FieldKind, Fill, FillContext, FillData,
        JobOutcome, Manifest, OfferedCapability, PluginCheck, PluginReport, ScheduledJob, Setting, SettingKind, Tone,
        downloads::{DownloadJob, JobQueue, JobStatus},
        runtime::{self, Plugin, PluginError},
        service,
    };
    pub use serde_json::{Value, json};

    pub use crate::{Downloader, Tally};
}

use async_trait::async_trait;
use chrono::Utc;
use palantarr_sdk::{
    DownloadSubmitRequest, JobOutcome,
    downloads::{DownloadJob, JobQueue, JobStatus},
    runtime::PluginError,
    service,
};
use serde_json::Value;
use url::Url;

/// A downloader of its own: it keeps its jobs in a [`JobQueue`] and runs
/// each itself.
#[async_trait]
pub trait Downloader: Clone + Send + Sync + 'static {
    /// Its settings, as one call uses them.
    type Config: Clone + Send + Sync + 'static;

    fn queue(&self) -> &JobQueue;

    /// How many of its jobs run at once.
    fn max_concurrent(c: &Self::Config) -> usize;

    /// Whether a job runs within the call that starts it ([`started`]), not
    /// in the background: a component's always do, having no background.
    fn in_call(_c: &Self::Config) -> bool {
        cfg!(target_arch = "wasm32")
    }

    /// Takes `job` as far as it goes here: natively to its end (completed
    /// or failed); in Wasm as far as the sandbox lets it.
    async fn download(&self, c: &Self::Config, job: &mut DownloadJob);

    /// `download.submit`.
    async fn submit(&self, c: &Self::Config, payload: Value) -> Result<Value, PluginError>;

    /// `download.remove`.
    async fn remove(&self, c: &Self::Config, payload: Value) -> Result<Value, PluginError>;
}

/// Starts `d`'s queued jobs, up to its `max_concurrent`, each in the
/// background (the SDK's job queue).
#[cfg(not(target_arch = "wasm32"))]
pub async fn pump<D: Downloader>(d: &D, c: &D::Config) {
    let (me, cfg) = (d.clone(), c.clone());
    let run: palantarr_sdk::downloads::Runner = std::sync::Arc::new(move |mut job| {
        let (me, cfg) = (me.clone(), cfg.clone());
        Box::pin(async move {
            me.download(&cfg, &mut job).await;
            job
        })
    });
    d.queue().pump(D::max_concurrent(c), run).await;
}

/// A declared job: `queue` runs the queue (after a restart too).
pub async fn run_job<D: Downloader>(d: &D, c: &D::Config, id: &str) -> Result<JobOutcome, PluginError> {
    match id {
        #[cfg(not(target_arch = "wasm32"))]
        "queue" => {
            pump(d, c).await;
            Ok(JobOutcome::ok("queue run"))
        }
        _ => {
            let _ = (d, c);
            Err(PluginError::Unsupported)
        }
    }
}

/// What `d` answers to `capability` with `payload`.
pub async fn capability<D: Downloader>(
    d: &D,
    c: &D::Config,
    capability: &str,
    payload: Value,
) -> Result<Value, PluginError> {
    match capability {
        service::DOWNLOAD_SUBMIT => d.submit(c, payload).await,
        service::DOWNLOAD_REMOVE => d.remove(c, payload).await,
        service::QUEUE => d.queue().queue(payload).await,
        _ => Err(PluginError::Unsupported),
    }
}

/// `job`, just saved, once it's started: natively it runs in the
/// background, up to `max_concurrent` at once, and is as it is now; in
/// the call ([`Downloader::in_call`], as in Wasm) it goes as far as
/// [`Downloader::download`] takes it, recorded and its end announced.
pub async fn started<D: Downloader>(d: &D, c: &D::Config, mut job: DownloadJob) -> Result<DownloadJob, PluginError> {
    #[cfg(not(target_arch = "wasm32"))]
    if !D::in_call(c) {
        pump(d, c).await;
        if let Some(now) = d.queue().list().await.into_iter().find(|j| j.id == job.id) {
            job = now;
        }
        return Ok(job);
    }
    if job.status == JobStatus::Queued {
        d.download(c, &mut job).await;
        d.queue().save(&job).await?;
        d.queue().ended(&job).await;
    }
    Ok(job)
}

static SEQ: AtomicU64 = AtomicU64::new(1);

/// A new job for `url`, as `req` submitted it: its id starts `prefix`, its
/// title is the name it was given (`untitled` without one), and its media
/// type, item and category are the ones given.
pub fn job(prefix: &str, url: String, req: &DownloadSubmitRequest, untitled: &str) -> DownloadJob {
    let given = |o: &Option<String>| o.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let id = format!("{prefix}-{}-{}", Utc::now().timestamp_millis(), SEQ.fetch_add(1, Ordering::Relaxed));
    let title = given(&req.name).unwrap_or_else(|| untitled.to_owned());
    let mut job = DownloadJob::new(id, url, title, req.paused);
    job.media_type = given(&req.media_type);
    job.item_id = given(&req.item_id);
    job.category = given(&req.category);
    job
}

/// The folder `job` is saved in: `download_dir`, in its category's folder
/// when it has one (the category as one safe name), as a client filing
/// downloads by category does. A manager hands its downloads off under its
/// folder's name, so they land in its `downloadsRoot`.
pub fn folder(download_dir: &str, job: &DownloadJob) -> PathBuf {
    let dir = palantarr_sdk::local_path(download_dir);
    match job.category.as_deref().map(palantarr_file_ops::sanitize_segment).filter(|c| !c.is_empty()) {
        Some(category) => dir.join(category),
        None => dir,
    }
}

/// An allowlist of hosts as a setting has it: separated by commas,
/// semicolons, spaces or lines, any case; an entry written as a URL is its
/// host (an admin's URL is also what opens a host to a hosted plugin).
pub fn hosts(raw: Option<&str>) -> Vec<String> {
    raw.map(|raw| {
        raw.split([',', ';', ' ', '\n'])
            .map(|h| h.trim().to_ascii_lowercase())
            .map(
                |h| {
                    if h.contains("://") {
                        Url::parse(&h).ok().and_then(|u| host_of(&u)).unwrap_or_default()
                    } else {
                        h
                    }
                },
            )
            .filter(|h| !h.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

/// The host `url` is fetched from, as WHATWG (and so the HTTP client)
/// reads it: lower case, an IPv6 address without its brackets.
fn host_of(url: &Url) -> Option<String> {
    let host = url.host_str()?.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then(|| host.to_owned())
}

/// `raw` as it's fetched (WHATWG's reading, written out again), if it's a
/// clean `http://` or `https://` URL whose host is in `allowed_hosts` or
/// under one of them (any host, with none).
pub fn web_url(raw: &str, allowed_hosts: &[String]) -> Result<String, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::BadRequest("download url is required".into()));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(PluginError::BadRequest("download url contains invalid characters".into()));
    }
    let url = Url::parse(trimmed).map_err(|e| PluginError::BadRequest(format!("download url is not a URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(PluginError::BadRequest("only http:// and https:// URLs are supported".into()));
    }
    let host = host_of(&url).ok_or_else(|| PluginError::BadRequest("download url is missing a host".into()))?;
    if !allowed_hosts.is_empty() {
        let allowed = allowed_hosts.iter().any(|pattern| {
            let p = pattern.trim().trim_start_matches('.').to_ascii_lowercase();
            !p.is_empty() && (host == p || host.ends_with(&format!(".{p}")))
        });
        if !allowed {
            return Err(PluginError::BadRequest(format!("host `{host}` is not in allowedHosts")));
        }
    }
    Ok(url.into())
}

/// `url` (as [`web_url`] gave it) if every address its host resolves to is
/// on the public internet ([`Reach::Public`](palantarr_sdk::outbound::Reach)):
/// for a tool that fetches by itself, past the SDK's vetted client.
#[cfg(not(target_arch = "wasm32"))]
pub async fn public(url: &str) -> Result<(), PluginError> {
    use palantarr_sdk::outbound::{Reach, resolve};
    let refused = |why: String| PluginError::BadRequest(format!("refusing to fetch {url}: {why}"));
    let parsed = Url::parse(url).map_err(|e| refused(e.to_string()))?;
    let host = host_of(&parsed).ok_or_else(|| refused("no host".into()))?;
    let port = parsed.port_or_known_default().ok_or_else(|| refused("no port".into()))?;
    resolve(&host, port, Reach::Public).await.map(drop).map_err(refused)
}

/// A client that fetches only from a URL [`web_url`] takes with
/// `allowed_hosts`: the first and every redirect.
pub fn web_client(allowed_hosts: &[String]) -> palantarr_sdk::http::Client {
    let hosts = allowed_hosts.to_vec();
    palantarr_sdk::http::Client::builder().only_where(move |url| web_url(url, &hosts).is_ok()).build()
}

/// A downloader's jobs counted: queued or downloading, failed, completed,
/// and all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub active: usize,
    pub failed: usize,
    pub completed: usize,
    pub total: usize,
}

impl Tally {
    pub fn of(jobs: &[DownloadJob]) -> Self {
        let count = |f: fn(&JobStatus) -> bool| jobs.iter().filter(|j| f(&j.status)).count();
        Self {
            active: count(|s| matches!(s, JobStatus::Queued | JobStatus::Downloading)),
            failed: count(|s| *s == JobStatus::Failed),
            completed: count(|s| *s == JobStatus::Completed),
            total: jobs.len(),
        }
    }

    /// `queue`'s jobs now.
    pub async fn now(queue: &JobQueue) -> Self {
        Self::of(&queue.list().await)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_clean_web_urls_on_an_allowed_host_pass() {
        assert_eq!(web_url(" https://example.org/a.zip ", &[]).unwrap(), "https://example.org/a.zip");
        assert!(web_url("HTTP://Example.org/a", &[]).is_ok());
        for wrong in ["", "ftp://example.org/a", "file:///etc/passwd", "--exec=calc", "https://a.org/a\nb", "https://"]
        {
            assert!(matches!(web_url(wrong, &[]), Err(PluginError::BadRequest(_))), "{wrong:?}");
        }
        let allowed = hosts(Some("Example.org; .media.test"));
        assert_eq!(allowed, ["example.org", ".media.test"]);
        for ok in ["https://cdn.example.org/a", "https://u:p@example.org:8443/a", "http://media.test/v"] {
            assert!(web_url(ok, &allowed).is_ok(), "{ok}");
        }
        assert!(web_url("https://evil.org/a", &allowed).is_err());
        assert!(web_url("https://notexample.org/a", &allowed).is_err());
        assert!(web_url("http://[::1]:8080/a", &["::1".into()]).is_ok());
    }

    #[test]
    fn a_url_is_judged_by_the_host_it_is_fetched_from() {
        let allowed = hosts(Some("example.org"));
        for sneaky in [
            r"https://evil.org\@example.org/a",
            r"https://evil.org\.example.org/a",
            "https://evil.org#@example.org/a",
            "https://evil.org?@example.org/a",
            "https://evil.org%2fexample.org/a",
        ] {
            assert!(web_url(sneaky, &allowed).is_err(), "{sneaky}");
        }
        // What's judged is what's fetched: the URL as WHATWG reads it.
        assert_eq!(web_url(r"https://evil.org\@example.org/a", &[]).unwrap(), "https://evil.org/@example.org/a");
        assert_eq!(web_url("HTTPS://Example.ORG:443/a", &allowed).unwrap(), "https://example.org/a");
    }

    #[test]
    fn an_allowed_host_written_as_a_url_is_its_host() {
        let allowed = hosts(Some("https://Files.Example:8443/x, http://u@[::1]:9/, books.example"));
        assert_eq!(allowed, ["files.example", "::1", "books.example"]);
    }

    #[tokio::test]
    async fn only_a_url_on_the_public_internet_is_public() {
        assert!(public("http://93.184.216.34/v").await.is_ok());
        for local in [
            "http://127.0.0.1/",
            "http://localhost:8080/",
            "http://10.0.0.5/v",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://100.100.100.200/",
            "http://2130706433/",
        ] {
            assert!(matches!(public(local).await, Err(PluginError::BadRequest(_))), "{local}");
        }
    }

    #[test]
    fn a_job_takes_what_its_submission_gave() {
        let req: DownloadSubmitRequest = serde_json::from_value(json!({
            "url": "https://example.org/a", "name": " A ", "media_type": "book", "category": " ", "paused": true
        }))
        .unwrap();
        let j = job("dl", "https://example.org/a".into(), &req, "a.bin");
        assert!(j.id.starts_with("dl-"));
        assert_eq!((j.title.as_str(), j.media_type.as_deref(), j.category), ("A", Some("book"), None));
        assert_eq!(j.status, JobStatus::Paused);
        let unnamed: DownloadSubmitRequest = serde_json::from_value(json!({ "url": "u" })).unwrap();
        let k = job("dl", "u".into(), &unnamed, "a.bin");
        assert_eq!(k.title, "a.bin");
        assert_ne!(j.id, k.id);
    }

    #[test]
    fn a_job_is_saved_in_its_categorys_folder() {
        let with = |category: Option<&str>| DownloadJob {
            category: category.map(str::to_owned),
            ..DownloadJob::new("i", "u", "t", false)
        };
        let root = palantarr_sdk::local_path("/media/downloads");
        assert_eq!(folder("/media/downloads", &with(Some("movies"))), root.join("movies"));
        assert_eq!(folder("/media/downloads", &with(None)), root);
        for out in ["..", "../..", "/", " . "] {
            assert_eq!(folder("/media/downloads", &with(Some(out))), root, "{out:?}");
        }
        assert_eq!(folder("/media/downloads", &with(Some("../etc"))), root.join("etc"));
    }

    #[test]
    fn a_tally_counts_queued_and_downloading_as_active() {
        let at = |status| DownloadJob { status, ..DownloadJob::new("i", "u", "t", false) };
        let jobs = [at(JobStatus::Queued), at(JobStatus::Downloading), at(JobStatus::Failed), at(JobStatus::Completed)];
        assert_eq!(Tally::of(&jobs), Tally { active: 2, failed: 1, completed: 1, total: 4 });
    }
}
