//! SABnzbd Usenet download client integration plugin.
//!
//! Provides:
//! - Home stat widget (`speed`) showing active queue count and download speed.
//! - Doctor check (`upstream`) verifying SABnzbd version and API key.
//! - Dataset `queue` and canned report `sabnzbd-queue-by-category`.
//! - Brokered capabilities tagged `"nzb"`: `download.submit`, `queue`,
//!   `download.remove`, `queue`, and `history`.
//! - Scheduled job `download-health` (every 60s) emitting deduplicated
//!   `download.completed`, `download.failed`, and `download.stalled` events.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use palantarr_sdk::integration::{Brokered, Configured, Datasets, Integration, Jobs, Views};
use palantarr_sdk::{
    CheckOutcome, Dataset, DatasetRows, Doc, Download, DownloadQueue, DownloadSubmitRequest, EmitEvent, Field,
    FieldKind, Fill, FillContext, FillData, HistoryEntry, HistoryRequest, JobOutcome, Manifest, OfferedCapability,
    PluginCheck, PluginReport, QueueRequest, ScheduledJob, Setting, SettingKind, Tone,
    downloads::{DownloadWatch, HEALTH_JOB, Seen, stalled_minutes, stalled_setting},
    http,
    runtime::{self, PluginError},
};
use serde::Deserialize;
use serde_json::{Value, json};

const ID: &str = "sabnzbd-integration";
/// SABnzbd integration plugin.
#[derive(Clone, Default)]
pub struct Sabnzbd {
    http: http::Client,
    watch: DownloadWatch,
}

/// Resolved runtime configuration for SABnzbd.
#[derive(Clone, Debug)]
pub struct Config {
    pub url: String,
    pub api_key: String,
    pub public_url: Option<String>,
    pub stalled_minutes: i64,
}

impl Config {
    pub fn now() -> Result<Self, PluginError> {
        let s = runtime::settings();
        let url = s.url("url").map(str::to_owned).ok_or_else(|| PluginError::Upstream("url isn't set".into()))?;
        let api_key = s
            .str("apiKey")
            .map(|k| k.trim().to_owned())
            .filter(|k| !k.is_empty())
            .ok_or_else(|| PluginError::Upstream("apiKey isn't set".into()))?;
        let public_url = s.url("publicUrl").map(str::to_owned);
        let stalled_minutes = stalled_minutes(&s);
        Ok(Self { url, api_key, public_url, stalled_minutes })
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "SABnzbd URL", SettingKind::Url)
            .example("http://sabnzbd:8080")
            .required()
            .describe("Internal URL of your SABnzbd instance, e.g. http://sabnzbd:8080"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("SABnzbd API key (Config -> General -> Security)"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://sabnzbd.example")
            .describe("Browser-accessible SABnzbd URL for linking from the Home widget"),
        stalled_setting("A download that hasn't moved for this many minutes is stalled: Notifications can say so"),
    ]
}

#[derive(Debug, Deserialize)]
struct VersionResponse {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    status: Option<bool>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QueueResponse {
    #[serde(default)]
    queue: Option<QueuePayload>,
    #[serde(default)]
    status: Option<bool>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct QueuePayload {
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    kbpersec: Option<Value>,
    #[serde(default)]
    slots: Vec<QueueSlot>,
}

#[derive(Debug, Default, Deserialize)]
struct QueueSlot {
    #[serde(default)]
    nzo_id: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    percentage: Option<Value>,
    #[serde(default)]
    mb: Option<Value>,
    #[serde(default)]
    mbleft: Option<Value>,
    #[serde(default)]
    timeleft: Option<String>,
    #[serde(default)]
    cat: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HistoryResponse {
    #[serde(default)]
    history: Option<HistoryPayload>,
    #[serde(default)]
    status: Option<bool>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct HistoryPayload {
    #[serde(default)]
    slots: Vec<HistorySlot>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct HistorySlot {
    #[serde(default)]
    nzo_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    completed: Option<Value>,
    #[serde(default)]
    bytes: Option<Value>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    fail_message: Option<String>,
    /// Where its files went.
    #[serde(default)]
    storage: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ActionResponse {
    #[serde(default)]
    status: Option<bool>,
    #[serde(default)]
    nzo_ids: Vec<String>,
    #[serde(default)]
    error: Option<String>,
}

impl Sabnzbd {
    async fn api_get<T: serde::de::DeserializeOwned>(
        &self,
        cfg: &Config,
        params: &[(&str, String)],
    ) -> Result<T, PluginError> {
        let mut query = String::from("output=json");
        for (k, v) in params {
            query.push('&');
            query.push_str(k);
            query.push('=');
            query.push_str(&http::encode_component(v));
        }
        let url = format!("{}/api?{}", cfg.url, query);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("SABnzbd request failed: {e}")))?;
        let status = resp.status();
        let body = resp.text();
        if !(200..300).contains(&status) {
            return Err(PluginError::Upstream(format!("SABnzbd returned HTTP {status}: {}", truncate(&body, 200))));
        }
        serde_json::from_str(&body).map_err(|e| {
            PluginError::Upstream(format!("SABnzbd returned invalid JSON: {e} ({})", truncate(&body, 120)))
        })
    }

    async fn fetch_version(&self, cfg: &Config) -> Result<String, PluginError> {
        let resp: VersionResponse = self.api_get(cfg, &[("mode", "version".to_string())]).await?;
        if resp.status == Some(false) {
            return Err(PluginError::Upstream(resp.error.unwrap_or_else(|| "SABnzbd version check failed".into())));
        }
        Ok(resp.version.unwrap_or_else(|| "unknown".into()))
    }

    async fn fetch_queue(&self, cfg: &Config, limit: Option<usize>) -> Result<QueuePayload, PluginError> {
        let mut params = vec![("mode", "queue".to_string()), ("apikey", cfg.api_key.clone())];
        if let Some(lim) = limit {
            params.push(("limit", lim.to_string()));
        }
        let resp: QueueResponse = self.api_get(cfg, &params).await?;
        if resp.status == Some(false) {
            return Err(PluginError::Upstream(resp.error.unwrap_or_else(|| "SABnzbd rejected queue request".into())));
        }
        resp.queue.ok_or_else(|| {
            PluginError::Upstream(resp.error.unwrap_or_else(|| "SABnzbd queue response missing `queue` field".into()))
        })
    }

    async fn fetch_history(&self, cfg: &Config, limit: usize) -> Result<HistoryPayload, PluginError> {
        let params =
            vec![("mode", "history".to_string()), ("apikey", cfg.api_key.clone()), ("limit", limit.to_string())];
        let resp: HistoryResponse = self.api_get(cfg, &params).await?;
        if resp.status == Some(false) {
            return Err(PluginError::Upstream(resp.error.unwrap_or_else(|| "SABnzbd rejected history request".into())));
        }
        resp.history.ok_or_else(|| {
            PluginError::Upstream(
                resp.error.unwrap_or_else(|| "SABnzbd history response missing `history` field".into()),
            )
        })
    }

    async fn download_submit(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: DownloadSubmitRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid download.submit body: {e}")))?;
        let url = validate_submit_url(&req.url)?;

        let mut params = vec![("mode", "addurl".to_string()), ("apikey", cfg.api_key.clone()), ("name", url.clone())];
        if let Some(cat) = req.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("cat", cat.to_string()));
        }
        if let Some(name) = req.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("nzbname", name.to_string()));
        }
        let effective_priority = req.priority.or(if req.paused { Some(-2) } else { None });
        if let Some(prio) = effective_priority {
            params.push(("priority", prio.to_string()));
        }

        let resp: ActionResponse = self.api_get(cfg, &params).await?;
        if resp.status == Some(false) {
            return Err(PluginError::Upstream(resp.error.unwrap_or_else(|| "SABnzbd rejected NZB submission".into())));
        }
        let id = resp.nzo_ids.into_iter().next().unwrap_or_default();
        let mut out = json!({
            "ok": true,
            "protocol": "nzb",
            "id": id,
            "source": url,
            "paused": req.paused || effective_priority == Some(-2),
        });
        if let Some(cat) = req.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out["category"] = json!(cat);
        }
        Ok(out)
    }

    /// Its queue's downloads; one it reported stalled says so.
    async fn downloads(&self, cfg: &Config) -> Result<DownloadQueue, PluginError> {
        let queue = self.fetch_queue(cfg, None).await?;
        let stalled = self.watch.stalled().await;
        let items = queue
            .slots
            .iter()
            .map(|slot| match queued(slot, queue.paused) {
                d if stalled.contains(&d.id) => Download { status: "stalled".into(), ..d },
                d => d,
            })
            .collect();
        Ok(DownloadQueue { items })
    }

    async fn queue(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let asked = QueueRequest::from_payload(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid queue request: {e}")))?;
        let queue = self.downloads(cfg).await?.for_queue("sabnzbd", &asked);
        serde_json::to_value(queue).map_err(|e| PluginError::Upstream(e.to_string()))
    }

    async fn download_remove(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: palantarr_sdk::DownloadRemoveRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid download.remove body: {e}")))?;
        let id = validate_nzo_id(&req.id)?;
        let del_files = if req.delete_files { "1" } else { "0" };

        let q_params = vec![
            ("mode", "queue".to_string()),
            ("name", "delete".to_string()),
            ("value", id.clone()),
            ("del_files", del_files.to_string()),
            ("apikey", cfg.api_key.clone()),
        ];
        let q_resp: ActionResponse = self.api_get(cfg, &q_params).await?;
        if q_resp.status != Some(false) && !q_resp.nzo_ids.is_empty() {
            return Ok(json!({
                "ok": true,
                "id": id,
                "delete_files": req.delete_files,
                "source": "queue",
            }));
        }

        let h_params = vec![
            ("mode", "history".to_string()),
            ("name", "delete".to_string()),
            ("value", id.clone()),
            ("del_files", del_files.to_string()),
            ("apikey", cfg.api_key.clone()),
        ];
        let h_resp: ActionResponse = self.api_get(cfg, &h_params).await?;
        if h_resp.status != Some(false) && !h_resp.nzo_ids.is_empty() {
            return Ok(json!({
                "ok": true,
                "id": id,
                "delete_files": req.delete_files,
                "source": "history",
            }));
        }

        Err(PluginError::BadRequest(format!("SABnzbd item {id} not found in queue or history")))
    }

    async fn history(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        fn given(s: Option<&str>) -> Option<&str> {
            s.map(str::trim).filter(|s| !s.is_empty())
        }
        let asked = HistoryRequest::from_payload(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid history request: {e}")))?;
        let (offset, limit) = asked.page();
        let history = self.fetch_history(cfg, (offset + limit).clamp(50, 250)).await?;
        let entries = history.slots.iter().filter_map(|slot| {
            Some(HistoryEntry {
                id: slot.nzo_id.clone(),
                title: slot.name.clone(),
                media_type: None,
                event_type: map_history_event_type(&slot.status)?.into(),
                at: DateTime::<Utc>::from_timestamp(json_to_i64(slot.completed.as_ref()), 0).unwrap_or_else(Utc::now),
                quality: None,
                details: given(slot.fail_message.as_deref())
                    .map(str::to_owned)
                    .or_else(|| given(slot.category.as_deref()).map(|c| format!("Category: {c}"))),
                disagrees: vec![],
            })
        });
        Ok(json!(asked.answer(entries)))
    }

    /// Looks at its queue and history for the download events (`download-health`).
    pub async fn run_download_health_at(
        &self,
        cfg: &Config,
        now_unix: i64,
    ) -> Result<(JobOutcome, Vec<EmitEvent>), PluginError> {
        let queue = self.fetch_queue(cfg, None).await?;
        let history = self.fetch_history(cfg, 50).await?;
        let seen: Vec<Seen> = history
            .slots
            .iter()
            .map(finished)
            .chain(queue.slots.iter().map(|slot| queued(slot, queue.paused)))
            .filter(|d| !d.id.is_empty())
            .map(Seen::from)
            .collect();
        Ok(self.watch.tick(&seen, now_unix, cfg.stalled_minutes).await)
    }
}

#[async_trait]
impl Brokered for Sabnzbd {
    async fn capability(&self, cfg: &Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            "download.submit" => self.download_submit(cfg, payload).await,
            "download.remove" => self.download_remove(cfg, payload).await,
            "queue" => self.queue(cfg, payload).await,
            "history" => self.history(cfg, payload).await,
            _ => Err(PluginError::Unsupported),
        }
    }
}

#[async_trait]
impl Datasets for Sabnzbd {
    async fn dataset(&self, cfg: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "queue" {
            return Err(PluginError::Unsupported);
        }
        let queue = self.fetch_queue(cfg, None).await?;
        let rows = queue
            .slots
            .iter()
            .map(|slot| {
                let size_bytes = mb_to_bytes(json_to_f64(slot.mb.as_ref()));
                let remaining_bytes = mb_to_bytes(json_to_f64(slot.mbleft.as_ref()));
                let progress = parse_progress(slot.percentage.as_ref(), size_bytes, remaining_bytes);
                let eta_secs = slot.timeleft.as_deref().and_then(parse_timeleft_secs);
                let cat = slot
                    .cat
                    .as_deref()
                    .map(str::trim)
                    .filter(|c| !c.is_empty() && *c != "*")
                    .unwrap_or("(uncategorised)");
                BTreeMap::from([
                    ("nzo_id".into(), json!(slot.nzo_id)),
                    ("title".into(), json!(slot.filename)),
                    ("category".into(), json!(cat)),
                    ("status".into(), json!(normalize_queue_status(&slot.status, queue.paused))),
                    ("progress".into(), json!(progress)),
                    ("size_bytes".into(), json!(size_bytes)),
                    ("remaining_bytes".into(), json!(remaining_bytes)),
                    ("eta_secs".into(), json!(eta_secs)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Views for Sabnzbd {
    async fn fill(&self, cfg: &Config, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "speed" {
            return Err(PluginError::Unsupported);
        }
        let queue = self.fetch_queue(cfg, None).await?;
        let kb_per_sec = json_to_f64(queue.kbpersec.as_ref());
        let count = queue.slots.len();
        // A queue holding only paused jobs downloads nothing, as a paused queue doesn't.
        let all_paused = count > 0 && queue.slots.iter().all(|s| s.status.eq_ignore_ascii_case("Paused"));

        let (value, caption, tone) = if queue.paused || all_paused {
            ("Paused".to_string(), Some(format!("{count} queued")), Some(Tone::Warn))
        } else if count == 0 {
            ("Idle".to_string(), Some("0 queued".to_string()), None)
        } else {
            (format_speed_kbps(kb_per_sec), Some(format!("{count} active")), Some(Tone::Ok))
        };

        Ok(FillData::Stat { value, caption, tone, link: cfg.public_url.clone() })
    }
}

/// A queued download, as `queue` and the download events tell it.
fn queued(slot: &QueueSlot, queue_paused: bool) -> Download {
    let size_bytes = mb_to_bytes(json_to_f64(slot.mb.as_ref()));
    let remaining_bytes = mb_to_bytes(json_to_f64(slot.mbleft.as_ref()));
    Download {
        id: slot.nzo_id.clone(),
        title: slot.filename.clone(),
        status: normalize_queue_status(&slot.status, queue_paused).into(),
        progress: parse_progress(slot.percentage.as_ref(), size_bytes, remaining_bytes),
        protocol: Some("nzb".into()),
        external_ids: Download::shared_ids("nzb", &slot.nzo_id),
        category: slot.cat.clone().filter(|c| !c.is_empty()),
        size_bytes: Some(size_bytes),
        remaining_bytes: Some(remaining_bytes),
        eta_secs: slot.timeleft.as_deref().and_then(parse_timeleft_secs),
        ..Default::default()
    }
}

/// A download in its history: done, failed, or still being unpacked.
fn finished(slot: &HistorySlot) -> Download {
    let status = match slot.status.to_ascii_lowercase().as_str() {
        "completed" => "completed",
        "failed" => "failed",
        _ => "importing",
    };
    let error = (status == "failed").then(|| {
        slot.fail_message
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("SABnzbd download failed")
            .to_owned()
    });
    Download {
        id: slot.nzo_id.clone(),
        title: slot.name.clone(),
        status: status.into(),
        progress: 100.0,
        protocol: Some("nzb".into()),
        external_ids: Download::shared_ids("nzb", &slot.nzo_id),
        category: slot.category.clone().filter(|c| !c.is_empty()),
        path: slot.storage.clone().filter(|s| !s.trim().is_empty()),
        size_bytes: Some(json_to_u64(slot.bytes.as_ref())),
        error,
        ..Default::default()
    }
}

impl Configured for Sabnzbd {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Sabnzbd {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Downloader],
            id: ID.into(),
            name: "SABnzbd".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![
                OfferedCapability::new("download.submit").tag(palantarr_sdk::protocol::NZB),
                OfferedCapability::new("download.remove").tag(palantarr_sdk::protocol::NZB),
                OfferedCapability::new("queue").tag(palantarr_sdk::protocol::NZB),
                OfferedCapability::new("history").tag(palantarr_sdk::protocol::NZB),
            ],
            jobs: vec![
                ScheduledJob::every(HEALTH_JOB, "SABnzbd download health", 60).describe(
                    "Checks SABnzbd queue and history and emits download.completed, download.failed, and download.stalled events.",
                ),
            ],
            fills: vec![Fill::stat("speed", "SABnzbd", 35)],
            settings: settings(),
            checks: vec![PluginCheck {
                id: "upstream".into(),
                label: "SABnzbd reachable".into(),
            }],
            datasets: vec![Dataset {
                id: "queue".into(),
                label: "SABnzbd queue".into(),
                description: Some("Active Usenet downloads currently in the SABnzbd queue.".into()),
                fields: vec![
                    Field::new("nzo_id", "Job ID", FieldKind::Text),
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("category", "Category", FieldKind::Enum),
                    Field::status(),
                    Field::new("progress", "Progress %", FieldKind::Number),
                    Field::size(),
                    Field::new("remaining_bytes", "Remaining", FieldKind::Bytes),
                    Field::new("eta_secs", "ETA (secs)", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "sabnzbd-queue-by-category".into(),
                name: "SABnzbd queue by category".into(),
                description: Some("Active Usenet downloads grouped by SABnzbd category.".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Queued jobs",
                        "source": "dataset:sabnzbd-integration:queue",
                        "metric": { "kind": "count" },
                        "group_by": "category",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![Doc::operating("SABnzbd", "Shows what your Usenet downloader is doing."), Doc::administering(
                "SABnzbd",
                "SABnzbd API configuration, Usenet capabilities, and download health alerts.",
            )],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, cfg: &Config) -> CheckOutcome {
        let version = match self.fetch_version(cfg).await {
            Ok(v) => v,
            Err(e) => return CheckOutcome::failed(format!("SABnzbd unreachable: {e}")),
        };
        match self.fetch_queue(cfg, Some(1)).await {
            Ok(_) => CheckOutcome::ok(format!("SABnzbd {version} reachable and API key accepted")),
            Err(e) => CheckOutcome::failed(format!("SABnzbd {version} API key check failed: {e}")),
        }
    }
}

palantarr_sdk::lacks!(Sabnzbd: Requests, Artwork, Assets, Watching, Arrivals);
#[async_trait]
impl Jobs for Sabnzbd {
    async fn run_job(&self, c: &Config, id: &str) -> Result<JobOutcome, PluginError> {
        DownloadWatch::job(id, async |now| self.run_download_health_at(c, now).await).await
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Sabnzbd>,
    palantarr_sdk::integration::Integrated::default()
);

// ── Helpers ─────────────────────────────────────────────────────────────────

pub fn validate_submit_url(raw: &str) -> Result<String, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::BadRequest("url is required".into()));
    }
    if trimmed.contains('\r') || trimmed.contains('\n') || trimmed.contains('\0') {
        return Err(PluginError::BadRequest("url must not contain newlines or control characters".into()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(PluginError::BadRequest("url must use http:// or https://".into()));
    }
    Ok(trimmed.to_string())
}

pub fn validate_nzo_id(raw: &str) -> Result<String, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::BadRequest("id is required".into()));
    }
    if trimmed.eq_ignore_ascii_case("all") {
        return Err(PluginError::BadRequest("refusing to delete 'all' items".into()));
    }
    if trimmed.contains(',')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '&' | '?' | '#' | '/' | '\\'))
    {
        return Err(PluginError::BadRequest("id must be a single valid SABnzbd nzo_id".into()));
    }
    Ok(trimmed.to_string())
}

fn normalize_queue_status(raw: &str, queue_paused: bool) -> &'static str {
    if queue_paused {
        return "paused";
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "downloading" | "grabbing" | "fetching" => "downloading",
        "paused" => "paused",
        "queued" | "propagating" => "queued",
        "verifying" | "repairing" | "extracting" | "moving" | "running" | "quickcheck" => "importing",
        "completed" => "completed",
        "failed" => "failed",
        _ => "queued",
    }
}

fn map_history_event_type(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "completed" => Some("imported"),
        "failed" => Some("failed"),
        _ => None,
    }
}

fn json_to_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn json_to_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn json_to_i64(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}

fn mb_to_bytes(mb: f64) -> u64 {
    if mb <= 0.0 || !mb.is_finite() { 0 } else { (mb * 1024.0 * 1024.0).round() as u64 }
}

fn parse_progress(pct: Option<&Value>, size_bytes: u64, remaining_bytes: u64) -> f64 {
    if let Some(v) = pct {
        let parsed = json_to_f64(Some(v));
        if parsed.is_finite() && (0.0..=100.0).contains(&parsed) {
            return parsed;
        }
    }
    if size_bytes == 0 {
        return 0.0;
    }
    let done = size_bytes.saturating_sub(remaining_bytes);
    ((done as f64 / size_bytes as f64) * 100.0).clamp(0.0, 100.0)
}

fn parse_timeleft_secs(raw: &str) -> Option<u64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: u64 = parts[0].parse().ok()?;
    let m: u64 = parts[1].parse().ok()?;
    let s: u64 = parts[2].parse().ok()?;
    Some(h * 3600 + m * 60 + s)
}

fn format_speed_kbps(kbps: f64) -> String {
    if !kbps.is_finite() || kbps <= 0.0 {
        return "0 KB/s".into();
    }
    if kbps >= 1024.0 * 1024.0 {
        format!("{:.2} GB/s", kbps / (1024.0 * 1024.0))
    } else if kbps >= 1024.0 {
        format!("{:.1} MB/s", kbps / 1024.0)
    } else {
        format!("{:.0} KB/s", kbps)
    }
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}

#[cfg(test)]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_sabnzbd_answers() {
        // What it says of the disks of the machine it runs on is kept out.
        let up = Upstream::start(DIR).await.hiding(&[
            "diskspace1",
            "diskspace1_norm",
            "diskspace2",
            "diskspace2_norm",
            "diskspacetotal1",
            "diskspacetotal2",
        ]);
        let c = Config {
            url: up.url().into(),
            api_key: up.secret().into(),
            public_url: Some("https://sabnzbd.example".into()),
            stalled_minutes: 30,
        };
        let s = Sabnzbd::default();
        up.hold(async |case| palantarr_corpus::answered(&s, &c, case).await).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_submit_url_and_nzo_id() {
        assert!(validate_submit_url("https://nzb.example/file.nzb").is_ok());
        assert!(validate_submit_url("http://indexer.local/get?id=1").is_ok());
        assert!(validate_submit_url("magnet:?xt=urn:btih:abc").is_err());
        assert!(validate_submit_url("https://nzb.example/a\nb").is_err());
        assert!(validate_submit_url("   ").is_err());

        assert!(validate_nzo_id("SABnzbd_nzo_abc123").is_ok());
        assert!(validate_nzo_id("").is_err());
        assert!(validate_nzo_id("all").is_err());
        assert!(validate_nzo_id("ALL").is_err());
        assert!(validate_nzo_id("a,b").is_err());
        assert!(validate_nzo_id("id with space").is_err());
        assert!(validate_nzo_id("id&mode=shutdown").is_err());
    }

    #[test]
    fn parses_timeleft_speed_and_statuses() {
        assert_eq!(parse_timeleft_secs("0:05:30"), Some(330));
        assert_eq!(parse_timeleft_secs("1:00:00"), Some(3600));
        assert_eq!(parse_timeleft_secs("invalid"), None);
        assert_eq!(format_speed_kbps(0.0), "0 KB/s");
        assert_eq!(format_speed_kbps(512.0), "512 KB/s");
        assert_eq!(format_speed_kbps(12_800.0), "12.5 MB/s");

        assert_eq!(normalize_queue_status("Downloading", false), "downloading");
        assert_eq!(normalize_queue_status("Downloading", true), "paused");
        assert_eq!(normalize_queue_status("Extracting", false), "importing");
        assert_eq!(normalize_queue_status("Queued", false), "queued");
        assert_eq!(map_history_event_type("Completed"), Some("imported"));
        assert_eq!(map_history_event_type("Failed"), Some("failed"));
        assert_eq!(map_history_event_type("Queued"), None);
    }
}
