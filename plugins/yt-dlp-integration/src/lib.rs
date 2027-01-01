//! palantarr-plugin-yt-dlp-integration: reusable video/audio downloader powered
//! by `yt-dlp`, offering brokered `download.submit` (`tag: "media-page"`),
//! `download.remove` and `queue` capabilities.
//!
//! It runs yt-dlp two ways, with the same arguments: the templates it
//! declares ([`programs`]) filled with the same values. Natively, its own
//! image has yt-dlp, ffmpeg and deno, run as its own processes
//! (`native`); hosted, as a WebAssembly component, which runs no process,
//! through the server's launcher, where the server is the user's own
//! machine and an admin approved them (`launched`).

mod launched;
mod native;
mod ran;

use std::{collections::BTreeMap, time::Duration};

use palantarr_downloader::prelude::*;
use palantarr_sdk::{ArgPart, ArgTemplate, Program, ProgramSource, SlotKind};

pub use ran::Ran;
use ran::{aged, finish};

pub const ID: &str = "yt-dlp-integration";
const COLLECTION: &str = "downloads";
const DEFAULT_DOWNLOAD_DIR: &str = "/media/downloads";
const DEFAULT_YT_DLP_BIN: &str = "yt-dlp";
const DEFAULT_FORMAT: &str = "bestvideo+bestaudio/best";
const DEFAULT_MAX_CONCURRENT: usize = 2;
/// The formats a launched download may ask for (`-f`); natively, any.
const FORMATS: [&str; 3] = [DEFAULT_FORMAT, "best", "bestaudio/best"];

/// How long a search's probe, or the Doctor's check, may take: inside the
/// server's deadline for a plugin's answer.
const PROBE_DEADLINE: Duration = Duration::from_secs(10);
/// How long a hosted download may go unrecorded before the queue job takes
/// it for one whose start was lost, and launches it again.
const LOST_AFTER: chrono::TimeDelta = chrono::TimeDelta::minutes(2);
/// How long one run of the queue job, hosted, follows the downloads it
/// has: past the job's interval, so the next run follows on from it, and
/// inside its call's deadline.
const FOLLOW_FOR: Duration = Duration::from_secs(45);

/// Resolved runtime configuration for `yt-dlp-integration`.
#[derive(Clone, Debug)]
pub struct YtDlpConfig {
    pub download_dir: String,
    pub yt_dlp_bin: String,
    pub format: String,
    pub max_concurrent: usize,
    pub allowed_hosts: Vec<String>,
    /// Whether yt-dlp runs through the server's launcher, not here: hosted,
    /// as a component, always.
    pub launched: bool,
}

impl Default for YtDlpConfig {
    fn default() -> Self {
        Self {
            download_dir: DEFAULT_DOWNLOAD_DIR.into(),
            yt_dlp_bin: DEFAULT_YT_DLP_BIN.into(),
            format: DEFAULT_FORMAT.into(),
            max_concurrent: DEFAULT_MAX_CONCURRENT,
            allowed_hosts: vec![],
            launched: cfg!(target_arch = "wasm32"),
        }
    }
}

impl YtDlpConfig {
    pub fn now() -> Self {
        let s = runtime::settings();
        let download_dir = s.text("downloadDir").unwrap_or(DEFAULT_DOWNLOAD_DIR).to_owned();
        let yt_dlp_bin = s.text("ytDlpBin").unwrap_or(DEFAULT_YT_DLP_BIN).to_owned();
        let format = s.text("format").unwrap_or(DEFAULT_FORMAT).to_owned();
        let max_concurrent =
            s.number("maxConcurrent").map(|n| (n as usize).clamp(1, 16)).unwrap_or(DEFAULT_MAX_CONCURRENT);
        let allowed_hosts = palantarr_downloader::hosts(s.str("allowedHosts"));
        Self { download_dir, yt_dlp_bin, format, max_concurrent, allowed_hosts, ..Self::default() }
    }
}

/// yt-dlp video/audio downloader plugin.
#[derive(Clone)]
pub struct YtDlp {
    queue: JobQueue,
}

impl Default for YtDlp {
    fn default() -> Self {
        Self { queue: JobQueue::new(COLLECTION, palantarr_sdk::protocol::MEDIA_PAGE, "yt-dlp") }
    }
}

/// `raw`, if it's a web URL [`palantarr_downloader::web_url`] takes and
/// can't be read as one of `yt-dlp`'s options.
pub fn validate_download_url(raw: &str, allowed_hosts: &[String]) -> Result<String, PluginError> {
    if raw.trim().starts_with('-') {
        return Err(PluginError::BadRequest("url must not start with '-' (CLI option injection rejected)".into()));
    }
    palantarr_downloader::web_url(raw, allowed_hosts)
}

/// yt-dlp's arguments to download a URL to a file, every fetch through
/// the egress proxy (the launch's, or natively the plugin's own): `--print
/// after_move:filepath` says where it went (and `--no-simulate` keeps it
/// downloading while it prints), a progress line at a time. Launched, it
/// merges with the approved ffmpeg and runs YouTube's JavaScript with the
/// approved deno; natively, with those on its `PATH`.
fn download_template() -> ArgTemplate {
    ArgTemplate::new(
        "download",
        [
            ArgPart::proxy().after("--proxy="),
            ArgPart::literal("--no-playlist"),
            ArgPart::literal("--newline"),
            ArgPart::literal("--progress"),
            ArgPart::literal("-f"),
            ArgPart::slot("format", SlotKind::choice(&FORMATS)),
            ArgPart::literal("-o"),
            ArgPart::slot("output", SlotKind::Path { under: "downloadDir".into() }),
            ArgPart::literal("--no-simulate"),
            ArgPart::literal("--print"),
            ArgPart::literal("after_move:filepath"),
            ArgPart::program("ffmpeg").after("--ffmpeg-location="),
            ArgPart::program("deno").after("--js-runtimes=deno:"),
            ArgPart::literal("--"),
            ArgPart::slot("url", SlotKind::Url),
        ],
    )
}

/// yt-dlp's arguments to read what a URL is, through the egress proxy: a
/// video, or a playlist's first ten, each a line of JSON with what search
/// shows of it.
fn probe_template() -> ArgTemplate {
    let options = [
        "--flat-playlist",
        "--no-warnings",
        "--playlist-end",
        "10",
        "--print",
        "%(.{title,webpage_url,url,uploader,channel,description})j",
        "--",
    ];
    let args = [ArgPart::proxy().after("--proxy=")].into_iter().chain(options.map(ArgPart::literal));
    ArgTemplate::new("probe", args.chain([ArgPart::slot("url", SlotKind::Url)]))
}

/// The yt-dlp release its image has, and a launcher's server fetches.
const YT_DLP_RELEASE: &str = "2026.12.12";

/// yt-dlp's own single-file builds of [`YT_DLP_RELEASE`], for a launcher's
/// server to fetch where an admin approves yt-dlp without a path: each
/// platform's file, its SHA-256 and size as the release publishes them.
fn yt_dlp_downloads() -> Vec<ProgramSource> {
    [
        (
            "windows",
            "x86_64",
            "yt-dlp.exe",
            "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6",
            23_676_803,
        ),
        (
            "windows",
            "aarch64",
            "yt-dlp_arm64.exe",
            "3d672ebda85418e572033f6239c9f93f1c93b0db4f85460a84e62333e3e2a229",
            22_899_179,
        ),
        (
            "linux",
            "x86_64",
            "yt-dlp_linux",
            "57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a",
            41_443_808,
        ),
        (
            "linux",
            "aarch64",
            "yt-dlp_linux_aarch64",
            "13bfe554bc33a4c476a57f95484ddc3003a67d57381002ce2193005b84cbb81a",
            40_853_744,
        ),
        (
            "macos",
            "x86_64",
            "yt-dlp_macos",
            "1f5896e8d8f6a29c97ce1b9831923284cbe852d086a52b9d7286065e5bbed619",
            37_929_376,
        ),
        (
            "macos",
            "aarch64",
            "yt-dlp_macos",
            "1f5896e8d8f6a29c97ce1b9831923284cbe852d086a52b9d7286065e5bbed619",
            37_929_376,
        ),
    ]
    .map(|(os, arch, file, sha256, size)| {
        let url = format!("https://github.com/yt-dlp/yt-dlp/releases/download/{YT_DLP_RELEASE}/{file}");
        got(os, arch, url, sha256, size, None)
    })
    .into()
}

/// A download for `os` on `arch`: `url`, its SHA-256 and size as its
/// release publishes them, and the program's path in it where it's an
/// archive.
fn got(os: &str, arch: &str, url: String, sha256: &str, size: u64, member: Option<String>) -> ProgramSource {
    ProgramSource { os: os.into(), arch: arch.into(), url, sha256: sha256.into(), size: Some(size), member }
}

/// The ffmpeg builds a launcher's server fetches: BtbN's static builds,
/// which ffmpeg.org links for Linux and Windows, of the release branch the
/// image has; one kept as the month's, for two years. None for macOS.
const FFMPEG_BUILD: &str = "autobuild-2026-11-30-12-45";
const FFMPEG_NAME: &str = "ffmpeg-n8.1.3-1018-g945159fc5b";

/// ffmpeg's archives of [`FFMPEG_BUILD`], each platform's, the program in
/// its `bin`.
fn ffmpeg_downloads() -> Vec<ProgramSource> {
    [
        (
            "windows",
            "x86_64",
            "win64",
            "zip",
            "69f58130894c67902d03a475cc3faec8ed621118f803b32a954d430035762264",
            197_534_738,
        ),
        (
            "windows",
            "aarch64",
            "winarm64",
            "zip",
            "2c33782b84f6f6693a6a850a0905cfe570cc49016514c72c4c20b71ae52bfdd8",
            137_950_684,
        ),
        (
            "linux",
            "x86_64",
            "linux64",
            "tar.xz",
            "3bd3f0fbc19de29dc1ab395ca8539cd4f202d6a95be6a7ff7a8e2ddb966f92da",
            62_407_624,
        ),
        (
            "linux",
            "aarch64",
            "linuxarm64",
            "tar.xz",
            "ecc3b94e08441bbb1d1ed4e1d27c6000d8f8e7069a74661db639b8228fce6fdd",
            52_312_220,
        ),
    ]
    .map(|(os, arch, target, ext, sha256, size)| {
        let folder = format!("{FFMPEG_NAME}-{target}-gpl-8.1");
        let url = format!("https://github.com/BtbN/FFmpeg-Builds/releases/download/{FFMPEG_BUILD}/{folder}.{ext}");
        let exe = if os == "windows" { "ffmpeg.exe" } else { "ffmpeg" };
        got(os, arch, url, sha256, size, Some(format!("{folder}/bin/{exe}")))
    })
    .into()
}

/// The deno release its image has, and a launcher's server fetches.
const DENO_RELEASE: &str = "2.9.8";

/// deno's own archives of [`DENO_RELEASE`], each platform's, the program
/// alone in it.
fn deno_downloads() -> Vec<ProgramSource> {
    [
        (
            "windows",
            "x86_64",
            "x86_64-pc-windows-msvc",
            "cba84b26e0df5ae7f74fc66b86a95b866872a86292ebd84fa1e959927edd93bf",
            42_917_472,
        ),
        (
            "windows",
            "aarch64",
            "aarch64-pc-windows-msvc",
            "b413b92b735b50c198e8fe3b85af1aa50e29d5f72e229aab701d132286e14cef",
            41_163_152,
        ),
        (
            "linux",
            "x86_64",
            "x86_64-unknown-linux-gnu",
            "e890975bc2549807bbcc0b584ffafda72cc7c93349dd99c80483dd784f6c4609",
            41_963_064,
        ),
        (
            "linux",
            "aarch64",
            "aarch64-unknown-linux-gnu",
            "d49596c20b9788cf8f5d8ddf644103d4bde56ed239753f0bdb92ba9361d51905",
            40_120_596,
        ),
        (
            "macos",
            "x86_64",
            "x86_64-apple-darwin",
            "4b2f5edd2639b7470f034238b321d7002d8dfb4726d8558f52c17afac370eb2c",
            42_797_031,
        ),
        (
            "macos",
            "aarch64",
            "aarch64-apple-darwin",
            "9f0bf660393da2eaff044cdc7444cb08c73f235849b61d224d825a194ce7c98e",
            38_770_795,
        ),
    ]
    .map(|(os, arch, target, sha256, size)| {
        let url = format!("https://github.com/denoland/deno/releases/download/v{DENO_RELEASE}/deno-{target}.zip");
        let exe = if os == "windows" { "deno.exe" } else { "deno" };
        got(os, arch, url, sha256, size, Some(exe.into()))
    })
    .into()
}

/// The programs it runs: yt-dlp, and those yt-dlp runs.
pub fn programs() -> Vec<Program> {
    let yt_dlp = Program::new("yt-dlp", "Downloads videos and audio from their pages, and reads what a page holds")
        .runs(download_template())
        .runs(probe_template())
        .runs(ArgTemplate::new("version", [ArgPart::literal("--version")]));
    let ffmpeg = Program::new("ffmpeg", "Merges a download's separate video and audio: yt-dlp runs it");
    let deno = Program::new("deno", "Runs the JavaScript YouTube's pages need: yt-dlp runs it");
    vec![
        yt_dlp_downloads().into_iter().fold(yt_dlp, Program::got),
        ffmpeg_downloads().into_iter().fold(ffmpeg, Program::got),
        deno_downloads().into_iter().fold(deno, Program::got),
    ]
}

/// The values yt-dlp's download template is filled with for `job`, hosted
/// and natively: its format, where it's saved (the host's name for its
/// category's folder, [`palantarr_downloader::folder`]) and its URL.
pub fn download_values(cfg: &YtDlpConfig, job: &DownloadJob) -> BTreeMap<String, String> {
    let folder = palantarr_downloader::folder(&cfg.download_dir, job);
    let output = palantarr_sdk::host_path(&folder.join("%(title)s [%(id)s].%(ext)s"));
    BTreeMap::from([
        ("format".to_owned(), cfg.format.clone()),
        ("output".to_owned(), output),
        ("url".to_owned(), job.url.clone()),
    ])
}

/// `template` for `values`, run natively through `proxy`: no value an
/// option, and the programs yt-dlp runs found on its `PATH`.
fn native_args(template: &ArgTemplate, values: &BTreeMap<String, String>, proxy: &str) -> Result<Vec<String>, String> {
    template.render(values, |_, _| None, |_| None, Some(proxy))
}

/// yt-dlp's arguments to download `job` natively, every fetch through
/// `proxy`, with `--` separating options from the URL: its template with
/// [`download_values`], as a launch fills it.
pub fn build_yt_dlp_args(cfg: &YtDlpConfig, job: &DownloadJob, proxy: &str) -> Result<Vec<String>, String> {
    native_args(&download_template(), &download_values(cfg, job), proxy)
}

#[async_trait]
impl Downloader for YtDlp {
    type Config = YtDlpConfig;

    fn queue(&self) -> &JobQueue {
        &self.queue
    }

    fn max_concurrent(c: &YtDlpConfig) -> usize {
        c.max_concurrent
    }

    fn in_call(c: &YtDlpConfig) -> bool {
        c.launched
    }

    async fn download(&self, cfg: &YtDlpConfig, job: &mut DownloadJob) {
        #[cfg(not(target_arch = "wasm32"))]
        if !cfg.launched {
            match native::download(cfg, job).await {
                Ok(ran) => finish(job, &ran),
                Err(e) => job.fail(e),
            }
            return;
        }
        launched::download(&self.queue, cfg, job).await;
    }

    async fn submit(&self, cfg: &YtDlpConfig, payload: Value) -> Result<Value, PluginError> {
        let req: DownloadSubmitRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid download.submit body: {e}")))?;
        let url = validate_download_url(&req.url, &cfg.allowed_hosts)?;

        let job = palantarr_downloader::job("ytdlp", url.clone(), &req, &url);
        self.queue.save(&job).await?;
        let job = palantarr_downloader::started(self, cfg, job).await?;

        Ok(json!({
            "ok": job.status != JobStatus::Failed,
            "protocol": palantarr_sdk::protocol::MEDIA_PAGE,
            "id": job.id,
            "source": job.url,
            "status": job.status.as_str(),
            "paused": job.status == JobStatus::Paused,
            "error": job.error,
        }))
    }

    async fn remove(&self, cfg: &YtDlpConfig, payload: Value) -> Result<Value, PluginError> {
        // Stopped before it's forgotten, so the queue job following it lets
        // it go rather than recording it again.
        if cfg.launched
            && let Some(id) = payload.get("id").and_then(Value::as_str)
        {
            launched::stop(id.trim()).await;
        }
        let (req, job) = self.queue.remove(payload).await?;
        Ok(json!({ "ok": true, "id": job.id, "delete_files": req.delete_files }))
    }
}

impl YtDlp {
    /// Whether yt-dlp runs: here, or hosted through the launcher.
    pub async fn check_binary_with(&self, cfg: &YtDlpConfig) -> CheckOutcome {
        let through = if cfg.launched { " through the server's launcher" } else { "" };
        #[cfg(not(target_arch = "wasm32"))]
        let ran = if cfg.launched { launched::version(PROBE_DEADLINE).await } else { native::version(cfg).await };
        #[cfg(target_arch = "wasm32")]
        let ran = launched::version(PROBE_DEADLINE).await;
        match ran {
            Ok(ran) if ran.ok => {
                let version = ran.printed().unwrap_or_default();
                let old = aged(&version, chrono::Utc::now().date_naive(), cfg.launched);
                let old = old.map(|o| format!(": {o}")).unwrap_or_default();
                CheckOutcome::ok(format!("yt-dlp {version} available{through}{old}"))
            }
            Ok(ran) => CheckOutcome::failed(ran.why("yt-dlp --version")),
            Err(why) => CheckOutcome::failed(why),
        }
    }

    /// Follows the hosted downloads (the queue job, hosted) for
    /// [`FOLLOW_FOR`] at most ([`launched::follow`]): each running one's
    /// progress as its launch writes it, one whose start was lost launched
    /// again; each that ends recorded and announced.
    pub async fn follow_hosted(&self, cfg: &YtDlpConfig) -> JobOutcome {
        let mut jobs = Vec::new();
        for job in self.queue.list().await.into_iter().filter(|j| j.status == JobStatus::Downloading) {
            let lost = chrono::Utc::now() - job.updated_at > LOST_AFTER;
            if lost || launched::launched(&job.id).await {
                jobs.push(job);
            }
        }
        let followed = jobs.len();
        launched::follow(&self.queue, cfg, jobs, FOLLOW_FOR).await;
        JobOutcome::ok(format!("{followed} hosted downloads followed"))
    }

    pub async fn fill_stat_with(&self) -> FillData {
        let Tally { active, failed, total, .. } = Tally::now(&self.queue).await;
        let (caption, tone) = if failed > 0 {
            (Some(format!("{failed} failed · {total} total")), Some(Tone::Warn))
        } else if active > 0 {
            (Some(format!("{active} active")), Some(Tone::Ok))
        } else {
            (Some(format!("{total} total")), None)
        };
        FillData::Stat { value: active.to_string(), caption, tone, link: None }
    }

    pub async fn dataset_downloads_with(&self) -> DatasetRows {
        let rows = self
            .queue
            .list()
            .await
            .into_iter()
            .map(|j| {
                BTreeMap::from([
                    ("id".into(), json!(j.id)),
                    ("title".into(), json!(j.title)),
                    ("url".into(), json!(j.url)),
                    ("status".into(), json!(j.status.as_str())),
                    ("progress".into(), json!(j.progress)),
                    ("media_type".into(), json!(j.media_type.unwrap_or_else(|| "video".into()))),
                    ("created_at".into(), json!(j.created_at.to_rfc3339())),
                ])
            })
            .collect();
        DatasetRows { rows }
    }
}

#[async_trait]
impl Plugin for YtDlp {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_volume: true,
            uses: vec![palantarr_sdk::uses::Use::Downloader],
            id: ID.into(),
            name: "yt-dlp".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![
                OfferedCapability::new(service::DOWNLOAD_SUBMIT).tag(palantarr_sdk::protocol::MEDIA_PAGE),
                OfferedCapability::new(service::DOWNLOAD_REMOVE).tag(palantarr_sdk::protocol::MEDIA_PAGE),
                OfferedCapability::new(service::QUEUE).tag(palantarr_sdk::protocol::MEDIA_PAGE),
                OfferedCapability::new(service::SEARCH).media_type("video"),
            ],
            fills: vec![Fill::stat("active-ytdlp-downloads", "yt-dlp downloads", 37)],
            settings: vec![
                Setting::new("downloadDir", "Download directory", SettingKind::Directory)
                    .default_value(DEFAULT_DOWNLOAD_DIR)
                    .describe(
                        "Destination directory on the shared media volume, each download in its category's folder",
                    ),
                Setting::new("ytDlpBin", "yt-dlp binary", SettingKind::Text)
                    .default_value(DEFAULT_YT_DLP_BIN)
                    .describe("Executable name or absolute path of yt-dlp"),
                Setting::new("format", "Format selector", SettingKind::Text)
                    .default_value(DEFAULT_FORMAT)
                    .describe("Format string passed to yt-dlp -f"),
                Setting::new("maxConcurrent", "Max concurrent downloads", SettingKind::Number)
                    .default_value(DEFAULT_MAX_CONCURRENT as i64)
                    .describe("Maximum active yt-dlp downloads at once (1–16)"),
                Setting::new("allowedHosts", "Allowed hosts", SettingKind::Text)
                    .example("youtube.com,youtu.be")
                    .describe(
                        "Optional comma-separated hostname allowlist (blank allows any HTTP/HTTPS host to download from; search reads only URLs on these hosts)",
                    ),
            ],
            programs: programs(),
            jobs: vec![
                ScheduledJob::every("queue", "Run the download queue", 30)
                    .describe("Starts queued downloads, and any a restart interrupted."),
            ],
            checks: vec![PluginCheck { id: "binary".into(), label: "yt-dlp binary available".into() }],
            datasets: vec![Dataset {
                id: "downloads".into(),
                label: "yt-dlp downloads".into(),
                description: Some("Tracked video and audio download jobs handled by yt-dlp.".into()),
                fields: vec![
                    Field::new("id", "Job ID", FieldKind::Text),
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("url", "URL", FieldKind::Text),
                    Field::status(),
                    Field::new("progress", "Progress %", FieldKind::Number),
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::new("created_at", "Created at", FieldKind::Date),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "yt-dlp-downloads-by-status".into(),
                name: "yt-dlp downloads by status".into(),
                description: Some("Counts of yt-dlp download jobs grouped by lifecycle status.".into()),
                spec: json!({
                    "render": "pie",
                    "series": [{
                        "label": "Downloads",
                        "source": "dataset:yt-dlp-integration:downloads",
                        "metric": { "kind": "count" },
                        "group_by": "status",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating(
                    "yt-dlp",
                    "yt-dlp downloads videos and audio for other plugins, such as a video request from YouTube.",
                ),
                Doc::administering(
                    "yt-dlp",
                    "Configure yt-dlp binary path, format selection, host allowlist, and shared download directory.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn search(&self, query: palantarr_sdk::SearchQuery) -> Result<Vec<palantarr_sdk::SearchResult>, PluginError> {
        search_with(&YtDlpConfig::now(), &query).await
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        let cfg = YtDlpConfig::now();
        if cfg.launched && id == "queue" {
            return Ok(self.follow_hosted(&cfg).await);
        }
        palantarr_downloader::run_job(self, &cfg, id).await
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "binary" => Ok(self.check_binary_with(&YtDlpConfig::now()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn fill(&self, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        match id {
            "active-ytdlp-downloads" => Ok(self.fill_stat_with().await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        match id {
            "downloads" => Ok(self.dataset_downloads_with().await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        palantarr_downloader::capability(self, &YtDlpConfig::now(), capability, payload).await
    }

    palantarr_sdk::guides!();
}

/// What a URL typed into search is, as yt-dlp reads it: only a URL on a
/// host `allowedHosts` names (with none, search probes nothing, since
/// yt-dlp fetches past the SDK's vetted client), and only one on the public
/// internet.
pub async fn search_with(
    cfg: &YtDlpConfig,
    query: &palantarr_sdk::SearchQuery,
) -> Result<Vec<palantarr_sdk::SearchResult>, PluginError> {
    let is_link = |q: &&str| palantarr_sdk::outbound::http_scheme(q).is_some();
    let Some(raw) = query.typed_for("video").filter(is_link) else {
        return Ok(vec![]);
    };
    if cfg.allowed_hosts.is_empty() {
        return Ok(vec![]);
    }
    let Ok(url) = validate_download_url(raw, &cfg.allowed_hosts) else {
        return Ok(vec![]);
    };
    #[cfg(not(target_arch = "wasm32"))]
    let ran = if cfg.launched {
        launched::probe(&url, PROBE_DEADLINE).await
    } else {
        native::probe(cfg, &url, PROBE_DEADLINE).await
    };
    #[cfg(target_arch = "wasm32")]
    let ran = launched::probe(&url, PROBE_DEADLINE).await;
    let found = ran.and_then(|ran| match ran.ok {
        true => Ok(parse_probe_lines(&ran.out, &url)),
        false => Err(PluginError::Upstream(ran.why("yt-dlp probe"))),
    });
    found.inspect_err(|e| palantarr_sdk::log::warn!(error = e; "search probe of a URL failed"))
}

/// What yt-dlp's probe printed, a line of JSON for each video, as search
/// results (see [`parse_probe_json`]): a line that isn't one is passed over.
pub fn parse_probe_lines(lines: &[String], fallback_url: &str) -> Vec<palantarr_sdk::SearchResult> {
    let entries: Vec<Value> =
        lines.iter().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(Value::is_object).collect();
    parse_probe_json(&json!({ "entries": entries }), fallback_url)
}

/// Parses `yt-dlp --flat-playlist --dump-single-json` output into requestable video search results.
pub fn parse_probe_json(val: &Value, fallback_url: &str) -> Vec<palantarr_sdk::SearchResult> {
    let entries: Vec<&Value> = match val.get("entries").and_then(Value::as_array) {
        Some(list) => list.iter().take(10).collect(),
        None => vec![val],
    };
    entries
        .into_iter()
        .filter_map(|e| {
            let link = e
                .get("webpage_url")
                .or_else(|| e.get("url"))
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                .unwrap_or(fallback_url)
                .to_owned();
            let title = e.get("title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?.to_owned();
            let channel = e.get("uploader").or_else(|| e.get("channel")).and_then(Value::as_str).map(str::to_owned);
            let mut fields = BTreeMap::new();
            if let Some(ch) = &channel {
                fields.insert("channel".into(), json!(ch));
            }
            let item = palantarr_sdk::Item {
                id: link.clone(),
                media_type: "video".into(),
                title,
                subtitle: channel,
                overview: e.get("description").and_then(Value::as_str).map(|s| s.chars().take(280).collect()),
                link: Some(link),
                available: false,
                fields,
                ..Default::default()
            };
            Some(palantarr_sdk::SearchResult { item, in_library: false })
        })
        .collect()
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(YtDlp, YtDlp::default());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid() {
        let p = YtDlp::default();
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.offers.len(), 4);
        assert!(m.offers.iter().all(
            |o| o.capability == service::SEARCH || o.tags.iter().any(|t| t == palantarr_sdk::protocol::MEDIA_PAGE)
        ));
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn validates_urls_and_blocks_cli_option_injection() {
        assert!(validate_download_url("https://www.youtube.com/watch?v=aqz-KE-bpKQ", &[]).is_ok());
        assert!(validate_download_url("--exec=calc", &[]).is_err());
        assert!(validate_download_url("-o /tmp/evil", &[]).is_err());
        assert!(validate_download_url("file:///etc/passwd", &[]).is_err());
        assert!(validate_download_url("https://example.com/a\nb", &[]).is_err());
        assert!(validate_download_url("https://www.youtube.com/watch?v=1", &["youtube.com".into()]).is_ok());
        assert!(validate_download_url("https://evil.example/video", &["youtube.com".into()]).is_err());
    }

    #[test]
    fn args_always_include_double_dash_before_url() {
        let cfg = YtDlpConfig::default();
        let job = DownloadJob::new("i", "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "t", false);
        let args = build_yt_dlp_args(&cfg, &job, "http://127.0.0.1:9").unwrap();
        assert_eq!(args[0], "--proxy=http://127.0.0.1:9", "every fetch through the egress proxy");
        let len = args.len();
        assert_eq!(args[len - 2], "--");
        assert_eq!(args[len - 1], "https://www.youtube.com/watch?v=aqz-KE-bpKQ");
    }

    #[tokio::test]
    async fn a_folder_that_cant_be_made_is_why_it_didnt_run() {
        let dir = palantarr_sdk::testing::TempDir::new("yt-dlp-folder");
        let taken = dir.path().join("a-file");
        std::fs::write(&taken, b"x").unwrap();
        let cfg = YtDlpConfig { download_dir: taken.to_string_lossy().into_owned(), ..Default::default() };
        let job = DownloadJob::new("i", "https://v.example/1", "t", false);
        let Err(why) = native::download(&cfg, &job).await else { panic!("it ran") };
        assert!(why.contains("couldn't create") && why.contains("a-file"), "{why}");
    }

    #[test]
    fn natively_it_runs_yt_dlp_as_it_always_has() {
        let cfg = YtDlpConfig { format: "best[height<=720]".into(), ..Default::default() };
        let job = DownloadJob::new("i", "https://v.example/1", "t", false);
        let args = build_yt_dlp_args(&cfg, &job, "http://127.0.0.1:9").unwrap();
        let out = palantarr_downloader::folder(&cfg.download_dir, &job).join("%(title)s [%(id)s].%(ext)s");
        let want =
            ["--proxy=http://127.0.0.1:9", "--no-playlist", "--newline", "--progress", "-f", "best[height<=720]", "-o"]
                .map(str::to_owned)
                .into_iter()
                .chain([out.to_string_lossy().into_owned()])
                .chain(
                    ["--no-simulate", "--print", "after_move:filepath", "--", "https://v.example/1"].map(str::to_owned),
                );
        assert_eq!(args, want.collect::<Vec<_>>(), "any format, and ffmpeg and deno found on its PATH");
        let flag = DownloadJob::new("i", "https://v.example/1", "t", false);
        let bad = YtDlpConfig { format: "--exec=calc".into(), ..Default::default() };
        assert!(build_yt_dlp_args(&bad, &flag, "http://127.0.0.1:9").is_err(), "no value is ever an option");
    }

    #[test]
    fn it_declares_yt_dlp_and_the_programs_yt_dlp_runs() {
        let m = YtDlp::default().manifest();
        let names: Vec<&str> = m.programs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["yt-dlp", "ffmpeg", "deno"]);
        let yt = m.program("yt-dlp").unwrap();
        let ids: Vec<&str> = yt.runs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["download", "probe", "version"]);
        // Launched: only a listed format, a path under the download folder
        // (the server's check), a URL, and the approved ffmpeg and deno.
        let values = [("format", "best"), ("output", "/dl/a.mkv"), ("url", "https://v.example/1")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into();
        let proxy = Some("http://127.0.0.1:9");
        let launched =
            yt.template("download").unwrap().render(&values, |k, v| k.refuses(v), |p| Some(format!("/opt/{p}")), proxy);
        let launched = launched.unwrap();
        assert_eq!(launched[0], "--proxy=http://127.0.0.1:9", "through the launch's proxy");
        assert!(launched.contains(&"--ffmpeg-location=/opt/ffmpeg".to_owned()), "{launched:?}");
        assert!(launched.contains(&"--js-runtimes=deno:/opt/deno".to_owned()), "{launched:?}");
        let custom = [("format", "best[height<=720]"), ("output", "/dl/a"), ("url", "https://v.example/1")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into();
        assert!(yt.template("download").unwrap().render(&custom, |k, v| k.refuses(v), |_| None, proxy).is_err());
    }

    #[test]
    fn a_launcher_fetches_the_yt_dlp_release_the_image_has() {
        let dockerfile = include_str!("../Dockerfile");
        assert!(dockerfile.contains(&format!("ARG YT_DLP_VERSION={YT_DLP_RELEASE}\n")), "one release");
        let yt_dlp = programs().into_iter().next().unwrap();
        for (os, arch) in [("windows", "x86_64"), ("linux", "x86_64"), ("linux", "aarch64"), ("macos", "aarch64")] {
            let got = yt_dlp.source_for(os, arch).unwrap_or_else(|| panic!("{os}/{arch}"));
            assert!(got.url.contains(&format!("/download/{YT_DLP_RELEASE}/")) && got.size.is_some(), "{got:?}");
        }
        assert!(YtDlp::default().manifest().problems().is_empty());
    }

    #[test]
    fn a_launcher_fetches_ffmpeg_and_deno_from_their_published_archives() {
        let dockerfile = include_str!("../Dockerfile");
        assert!(dockerfile.contains(&format!("ARG DENO_VERSION={DENO_RELEASE}\n")), "one deno release");
        let all = programs();
        let program = |name: &str| all.iter().find(|p| p.name == name).unwrap();
        for (os, arch) in [("windows", "x86_64"), ("windows", "aarch64"), ("linux", "x86_64"), ("linux", "aarch64")] {
            let ffmpeg = program("ffmpeg").source_for(os, arch).unwrap_or_else(|| panic!("ffmpeg {os}/{arch}"));
            let member = ffmpeg.member.as_deref().unwrap_or_default();
            assert!(
                ffmpeg.archive().is_some() && member.ends_with("/bin/ffmpeg.exe") == (os == "windows"),
                "{ffmpeg:?}"
            );
            assert!(ffmpeg.url.contains(FFMPEG_BUILD) && ffmpeg.size.is_some(), "{ffmpeg:?}");
        }
        for (os, arch) in [("windows", "x86_64"), ("linux", "x86_64"), ("linux", "aarch64"), ("macos", "aarch64")] {
            let deno = program("deno").source_for(os, arch).unwrap_or_else(|| panic!("deno {os}/{arch}"));
            let exe = if os == "windows" { "deno.exe" } else { "deno" };
            assert_eq!(deno.member.as_deref(), Some(exe), "{deno:?}");
            assert!(deno.url.contains(&format!("/download/v{DENO_RELEASE}/")) && deno.size.is_some(), "{deno:?}");
        }
        let linux_deno = program("deno").source_for("linux", "x86_64").unwrap();
        assert!(dockerfile.contains(&format!("ARG DENO_SHA256={}\n", linux_deno.sha256)), "the image's deno");
    }

    #[test]
    fn a_probe_prints_a_line_of_json_for_each_video() {
        let lines = [
            r#"{"title": "Ep 1", "url": "https://example.com/1", "channel": "Studio", "description": null}"#,
            "not json",
            r#"["a list"]"#,
            r#"{"title": "Ep 2", "webpage_url": "https://example.com/2"}"#,
        ]
        .map(str::to_owned);
        let found = parse_probe_lines(&lines, "https://example.com/list");
        let ids: Vec<&str> = found.iter().map(|r| r.item.id.as_str()).collect();
        assert_eq!(ids, ["https://example.com/1", "https://example.com/2"]);
        assert_eq!(found[0].item.subtitle.as_deref(), Some("Studio"));
        let t = probe_template();
        assert!(t.args.contains(&ArgPart::literal("%(.{title,webpage_url,url,uploader,channel,description})j")));
    }

    #[test]
    fn a_download_is_saved_in_its_categorys_folder() {
        let cfg = YtDlpConfig::default();
        assert_eq!(cfg.download_dir, "/media/downloads");
        let job = DownloadJob { category: Some("movies".into()), ..DownloadJob::new("i", "u", "t", false) };
        let args = build_yt_dlp_args(&cfg, &job, "http://127.0.0.1:9").unwrap();
        let out = &args[args.iter().position(|a| a == "-o").unwrap() + 1];
        let folder = palantarr_sdk::local_path("/media/downloads").join("movies");
        assert_eq!(std::path::Path::new(out).parent(), Some(folder.as_path()), "{out}");
    }

    #[test]
    fn parse_probe_json_handles_single_video_and_playlists() {
        let single = json!({
            "title": "Sample Clip",
            "uploader": "Open Studio",
            "webpage_url": "https://video.blender.org/w/123"
        });
        let r = parse_probe_json(&single, "https://fallback.example/v");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].item.title, "Sample Clip");
        assert_eq!(r[0].item.id, "https://video.blender.org/w/123");
        assert!(!r[0].in_library);

        let playlist = json!({
            "entries": [
                { "title": "Ep 1", "url": "https://example.com/1" },
                { "title": "Ep 2", "url": "https://example.com/2" }
            ]
        });
        let p = parse_probe_json(&playlist, "https://example.com/list");
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].item.id, "https://example.com/2");
    }

    /// A config whose yt-dlp isn't there: a probe would fail as one.
    fn without_binary(allowed_hosts: &[&str]) -> YtDlpConfig {
        YtDlpConfig {
            yt_dlp_bin: "palantarr-no-such-yt-dlp-binary".into(),
            allowed_hosts: allowed_hosts.iter().map(|h| (*h).to_owned()).collect(),
            ..Default::default()
        }
    }

    fn video(q: &str) -> palantarr_sdk::SearchQuery {
        palantarr_sdk::SearchQuery { q: q.into(), media_type: Some("video".into()) }
    }

    #[tokio::test]
    async fn probe_url_reports_missing_binary() {
        let err =
            search_with(&without_binary(&["93.184.216.34"]), &video("https://93.184.216.34/v")).await.unwrap_err();
        assert!(err.to_string().contains("yt-dlp probe failed"), "{err}");
    }

    #[tokio::test]
    async fn a_urls_scheme_typed_in_any_case_is_probed() {
        let cfg = without_binary(&["93.184.216.34"]);
        let err = search_with(&cfg, &video("HTTPS://93.184.216.34/v")).await.unwrap_err();
        assert!(err.to_string().contains("yt-dlp probe failed"), "{err}");
    }

    #[tokio::test]
    async fn search_probes_nothing_without_an_allowlist() {
        let found = search_with(&without_binary(&[]), &video("https://93.184.216.34/v")).await.unwrap();
        assert!(found.is_empty());
    }

    #[tokio::test]
    async fn search_probes_nothing_off_the_allowlist() {
        let found = search_with(&without_binary(&["video.example"]), &video("https://93.184.216.34/v")).await.unwrap();
        assert!(found.is_empty());
    }

    #[tokio::test]
    async fn search_never_probes_this_machine_or_a_private_network() {
        let cfg = without_binary(&["127.0.0.1", "localhost", "10.0.0.5", "169.254.169.254", "::1", "192.168.1.1"]);
        for url in [
            "http://127.0.0.1:8080/v",
            "http://localhost/v",
            "http://10.0.0.5/v",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/v",
            "http://192.168.1.1/v",
        ] {
            let got = search_with(&cfg, &video(url)).await;
            assert!(matches!(got, Err(PluginError::BadRequest(_))), "{url}: {got:?}");
        }
    }
}
