//! What palantarr shows of qBittorrent: the Home speed widget, the app
//! screen's routes, and the torrents dataset with its reports.

use async_trait::async_trait;
use palantarr_sdk::integration::{Datasets, Views};
use std::collections::BTreeMap;

use palantarr_sdk::{AppRequest, DatasetRows, FillContext, FillData, PluginReport, Tone, runtime::PluginError};
use serde_json::{Value, json};

use crate::{
    Config, QBittorrent,
    upstream::{Torrent, TransferInfo},
};

#[async_trait]
impl Datasets for QBittorrent {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "torrents" {
            return Err(PluginError::Unsupported);
        }
        let torrents: Vec<Torrent> =
            self.get_raw(c, "torrents/info", &[]).await?.json().map_err(PluginError::upstream)?;
        let rows = torrents
            .into_iter()
            .map(|t| {
                let category = if t.category.trim().is_empty() { "(uncategorised)".to_owned() } else { t.category };
                let progress_pct = (t.progress * 1000.0).round() / 10.0;
                let dl_kbs = palantarr_sdk::rounded(t.dlspeed as f64 / 1024.0, 1);
                let up_kbs = palantarr_sdk::rounded(t.upspeed as f64 / 1024.0, 1);
                let ratio = palantarr_sdk::rounded(t.ratio, 2);
                BTreeMap::from([
                    ("name".into(), json!(t.name)),
                    ("category".into(), json!(category)),
                    ("state".into(), json!(t.state)),
                    ("progress_pct".into(), json!(progress_pct)),
                    ("size_bytes".into(), json!(t.size.max(0))),
                    ("dl_kbs".into(), json!(dl_kbs)),
                    ("up_kbs".into(), json!(up_kbs)),
                    ("ratio".into(), json!(ratio)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Views for QBittorrent {
    async fn fill(&self, c: &Config, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "speed" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        let info: TransferInfo = self.get_raw(c, "transfer/info", &[]).await?.json().map_err(PluginError::upstream)?;
        let active: Vec<Torrent> =
            self.get_raw(c, "torrents/info", &[("filter", "active".into())]).await?.json().unwrap_or_default();
        Ok(FillData::Stat {
            value: active.len().to_string(),
            caption: Some(format!("↓ {} · ↑ {}", format_speed(info.dl_info_speed), format_speed(info.up_info_speed))),
            tone: Some(if info.connection_status == "disconnected" { Tone::Err } else { Tone::Ok }),
            link: Some("#view?plugin=qbittorrent-integration&id=downloads".into()),
        })
    }

    async fn app(&self, c: &Config, r: AppRequest) -> Result<Value, PluginError> {
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "torrents") => {
                let info: TransferInfo =
                    self.get_raw(c, "transfer/info", &[]).await?.json().map_err(PluginError::upstream)?;
                let torrents: Vec<Torrent> = self
                    .get_raw(c, "torrents/info", &[("sort", "added_on".into()), ("reverse", "true".into())])
                    .await?
                    .json()
                    .map_err(PluginError::upstream)?;
                Ok(json!({
                    "dl_speed": format_speed(info.dl_info_speed),
                    "up_speed": format_speed(info.up_info_speed),
                    "connection": info.connection_status,
                    "public_url": c.public_url,
                    "torrents": torrents,
                }))
            }
            ("POST", "pause") | ("POST", "resume") => {
                palantarr_sdk::runtime::require("manage_plugins")?;
                self.pause_or_resume(c, &r).await
            }
            _ => Err(PluginError::BadRequest(format!("no route {} {}", r.method, r.path))),
        }
    }
}

impl QBittorrent {
    /// The app's `pause` or `resume` (`r.path`) of the torrent its body's
    /// `hash` names, whoever asks.
    pub(crate) async fn pause_or_resume(&self, c: &Config, r: &AppRequest) -> Result<Value, PluginError> {
        let hash = r
            .body
            .as_ref()
            .and_then(|b| b.get("hash"))
            .and_then(Value::as_str)
            .filter(|h| !h.is_empty())
            .ok_or_else(|| PluginError::BadRequest("hash required".into()))?;
        // qBittorrent v5 uses stop/start; fall back to pause/resume for v4.
        let (v5, v4) =
            if r.path == "pause" { ("torrents/stop", "torrents/pause") } else { ("torrents/start", "torrents/resume") };
        if self.post_form(c, v5, &[("hashes", hash)]).await.is_err() {
            self.post_form(c, v4, &[("hashes", hash)]).await?;
        }
        Ok(json!({ "ok": true }))
    }
}

/// Reports over the torrents dataset.
pub(crate) fn reports() -> Vec<PluginReport> {
    vec![
        PluginReport {
            id: "torrents-by-state".into(),
            name: "Torrents by state".into(),
            description: Some(
                "Distribution of torrents across downloading, seeding, paused and stalled states.".into(),
            ),
            spec: json!({
                "render": "pie",
                "series": [{
                    "label": "Torrents",
                    "source": "dataset:qbittorrent-integration:torrents",
                    "metric": { "kind": "count" },
                    "group_by": "state",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "storage-by-category".into(),
            name: "Torrent storage by category".into(),
            description: Some("Total torrent size grouped by qBittorrent category.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Size",
                    "source": "dataset:qbittorrent-integration:torrents",
                    "metric": { "kind": "sum", "field": "size_bytes" },
                    "group_by": "category",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "ratio-by-category".into(),
            name: "Average share ratio by category".into(),
            description: Some("Mean upload-to-download ratio per qBittorrent category.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Ratio",
                    "source": "dataset:qbittorrent-integration:torrents",
                    "metric": { "kind": "average", "field": "ratio" },
                    "group_by": "category",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
    ]
}

pub(crate) fn format_speed(bps: i64) -> String {
    use palantarr_sdk::MIB;
    const KIB: f64 = 1024.0;
    if bps <= 0 {
        return "0 B/s".into();
    }
    let b = bps as f64;
    if b >= MIB {
        format!("{:.1} MiB/s", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB/s", b / KIB)
    } else {
        format!("{bps} B/s")
    }
}
