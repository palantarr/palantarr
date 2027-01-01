//! The brokered `download.*` capabilities and the download-health job:
//! qBittorrent's torrents as palantarr's downloads.

use palantarr_sdk::{
    Download, DownloadQueue, DownloadSubmitRequest, EmitEvent, JobOutcome, QueueRequest, downloads::Seen,
    runtime::PluginError,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Config, QBittorrent, upstream::Torrent};

pub(crate) const QBT_ETA_INFINITY: i64 = 8_640_000;

impl QBittorrent {
    pub(crate) async fn download_submit(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let QbitSubmitRequest { submit: req, magnet } = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("bad download.submit payload: {e}")))?;
        let non_empty = |o: Option<String>| o.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        let source = non_empty(magnet)
            .or_else(|| non_empty(Some(req.url)))
            .ok_or_else(|| PluginError::BadRequest("url or magnet is required".into()))?;
        if source.contains('\n') || source.contains('\r') {
            return Err(PluginError::BadRequest("url or magnet must be a single URI without newlines".into()));
        }
        let lower = source.to_ascii_lowercase();
        if !(lower.starts_with("magnet:") || lower.starts_with("http://") || lower.starts_with("https://")) {
            return Err(PluginError::BadRequest("source must be a magnet:, http://, or https:// URI".into()));
        }
        let category = non_empty(req.category);
        let save_path = non_empty(req.save_path);
        if let Some(ref sp) = save_path
            && (sp.contains('\0')
                || sp.contains('\n')
                || sp.contains('\r')
                || sp.split(['/', '\\']).any(|seg| seg == ".."))
        {
            return Err(PluginError::BadRequest("save_path must not contain traversal or control characters".into()));
        }
        // What it's for, kept as a tag so the queue and the events can say.
        let item_tag =
            req.media_type.as_deref().zip(req.item_id.as_deref()).and_then(|(m, i)| Download::item_tag(m, i));
        let tags_joined = req
            .tags
            .iter()
            .map(|t| t.trim())
            .chain(item_tag.as_deref())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(",");
        let paused = req.paused;
        // The seed goal, as qBittorrent's share limits: a ratio, and minutes seeding.
        let goal = req.seed_goal.and_then(palantarr_sdk::SeedGoal::given).unwrap_or_default();
        let ratio_limit = goal.ratio.map(|r| r.to_string());
        let seeding_time_limit = goal.minutes.map(|m| m.to_string());

        let mut form: Vec<(&str, &str)> = vec![("urls", source.as_str())];
        if let Some(ref cat) = category {
            form.push(("category", cat.as_str()));
        }
        if let Some(ref sp) = save_path {
            form.push(("savepath", sp.as_str()));
        }
        if !tags_joined.is_empty() {
            form.push(("tags", tags_joined.as_str()));
        }
        if paused {
            // v4 uses `paused`, v5 uses `stopped`.
            form.push(("paused", "true"));
            form.push(("stopped", "true"));
        }
        if let Some(ref r) = ratio_limit {
            form.push(("ratioLimit", r.as_str()));
        }
        if let Some(ref m) = seeding_time_limit {
            form.push(("seedingTimeLimit", m.as_str()));
        }

        let resp = self.post_form_raw(c, "torrents/add", &form).await?;
        let body = resp.text();
        if body.trim().eq_ignore_ascii_case("Fails.") {
            return Err(PluginError::Upstream("qBittorrent rejected the download submission".into()));
        }

        let receipt = DownloadSubmitReceipt {
            ok: true,
            protocol: "torrent".into(),
            id: extract_magnet_hash(&source),
            source,
            category,
            save_path,
            paused,
        };
        serde_json::to_value(receipt).map_err(PluginError::upstream)
    }

    pub(crate) async fn queue(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let asked = QueueRequest::from_payload(payload)
            .map_err(|e| PluginError::BadRequest(format!("bad queue payload: {e}")))?;
        let query: Vec<(&str, String)> = vec![("sort", "added_on".into()), ("reverse", "true".into())];
        let torrents: Vec<Torrent> =
            self.get_raw(c, "torrents/info", &query).await?.json().map_err(PluginError::upstream)?;
        let items = torrents.iter().map(to_download).collect();
        serde_json::to_value(DownloadQueue { items }.for_queue("qbittorrent", &asked)).map_err(PluginError::upstream)
    }

    pub(crate) async fn download_remove(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: palantarr_sdk::DownloadRemoveRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("bad download.remove payload: {e}")))?;
        let id = req.id.trim();
        if id.is_empty() || id.eq_ignore_ascii_case("all") || !id.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            return Err(PluginError::BadRequest(
                "id must be a single torrent hash (never 'all' or delimited list)".into(),
            ));
        }
        let delete_files = if req.delete_files { "true" } else { "false" };
        self.post_form(c, "torrents/delete", &[("hashes", id), ("deleteFiles", delete_files)]).await?;
        Ok(json!({ "ok": true, "id": id, "delete_files": req.delete_files }))
    }

    /// Looks at its torrents for the download events (`download-health`).
    pub(crate) async fn run_download_health_at(
        &self,
        c: &Config,
        now_unix: i64,
    ) -> Result<(JobOutcome, Vec<EmitEvent>), PluginError> {
        let torrents: Vec<Torrent> =
            self.get_raw(c, "torrents/info", &[]).await?.json().map_err(PluginError::upstream)?;
        let seen: Vec<Seen> =
            torrents.iter().map(|t| Seen { download: to_download(t), last_active: Some(t.last_activity) }).collect();
        Ok(self.watch.tick(&seen, now_unix, c.stalled_minutes).await)
    }
}

// ── Brokered capability payloads ─────────────────────────────────────

/// `download.submit`'s payload, and `magnet`, which this client also takes
/// (and prefers to `url`).
#[derive(Debug, Default, Deserialize)]
struct QbitSubmitRequest {
    #[serde(flatten)]
    submit: DownloadSubmitRequest,
    #[serde(default)]
    magnet: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct DownloadSubmitReceipt {
    ok: bool,
    protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_path: Option<String>,
    paused: bool,
}

fn normalize_status(state: &str, progress: f64) -> (&'static str, Option<&'static str>) {
    match state {
        "missingFiles" => ("failed", Some("Missing files on disk")),
        "error" => ("failed", Some("Torrent error")),
        "stalledDL" => ("stalled", None),
        "downloading" | "forcedDL" | "allocating" => ("downloading", None),
        "metaDL" | "forcedMetaDL" => ("metadata", None),
        "uploading" | "stalledUP" | "forcedUP" | "pausedUP" | "stoppedUP" | "queuedUP" | "checkingUP" => {
            ("completed", None)
        }
        "pausedDL" | "stoppedDL" => ("paused", None),
        "queuedDL" => ("queued", None),
        "checkingDL" | "checkingResumeData" | "moving" => ("checking", None),
        _ if progress >= 1.0 => ("completed", None),
        _ => ("downloading", None),
    }
}

/// A torrent, as `queue` and the download events tell it.
fn to_download(t: &Torrent) -> Download {
    let (status, error) = normalize_status(&t.state, t.progress);
    let status = match status {
        "metadata" | "checking" => "downloading",
        s => s,
    };
    let progress = ((t.progress.clamp(0.0, 1.0)) * 1000.0).round() / 10.0;
    let remaining_bytes = if t.amount_left > 0 {
        t.amount_left
    } else if status == "completed" {
        0
    } else {
        ((t.size.max(0) as f64) * (1.0 - t.progress.clamp(0.0, 1.0))).round() as i64
    };
    let eta_secs = (t.eta >= 0 && t.eta < QBT_ETA_INFINITY).then_some(t.eta as u64);
    let given = |s: &str| (!s.trim().is_empty()).then(|| s.to_owned());
    Download {
        id: t.hash.clone(),
        title: t.name.clone(),
        status: status.into(),
        progress,
        protocol: Some("torrent".into()),
        category: given(&t.category),
        path: given(&t.content_path),
        size_bytes: Some(t.size.max(0) as u64),
        remaining_bytes: Some(remaining_bytes.max(0) as u64),
        eta_secs,
        error: error.map(str::to_owned),
        seeding: seeding(t),
        external_ids: Download::shared_ids("torrent", &t.hash),
        ..Default::default()
    }
    .with_item_from_tags(&t.tags)
}

/// Whether it seeds on: until qBittorrent has stopped it with a share limit
/// met (its ratio, or its time seeding), as it stops a torrent done seeding.
/// One stopped short of them, or with none, still seeds as far as palantarr
/// knows: it's never taken off for that.
fn seeding(t: &Torrent) -> bool {
    let stopped = matches!(t.state.as_str(), "pausedUP" | "stoppedUP");
    let ratio_met = t.max_ratio >= 0.0 && t.ratio >= t.max_ratio;
    let time_met = t.max_seeding_time >= 0 && t.seeding_time >= t.max_seeding_time.saturating_mul(60);
    !(stopped && (ratio_met || time_met))
}

/// Extracts a torrent infohash from a `magnet:?xt=urn:btih:<hash>` URI if present.
fn extract_magnet_hash(source: &str) -> Option<String> {
    let lower = source.to_ascii_lowercase();
    let idx = lower.find("xt=urn:btih:")?;
    let rest = &source[idx + "xt=urn:btih:".len()..];
    let hash = rest.split('&').next()?.trim();
    (!hash.is_empty() && hash.chars().all(|c| c.is_ascii_alphanumeric())).then(|| hash.to_ascii_lowercase())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::collections::BTreeMap;

    use palantarr_sdk::AppRequest;

    use super::*;
    use crate::{
        tests::{FakeQbittorrent, torrent},
        views::format_speed,
    };
    use palantarr_sdk::integration::{Datasets, Views};

    #[test]
    fn a_torrent_seeds_until_qbittorrent_stops_it_at_its_share_limits() {
        // Its ratio, its effective ratio limit, seconds seeding, its effective limit in minutes.
        let seeds = |state: &str, (ratio, max_ratio): (f64, f64), (seeding_time, max_seeding_time): (i64, i64)| {
            let t = Torrent { ratio, max_ratio, seeding_time, max_seeding_time, ..torrent("h", "x", state, 1.0) };
            to_download(&t).seeding
        };
        assert!(to_download(&torrent("h", "x", "downloading", 0.5)).seeding, "yet to seed");
        assert!(seeds("uploading", (2.0, 1.0), (0, -1)), "past its ratio, still uploading");
        assert!(!seeds("stoppedUP", (1.2, 1.0), (60, -1)), "stopped at its ratio");
        assert!(!seeds("pausedUP", (0.1, -1.0), (3_600, 60)), "stopped at its time seeding");
        assert!(seeds("stoppedUP", (0.1, 1.0), (60, 60)), "stopped by hand, short of both");
        assert!(seeds("stoppedUP", (5.0, -1.0), (99_999, -1)), "no limits: it seeds for as long as it's kept");
    }

    #[test]
    fn formats_speeds_extracts_magnet_hash_and_normalizes_states() {
        assert_eq!(format_speed(0), "0 B/s");
        assert_eq!(format_speed(512), "512 B/s");
        assert_eq!(format_speed(4096), "4 KiB/s");
        assert_eq!(format_speed(5 * 1024 * 1024), "5.0 MiB/s");

        assert_eq!(
            extract_magnet_hash("magnet:?xt=urn:btih:ABCDEF0123456789&dn=Dune"),
            Some("abcdef0123456789".into())
        );
        assert_eq!(extract_magnet_hash("https://example.com/file.torrent"), None);

        let q = to_download(&torrent("h1", "Broken", "missingFiles", 0.3));
        assert_eq!(q.status, "failed");
        assert_eq!(q.error.as_deref(), Some("Missing files on disk"));
        assert_eq!(q.eta_secs, None);

        let st = to_download(&torrent("h2", "Slow", "stalledDL", 0.425));
        assert_eq!(st.status, "stalled");
        assert_eq!(st.progress, 42.5);

        // Activity `queue` normalization maps every torrent state to the shared Activity enum.
        for (raw, want) in [
            ("stalledDL", "stalled"),
            ("pausedDL", "paused"),
            ("missingFiles", "failed"),
            ("uploading", "completed"),
            ("queuedDL", "queued"),
            ("downloading", "downloading"),
            ("metaDL", "downloading"),
            ("checkingDL", "downloading"),
        ] {
            let act = to_download(&torrent("hx", "Test", raw, 0.25));
            assert_eq!(act.status, want, "raw state {raw}");
            assert_eq!(act.protocol.as_deref(), Some("torrent"));
        }
    }

    #[tokio::test]
    async fn download_submit_adds_with_its_category_tags_and_seed_goal() {
        let q = FakeQbittorrent::start().await;
        let plugin = QBittorrent::default();
        let receipt: DownloadSubmitReceipt = serde_json::from_value(
            plugin
                .download_submit(
                    &q.cfg,
                    json!({
                        "magnet": "magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567&dn=Dune",
                        "category": "movies",
                        "save_path": "/media/downloads/movies",
                        "tags": ["palantarr", "4k"],
                        "media_type": "movie",
                        "item_id": "7",
                        "paused": true,
                        "seed_goal": { "ratio": 1.5, "minutes": 4320 }
                    }),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(receipt.ok);
        assert_eq!(receipt.id.as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
        assert!(receipt.paused);
        let submitted_req = q.last_post();
        assert!(submitted_req.contains("category=movies"));
        assert!(submitted_req.contains("paused=true") && submitted_req.contains("stopped=true"));
        assert!(submitted_req.contains("tags=palantarr%2C4k%2Cpalantarr%3Amovie%3A7"), "{submitted_req}");
        assert!(submitted_req.contains("ratioLimit=1.5&seedingTimeLimit=4320"), "{submitted_req}");
        plugin.download_submit(&q.cfg, json!({ "url": "https://example.com/a.torrent" })).await.unwrap();
        let no_goal = q.last_post();
        assert!(!no_goal.contains("ratioLimit") && !no_goal.contains("seedingTimeLimit"), "{no_goal}");
        plugin
            .download_submit(&q.cfg, json!({ "url": "https://example.com/a.torrent", "seed_goal": { "minutes": 60 } }))
            .await
            .unwrap();
        let minutes_only = q.last_post();
        assert!(minutes_only.contains("seedingTimeLimit=60") && !minutes_only.contains("ratioLimit"), "{minutes_only}");

        // Validation & rejection paths
        assert!(matches!(plugin.download_submit(&q.cfg, json!({})).await, Err(PluginError::BadRequest(_))));
        assert!(matches!(
            plugin.download_submit(&q.cfg, json!({ "url": "ftp://bad" })).await,
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(
            plugin.download_submit(&q.cfg, json!({ "url": "https://example.com/rejectme.torrent" })).await,
            Err(PluginError::Upstream(_))
        ));
    }

    #[tokio::test]
    async fn the_queue_is_the_torrents_and_what_each_is_for() {
        let q = FakeQbittorrent::start().await;
        let plugin = QBittorrent::default();
        let queue: DownloadQueue = serde_json::from_value(plugin.queue(&q.cfg, Value::Null).await.unwrap()).unwrap();
        assert_eq!(queue.items.len(), 1);
        let d = &queue.items[0];
        assert_eq!((d.id.as_str(), d.status.as_str(), d.progress), ("h1", "downloading", 50.0));
        assert_eq!(d.path.as_deref(), Some("/media/downloads/movies/Ubuntu.iso"));
        assert_eq!((d.media_type.as_deref(), d.item_id.as_deref()), (Some("movie"), Some("7")), "what it's for");
    }

    #[tokio::test]
    async fn download_remove_deletes_the_torrent_and_its_files() {
        let q = FakeQbittorrent::start().await;
        let plugin = QBittorrent::default();
        let removed = plugin.download_remove(&q.cfg, json!({ "id": "h1", "delete_files": true })).await.unwrap();
        assert_eq!(removed["ok"], true);
        assert_eq!(removed["delete_files"], true);
        let del_req = q.last_post();
        assert!(del_req.contains("hashes=h1") && del_req.contains("deleteFiles=true"));
        assert!(matches!(plugin.download_remove(&q.cfg, json!({ "id": "  " })).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn the_health_job_reports_each_change_once_and_the_app_routes_answer() {
        let q = FakeQbittorrent::start().await;
        let plugin = QBittorrent::default();
        let (out1, ev1) = plugin.run_download_health_at(&q.cfg, 2_000).await.unwrap();
        assert!(out1.ok);
        assert!(ev1.is_empty());

        // Transition h1 -> completed and add a stalled torrent past the 15-min threshold.
        let mut stuck = torrent("h2", "Stuck.mkv", "stalledDL", 0.25);
        stuck.last_activity = 1_000;
        *q.torrents.lock().unwrap() = vec![torrent("h1", "Ubuntu.iso", "uploading", 1.0), stuck];
        let (out2, ev2) = plugin.run_download_health_at(&q.cfg, 2_100).await.unwrap();
        assert!(out2.ok);
        let kinds: Vec<&str> = ev2.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, vec!["download.completed", "download.stalled"]);

        // Re-running with no changes deduplicates cleanly.
        let (out3, ev3) = plugin.run_download_health_at(&q.cfg, 2_200).await.unwrap();
        assert!(out3.ok);
        assert!(ev3.is_empty());

        // Existing app & dataset routes still work.
        let list = plugin
            .app(
                &q.cfg,
                AppRequest { method: "GET".into(), path: "torrents".into(), query: BTreeMap::new(), body: None },
            )
            .await
            .unwrap();
        assert_eq!(list["torrents"].as_array().unwrap().len(), 2);

        let ds = plugin.dataset(&q.cfg, "torrents").await.unwrap();
        assert_eq!(ds.rows.len(), 2);
        assert!(matches!(plugin.dataset(&q.cfg, "missing").await, Err(PluginError::Unsupported)));

        plugin
            .pause_or_resume(
                &q.cfg,
                &AppRequest {
                    method: "POST".into(),
                    path: "pause".into(),
                    query: BTreeMap::new(),
                    body: Some(json!({"hash":"h1"})),
                },
            )
            .await
            .unwrap();
        plugin
            .pause_or_resume(
                &q.cfg,
                &AppRequest {
                    method: "POST".into(),
                    path: "resume".into(),
                    query: BTreeMap::new(),
                    body: Some(json!({"hash":"h1"})),
                },
            )
            .await
            .unwrap();
        assert!(matches!(
            plugin
                .pause_or_resume(
                    &q.cfg,
                    &AppRequest { method: "POST".into(), path: "pause".into(), query: BTreeMap::new(), body: None }
                )
                .await,
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(
            plugin
                .app(
                    &q.cfg,
                    AppRequest { method: "GET".into(), path: "unknown".into(), query: BTreeMap::new(), body: None }
                )
                .await,
            Err(PluginError::BadRequest(_))
        ));
    }
}
