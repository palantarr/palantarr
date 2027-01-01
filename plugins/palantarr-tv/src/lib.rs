//! palantarr-plugin-palantarr-tv: native TV/series library manager.
//!
//! Features:
//! - Media type `series` with hierarchical season -> episode `parts` and rich fields
//! - Folder scanner, with palantarr-titles' episode parser
//! - Releases over brokered `indexer.search`, judged by the quality plugin (`release.score`)
//!   and `download.submit` / `download.add`
//! - `download.completed` event import (single episodes and season packs) via
//!   `palantarr-file-ops`
//! - `media.remove` safe file recycling via `palantarr-file-ops::recycle_file`
//! - Doctor `storage` check verifying library root reachability & same-filesystem hardlinks
//! - Admin-triggered idempotent import of another manager's series (`import`), through `catalogue.export`
//! - Dual-target: native HTTP (`plugin`) + `wasm32-wasip2` (`wasm`).

pub mod assist;
pub mod identify;
pub mod matching;

mod arrivals;
mod config;
mod downloads;
mod grab;
mod import;
mod manifest;
mod quality;
mod record;
mod request;
mod routes;
mod scan;

use std::collections::BTreeMap;

use palantarr_manager::Keeper;
use palantarr_manager::releases::{self, Pick, ReleaseSearch};
use palantarr_sdk::{
    AppRequest, CalendarEntry, CalendarQuery, DocFilter, DocQuery, Download, DownloadQueue, ItemRef, ItemStatus,
    JobOutcome, MediaRemoveRequest, RequestOutcome, RequestParts, RequestStatus, TitleRemoved, Tone,
    runtime::{Host, PluginError},
};
use palantarr_titles::media_type;
use serde_json::{Value, json};

pub use crate::config::{TvConfig, TvSettings};
pub use crate::downloads::ImportResult;
pub use crate::grab::{GrabSummary, GrabbedRelease};
pub use crate::quality::{judge_releases, judged};
pub use crate::record::{EpisodeRecord, SeasonRecord, SeriesRecord, series_id};
pub use palantarr_manager::ScanSummary;
pub use palantarr_sdk::HistoryEntry;

pub const ID: &str = "palantarr-tv";
pub const MEDIA_TYPE: &str = media_type::SERIES;
/// A series' poster in its folder, as media servers name it.
const ART: &[&str] = &["poster", "folder", "cover", "show"];
/// A series' fanart in its folder, as media servers name it.
const FANART: &[&str] = &["fanart", "backdrop"];
/// A season's poster in its own folder.
const SEASON_ART: &[&str] = &["poster", "folder", "cover"];
/// An episode's thumb beside its file (`<file>-thumb`).
const EPISODE_ART: palantarr_manager::art::Names = palantarr_manager::art::Names { own: &["thumb"], folder: &[] };

/// Native TV/Series library manager plugin.
#[derive(Clone, Default)]
pub struct Tv {
    history: palantarr_manager::History,
    /// Its series.
    pub series: palantarr_manager::Collection<SeriesRecord>,
    /// Where the files the parser couldn't place were asked about.
    pub placements: palantarr_manager::Collection<assist::Placement>,
}

impl Keeper for Tv {
    type Title = SeriesRecord;
    const ID: &'static str = ID;

    fn titles(&self) -> &palantarr_manager::Collection<SeriesRecord> {
        &self.series
    }

    fn history(&self) -> &palantarr_manager::History {
        &self.history
    }

    async fn request_title(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_series(item).await
    }

    async fn dates(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.episodes_airing(query).await
    }

    /// How many series it has; how many of their episodes are on disk,
    /// and how many missing.
    async fn summary(&self) -> Result<(usize, String, Tone), PluginError> {
        let series = self.series.list().await?;
        let episodes_have: usize = series.iter().map(SeriesRecord::episodes_have).sum();
        let missing: usize = series.iter().map(SeriesRecord::missing_episodes).sum();
        let caption = if missing > 0 {
            format!("{episodes_have} episodes on disk · {missing} missing")
        } else {
            format!("{episodes_have} episodes on disk")
        };
        Ok((series.len(), caption, if missing > 0 { Tone::Warn } else { Tone::Ok }))
    }

    fn row(s: SeriesRecord) -> BTreeMap<String, Value> {
        let mut row = palantarr_manager::dataset_row([
            ("id", Some(s.id.clone().into())),
            ("title", Some(s.about.title.clone().into())),
            ("status", Some(s.effective_status().into())),
            ("network", Some(s.network.clone().unwrap_or_else(|| "Unknown".into()).into())),
            ("quality_profile", Some(s.quality_profile.clone().into())),
            ("monitored", Some((if s.monitored { "monitored" } else { "unmonitored" }).into())),
            ("episode_progress", Some(s.progress_label().into())),
            ("size_bytes", Some(s.total_size_bytes().into())),
            ("genre", Some(json!(s.about.genres))),
            ("tag", Some(json!(s.tags))),
            ("year", s.about.year.map(Value::from)),
            ("rating", s.about.rating.map(Value::from)),
        ]);
        row.extend(s.counts().fields());
        row
    }

    /// `GET series`, every series kept; and for whoever manages plugins,
    /// `POST scan`, a library scan, and `POST search`, a search for the
    /// series its body's `item_id` names (its `season`, and only a `dry_run`
    /// if it says).
    async fn route(&self, request: &AppRequest) -> Option<Result<Value, PluginError>> {
        let method = request.method.to_ascii_uppercase();
        let answer = match (method.as_str(), request.path.trim_matches('/')) {
            ("GET", "series") => self.series.list().await.map(|series| json!({ "series": series })),
            ("POST", "scan") => {
                async {
                    palantarr_sdk::runtime::require("manage_plugins")?;
                    let summary = palantarr_manager::Scans::scan_library_with(self, &TvConfig::now()).await?;
                    serde_json::to_value(summary).map_err(|e| PluginError::Upstream(e.to_string()))
                }
                .await
            }
            ("POST", "search") => {
                async {
                    palantarr_sdk::runtime::require("manage_plugins")?;
                    let body = request.body.clone().unwrap_or(Value::Null);
                    let item_id = body
                        .get("item_id")
                        .or_else(|| body.get("id"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| PluginError::BadRequest("item_id is required".into()))?;
                    let season = body.get("season").and_then(Value::as_u64).map(|s| s as u32);
                    let dry_run = body.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
                    let summary = self.search_and_grab_series(item_id, season, dry_run).await?;
                    serde_json::to_value(summary).map_err(|e| PluginError::Upstream(e.to_string()))
                }
                .await
            }
            _ => return None,
        };
        Some(answer)
    }
}

impl palantarr_manager::Manager for Tv {
    const SEARCH_JOB: &'static str = "search-missing";
    const TAKES_PARTS: bool = true;

    async fn parts_of(&self, item: &ItemRef) -> Result<RequestParts, PluginError> {
        self.parts_to_ask_for(item).await
    }

    async fn remove(&self, asked: &MediaRemoveRequest) -> Result<TitleRemoved, PluginError> {
        let part = asked.part.as_deref();
        self.remove_series_with(&TvConfig::now(), &asked.item_id, part, asked.delete_files).await
    }

    async fn queue(&self, downloads: &[Download]) -> Result<DownloadQueue, PluginError> {
        self.queue_from(downloads).await
    }

    /// A season, if the report names one; else the whole series.
    async fn search_again(&self, rec: &mut SeriesRecord, part: Option<&str>) -> Result<String, PluginError> {
        let season = part.and_then(palantarr_titles::episode::season_part);
        let what = match season {
            Some(s) => format!("season {s} of {}", rec.about.title),
            None => rec.about.title.clone(),
        };
        if rec.want_again(season, None) {
            self.series.put(rec).await?;
        }
        let summary = self.search_and_grab_series(&rec.id, season, false).await?;
        Ok(match summary.grabbed.len() {
            0 if !summary.failures.is_empty() => format!("Searched again for {what}: {}", summary.failures.join("; ")),
            0 => format!("Searched again for {what}: nothing better found"),
            n => format!("Grabbed {n} release(s) of {what}"),
        })
    }

    /// The `season` (and `episode`, if any) `query` names, which it
    /// must.
    async fn releases(
        &self,
        host: Host,
        id: String,
        query: BTreeMap<String, String>,
    ) -> Result<ReleaseSearch, PluginError> {
        let season =
            releases::number(&query, "season")?.ok_or_else(|| PluginError::BadRequest("season is required".into()))?;
        self.releases_on(&host, &id, season, releases::number(&query, "episode")?).await
    }

    async fn grab(&self, host: Host, pick: Pick) -> Result<bool, PluginError> {
        self.grab_on(&host, &pick.id, pick.release).await
    }

    async fn rss_sync(&self) -> Result<palantarr_manager::RssSyncSummary, PluginError> {
        Tv::rss_sync(self).await
    }

    async fn search_job(&self) -> Result<JobOutcome, PluginError> {
        self.search_missing().await
    }

    async fn retry_job(&self) -> Result<JobOutcome, PluginError> {
        self.search_due().await
    }

    /// Each series' standing (or its parts', where it's asked of them), and
    /// how much of that is on disk.
    async fn statuses(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let mut out = Vec::with_capacity(items.len());
        for iref in items {
            let id = iref.item_id.as_str();
            let by = DocQuery::default()
                .or(DocFilter::eq("id", id))
                .or(DocFilter::has("asked_as", id))
                .or(DocFilter::has("external_ids", id));
            let (status, progress) = match self.series.first(by).await? {
                Some(s) => s.standing(&request::parse_requested_parts(&iref.parts)),
                None => (RequestStatus::Requested, None),
            };
            out.push(ItemStatus { item: iref, status, progress, message: None, announces: true });
        }
        Ok(out)
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Tv, Tv::default());
