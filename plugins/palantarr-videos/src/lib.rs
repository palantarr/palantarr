//! palantarr-plugin-palantarr-videos: generic offline video library manager.
//!
//! Manages any video library (local home movies, web clips, or platform
//! downloads) without hardcoding any specific video platform:
//! - Configurable `libraryRoot`, `mediaType`, and `mediaTypeLabel` for
//!   multi-instance setups via `PALANTARR_PLUGIN_ID` / `PALANTARR_PLUGIN_NAME`.
//! - Optional brokered `lookup`, `indexer.search`, `download.submit`, and
//!   `queue`: works standalone for local-only libraries or full request ->
//!   download -> import -> offline playback when sources & downloaders exist.
//! - Streams owned files with HTTP `Range` support (`service::ASSETS`).

mod config;
mod covers;
mod imports;
mod record;
mod scan;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use async_trait::async_trait;
use chrono::Utc;
use palantarr_manager::art::{self, Names};
use palantarr_manager::assets::{content_type_for_path, read_file_range, resolve_inside};
use palantarr_manager::broken;
use palantarr_sdk::{
    AssetRole, AssetsResponse, BrokerRequest, CheckOutcome, DispatchMode, Doc, DownloadSubmitRequest, Fill,
    FillContent, FillContext, FillData, ImageSize, Item, ItemRef, ItemStatus, JobOutcome, LibraryQuery, Manifest,
    MediaAsset, MediaType, NeededCapability, OfferedCapability, PluginCheck, PluginEvent, RequestOutcome,
    RequestStatus, ScheduledJob, SearchQuery, SearchResult, Tone, answering, downloads,
    events::DOWNLOAD_COMPLETED,
    plugin::AssetBytes,
    protocol,
    runtime::{self, ImageResponse, Kept, Plugin, PluginError},
    service,
};
use palantarr_titles::{disc, is_video_extension};
use serde_json::{Value, json};

pub use config::VideosConfig;
pub use record::{DOWNLOADING, OWNED, VideoRecord, WANTED, bracket_id, title_from_filename, video_id};

pub const ID: &str = "palantarr-videos";
const VIDEOS: Kept<VideoRecord> = Kept::new("videos");
/// What a video's cover beside its file is named: its own only, as a
/// channel's videos share a folder. The bare name is a page downloader's.
const ART: Names = Names { own: &["poster", "thumb", ""], folder: &[] };
/// What its backdrop is named.
const FANART: Names = Names { own: &["fanart"], folder: &[] };
const DOC_OPERATING: &str = include_str!("../docs/operating.md");
const DOC_README: &str = include_str!("../docs/README.md");

const VIDEO_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='4' width='20' height='16' rx='2'/%3E%3Cpolygon points='10 9 15 12 10 15 10 9'/%3E%3C/svg%3E";

/// Generic offline video library manager plugin.
#[derive(Clone, Default)]
pub struct Videos;

/// What looking a request up and handing it to a downloader came to.
#[derive(Debug, Default)]
struct Attempt {
    title: String,
    url: Option<String>,
    channel: Option<String>,
    overview: Option<String>,
    external_ids: BTreeMap<String, String>,
    download_id: Option<String>,
    /// What failed, and why: said in the request's or the job's outcome.
    problems: Vec<String>,
}

impl Attempt {
    fn titled(title: &str) -> Self {
        Attempt { title: title.to_owned(), ..Default::default() }
    }

    /// The attempt as a request's message.
    fn said(&self) -> String {
        let done = match &self.download_id {
            Some(dl) => format!("Submitted {} for download ({dl})", self.title),
            None => format!("Added {} as wanted", self.title),
        };
        match self.problems.as_slice() {
            [] => done,
            problems => format!("{done}; {}", problems.join("; ")),
        }
    }

    /// Puts what was found in `rec`: downloading when a downloader took it,
    /// wanted otherwise.
    fn apply(self, rec: &mut VideoRecord) {
        update_record_fields(rec, self.title, self.channel, self.url, self.overview);
        rec.external_ids.extend(self.external_ids);
        rec.status = if self.download_id.is_some() { DOWNLOADING } else { WANTED }.into();
        rec.download_id = self.download_id;
    }
}

/// Logs each of `problems`, which an outcome then says.
fn warned(problems: &[String]) {
    for problem in problems {
        tracing::warn!(plugin = ID, "{problem}");
    }
}

fn download_tag(url: &str) -> &'static str {
    let path_part = url.split(['?', '#']).next().unwrap_or(url);
    let direct_video = path_part.rsplit_once('.').is_some_and(|(_, ext)| is_video_extension(ext));
    if direct_video {
        if url.starts_with("https://") { protocol::HTTPS } else { protocol::HTTP }
    } else {
        protocol::MEDIA_PAGE
    }
}

fn update_record_fields(
    rec: &mut VideoRecord,
    title: String,
    channel: Option<String>,
    source_url: Option<String>,
    overview: Option<String>,
) {
    rec.title = title;
    if channel.is_some() {
        rec.channel = channel;
    }
    if source_url.is_some() {
        rec.source_url = source_url;
    }
    if overview.is_some() {
        rec.overview = overview;
    }
}

impl Videos {
    /// Lists every video record in plugin storage.
    pub async fn all(&self) -> Result<Vec<VideoRecord>, PluginError> {
        VIDEOS.all().await
    }

    async fn find_record(&self, id: &str) -> Result<Option<VideoRecord>, PluginError> {
        let all = VIDEOS.all().await?;
        Ok(all.into_iter().find(|v| v.id == id || v.asked_as.iter().any(|a| a == id)))
    }

    /// `raw_id`'s source URL and metadata: itself when it is a URL, with the
    /// ids of the plugin listing it, for its art; else from brokered
    /// `lookup`, titled `fallback` when nothing names it; why not when every
    /// plugin asked failed.
    async fn looked_up(&self, cfg: &VideosConfig, raw_id: &str, fallback: &str) -> Result<Attempt, String> {
        if raw_id.starts_with("http://") || raw_id.starts_with("https://") {
            let external_ids = match self.lookup(cfg, raw_id).await {
                Ok(found) => found.map(|found| found.external_ids).unwrap_or_default(),
                Err(why) => {
                    palantarr_sdk::log::warn!(request = raw_id; "no ids to ask for its cover by: {why}");
                    BTreeMap::new()
                }
            };
            return Ok(Attempt { url: Some(raw_id.to_owned()), external_ids, ..Attempt::titled(fallback) });
        }
        Ok(match self.lookup(cfg, raw_id).await? {
            Some(found) => Attempt {
                channel: found.fields.get("channel").and_then(Value::as_str).map(str::to_owned),
                url: found.link,
                overview: found.overview,
                external_ids: found.external_ids,
                ..Attempt::titled(&found.title)
            },
            None => Attempt::titled(fallback),
        })
    }

    /// What brokered `lookup` has for `raw_id`, with a link; none when
    /// nothing knows it, and why not when every plugin asked failed.
    async fn lookup(&self, cfg: &VideosConfig, raw_id: &str) -> Result<Option<Item>, String> {
        let Some(host) = runtime::host() else { return Ok(None) };
        palantarr_sdk::log::info!(request = raw_id; "looking it up");
        let req = BrokerRequest::new(service::LOOKUP).media_type(&cfg.media_type).payload(json!(ItemRef {
            media_type: cfg.media_type.clone(),
            item_id: raw_id.to_owned(),
            ..Default::default()
        }));
        let resp = host.call_capability(&req).await.map_err(|e| e.to_string())?;
        let found = resp
            .answers
            .into_iter()
            .find_map(|a| serde_json::from_value::<Item>(a.payload).ok().filter(|found| found.link.is_some()));
        match found {
            Some(found) => Ok(Some(found)),
            None if resp.failures.is_empty() => Ok(None),
            None => Err(palantarr_manager::joined(&resp.failures)),
        }
    }

    /// Submits `url` to brokered `download.submit`, choosing `media-page` or
    /// `http`/`https` based on whether `url` points directly to a video file:
    /// the download's id, `None` when no downloader offers it, or why not.
    async fn submit_download(
        &self,
        cfg: &VideosConfig,
        video: &str,
        title: &str,
        url: &str,
    ) -> Result<Option<String>, String> {
        let Some(host) = runtime::host() else { return Ok(None) };
        let name = (!title.starts_with("http://") && !title.starts_with("https://")).then(|| title.to_owned());
        let asked = DownloadSubmitRequest {
            url: url.to_owned(),
            name,
            media_type: Some(cfg.media_type.clone()),
            category: Some("videos".into()),
            // Named, so it's ours however soon it finishes.
            item_id: Some(video.to_owned()),
            ..Default::default()
        };
        let Some(answer) = downloads::submit(&host, Some(download_tag(url)), &asked).await? else {
            return Ok(None);
        };
        match answer.get("id").and_then(Value::as_str) {
            Some(id) => Ok(Some(id.to_owned())),
            None => Err(format!("the downloader answered without a download id: {answer}")),
        }
    }

    /// Looks `raw_id` up and hands what it links to (else `known_url`) to a
    /// downloader, saying what failed.
    async fn attempt(
        &self,
        cfg: &VideosConfig,
        video: &str,
        raw_id: &str,
        fallback: &str,
        known_url: Option<&str>,
    ) -> Attempt {
        let mut tried = self.looked_up(cfg, raw_id, fallback).await.unwrap_or_else(|e| Attempt {
            problems: vec![format!("lookup of {raw_id} failed: {e}")],
            ..Attempt::titled(fallback)
        });
        for problem in &tried.problems {
            palantarr_sdk::log::warn!(request = raw_id, plugin = ID; "{problem}");
        }
        if tried.url.is_none() {
            tried.url = known_url.map(str::to_owned);
        }
        if let Some(url) = tried.url.clone() {
            let (began, tag) = (Instant::now(), download_tag(&url));
            palantarr_sdk::log::info!(request = raw_id; "handing {url} to a downloader ({tag})");
            let submitted = self.submit_download(cfg, video, &tried.title, &url).await;
            let ms = began.elapsed().as_millis();
            match submitted {
                Ok(Some(id)) => {
                    palantarr_sdk::log::info!(request = raw_id, ms = ms; "a downloader took it as {id}");
                    tried.download_id = Some(id);
                }
                Ok(None) => {
                    palantarr_sdk::log::info!(request = raw_id, ms = ms; "no downloader takes {tag}: it stays wanted")
                }
                Err(e) => {
                    let problem = format!("the download submit failed: {e}");
                    palantarr_sdk::log::warn!(request = raw_id, plugin = ID, ms = ms; "{problem}");
                    tried.problems.push(problem);
                }
            }
        }
        tried
    }

    /// Requests a video by URL or catalogue id, submitting it for download when possible.
    pub async fn request_with(&self, cfg: &VideosConfig, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        let existing = self.find_record(&item.item_id).await?;
        if let Some(rec) = &existing {
            if rec.is_owned() {
                return Ok(RequestOutcome {
                    status: RequestStatus::Available,
                    message: Some(format!("{} is already in the video library", rec.title)),
                });
            }
            if rec.download_id.is_some() {
                return Ok(RequestOutcome {
                    status: RequestStatus::Requested,
                    message: Some(format!("{} is already queued", rec.title)),
                });
            }
        }
        let fallback = existing.as_ref().map_or_else(|| item.item_id.clone(), |r| r.title.clone());
        let known_url = existing.as_ref().and_then(|r| r.source_url.clone());
        // Kept before it's handed off: its download may finish first.
        let mut rec = existing.unwrap_or_else(|| VideoRecord {
            id: video_id(&item.item_id),
            title: fallback.clone(),
            asked_as: vec![item.item_id.clone()],
            status: WANTED.into(),
            ..Default::default()
        });
        rec.updated_at = Utc::now();
        VIDEOS.keep(&rec.id, &rec).await?;
        palantarr_sdk::log::info!(request = item.item_id, video = rec.id; "kept as {}", rec.status);
        let tried = self.attempt(cfg, &rec.id, &item.item_id, &fallback, known_url.as_deref()).await;
        let msg = tried.said();
        // Imported meanwhile: that stands.
        if let Some(now) = self.find_record(&rec.id).await? {
            if now.is_owned() {
                return Ok(RequestOutcome { status: RequestStatus::Available, message: Some(msg) });
            }
            rec = now;
        }
        tried.apply(&mut rec);
        rec.updated_at = Utc::now();
        VIDEOS.keep(&rec.id, &rec).await?;
        Ok(RequestOutcome { status: RequestStatus::Requested, message: Some(msg) })
    }

    /// Imports completed downloads, retries wanted videos and scans
    /// `library_root` for local video files: failed when anything did.
    pub async fn scan_with(&self, cfg: &VideosConfig) -> Result<JobOutcome, PluginError> {
        let (mut problems, mut skipped) = (Vec::new(), Vec::new());
        let imported = self.import_completed_downloads(cfg, &mut problems, &mut skipped).await?;
        let submitted = self.retry_wanted(cfg, &mut problems).await?;
        let mut scanning = Vec::new();
        let (scanned, extras) = self.scan_library_dir(cfg, &mut scanning).await?;
        warned(&scanning);
        problems.extend(scanning);
        let mut said = format!("Scanned {scanned} video file(s); imported {imported}; submitted {submitted} wanted.");
        if extras > 0 {
            said = format!("{said} {extras} extra(s) with their videos.");
        }
        let broken = broken::said().await?;
        if !broken.is_empty() {
            said = format!("{said} {} file(s) can't be whole.", broken.len());
        }
        match self.find_covers(cfg, &mut skipped).await.map(|covers| covers.said()) {
            Ok(covers) => said.extend(covers.map(|covers| format!(" {covers}"))),
            Err(e) => {
                let why = format!("covers: {e}");
                warned(std::slice::from_ref(&why));
                problems.push(why);
            }
        }
        Ok(palantarr_manager::concluded(said, &problems, &broken, &skipped))
    }

    async fn retry_one_wanted(
        &self,
        cfg: &VideosConfig,
        rec: &mut VideoRecord,
        problems: &mut Vec<String>,
    ) -> Result<bool, PluginError> {
        if rec.status != WANTED || rec.is_owned() || rec.download_id.is_some() {
            return Ok(false);
        }
        let Some(raw_id) = rec.asked_as.first().cloned() else { return Ok(false) };
        let mut tried = self.attempt(cfg, &rec.id, &raw_id, &rec.title, rec.source_url.as_deref()).await;
        problems.append(&mut tried.problems);
        let submitted = tried.download_id.is_some();
        if !submitted && tried.title == rec.title && tried.url == rec.source_url {
            return Ok(false);
        }
        tried.apply(rec);
        rec.updated_at = Utc::now();
        VIDEOS.keep(&rec.id, rec).await?;
        Ok(submitted)
    }

    async fn retry_wanted(&self, cfg: &VideosConfig, problems: &mut Vec<String>) -> Result<usize, PluginError> {
        let mut submitted = 0usize;
        for mut rec in VIDEOS.all().await? {
            if self.retry_one_wanted(cfg, &mut rec, problems).await? {
                submitted += 1;
            }
        }
        Ok(submitted)
    }

    /// The cover `reference` names, from beside its video.
    pub async fn image_with(&self, cfg: &VideosConfig, reference: &str) -> Result<Option<ImageResponse>, PluginError> {
        art::served(&cfg.library_root, reference).await
    }
}

#[async_trait]
impl Plugin for Videos {
    fn manifest(&self) -> Manifest {
        let cfg = VideosConfig::now();
        let mut mt = MediaType::new(&cfg.media_type, &cfg.media_type_label).icon(VIDEO_ICON).browsed_by("channel");
        mt.fields = record::fields();
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Manager],
            id: ID.into(),
            name: "Palantarr Videos".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![mt],
            offers: OfferedCapability::each(&[
                service::LIBRARY,
                service::SEARCH,
                service::LOOKUP,
                service::REQUEST,
                service::REQUEST_STATUS,
                service::ASSETS,
            ]),
            needs: vec![
                NeededCapability::new(service::LOOKUP)
                    .mode(DispatchMode::All)
                    .media_type(&cfg.media_type)
                    .reason("Look up metadata and watch URLs for requested videos"),
                NeededCapability::new(service::DOWNLOAD_SUBMIT)
                    .mode(DispatchMode::One)
                    .media_type(&cfg.media_type)
                    .reason("Hand off requested video URLs to a video or HTTP downloader"),
                NeededCapability::new(service::QUEUE)
                    .mode(DispatchMode::All)
                    .media_type(&cfg.media_type)
                    .reason("Import completed video downloads into the offline library"),
                NeededCapability::new(service::ARTWORK)
                    .media_type(&cfg.media_type)
                    .reason("Fetch a cover for a video that has none"),
            ],
            settings: config::settings(),
            jobs: vec![ScheduledJob {
                id: "scan".into(),
                label: "Scan video library & import downloads".into(),
                interval_secs: Some(900),
                timeout_secs: Some(palantarr_manager::JOB_TIMEOUT_SECS),
                description: Some("Scan libraryRoot for video files and import finished downloads.".into()),
                ..Default::default()
            }],
            subscriptions: vec![DOWNLOAD_COMPLETED.into()],
            fills: vec![Fill {
                id: "videos-summary".into(),
                slot: "home.widget".into(),
                label: "Videos library".into(),
                content: FillContent::Stat,
                order: 35,
                ..Default::default()
            }],
            checks: vec![
                PluginCheck { id: "storage".into(), label: "Video library storage".into() },
                broken::declared(),
            ],
            docs: vec![
                Doc::operating("Videos", "Generic offline video library manager."),
                Doc::administering("Videos", "Native offline video library manager with multi-source support."),
            ],
            media_volume: true,
            ..Default::default()
        }
    }

    async fn library(&self, query: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let cfg = VideosConfig::now();
        if !query.wants_media(&cfg.media_type) {
            return Ok(vec![]);
        }
        let mut items: Vec<Item> = VIDEOS.all().await?.iter().map(|v| v.to_item(&cfg.media_type)).collect();
        broken::overlay(&mut items).await?;
        Ok(items)
    }

    async fn search(&self, query: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let cfg = VideosConfig::now();
        if !query.wants_media(&cfg.media_type) {
            return Ok(vec![]);
        }
        let needle = query.q.trim().to_ascii_lowercase();
        let all = VIDEOS.all().await?;
        let mut found: Vec<SearchResult> = all
            .into_iter()
            .filter(|v| {
                needle.is_empty()
                    || v.title.to_ascii_lowercase().contains(&needle)
                    || v.channel.as_deref().is_some_and(|c| c.to_ascii_lowercase().contains(&needle))
            })
            .map(|v| {
                let in_library = v.is_owned();
                SearchResult { item: v.to_item(&cfg.media_type), in_library }
            })
            .collect();
        broken::overlay(found.iter_mut().map(|r| &mut r.item)).await?;
        Ok(found)
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let cfg = VideosConfig::now();
        if media_type != cfg.media_type {
            return Ok(None);
        }
        let mut found = self.find_record(id).await?.map(|v| v.to_item(&cfg.media_type));
        broken::overlay(&mut found).await?;
        Ok(found)
    }

    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_with(&VideosConfig::now(), &item).await
    }

    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let all = VIDEOS.all().await?;
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let found =
                    all.iter().find(|v| v.id == item.item_id || v.asked_as.iter().any(|a| a == &item.item_id))?;
                let status = if found.is_owned() { RequestStatus::Available } else { RequestStatus::Requested };
                Some(ItemStatus { item, status, ..Default::default() })
            })
            .collect())
    }

    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.image_with(&VideosConfig::now(), reference).await
    }

    async fn assets(&self, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        let cfg = VideosConfig::now();
        if media_type != cfg.media_type {
            return Ok(AssetsResponse::default());
        }
        let Some(rec) = self.find_record(item_id).await? else {
            return Ok(AssetsResponse::default());
        };
        // A disc's folder is no one file to download.
        let files = rec.files().into_iter().enumerate();
        let mut assets = vec![];
        for (n, file) in files.filter(|(_, f)| f.kind.is_none() || disc::folder(&f.name).is_none()) {
            let id = format!("{}:{n}", rec.id);
            let on_disk = match self.resolve_asset_file(&cfg, &id).await {
                Ok((at, ..)) => std::fs::metadata(at).map_err(PluginError::upstream),
                Err(e) => Err(e),
            };
            let on_disk =
                on_disk.inspect_err(|e| palantarr_sdk::log::warn!(video = rec.id, error = e; "its file can't be read"));
            let (ct, _) = content_type_for_path(&file.name);
            assets.push(MediaAsset {
                kind: file.kind.clone(),
                size_bytes: file.size_bytes,
                version: on_disk.as_ref().ok().and_then(palantarr_sdk::file_version),
                ..MediaAsset::new(id, AssetRole::Primary, file_name(&file.name), ct)
            });
        }
        Ok(AssetsResponse { assets })
    }

    async fn asset(&self, asset_id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        let cfg = VideosConfig::now();
        let (path, ct, filename) = self.resolve_asset_file(&cfg, asset_id).await?;
        read_file_range(&path, range, ct, &filename).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn asset_stream(
        &self,
        asset_id: &str,
        range: Option<&str>,
    ) -> Result<palantarr_sdk::plugin::AssetStream, PluginError> {
        let cfg = VideosConfig::now();
        let (path, ct, filename) = self.resolve_asset_file(&cfg, asset_id).await?;
        palantarr_manager::assets::stream_file_range(&path, range, ct, &filename).await
    }

    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        if event.kind != DOWNLOAD_COMPLETED {
            return Ok(());
        }
        let (mut problems, mut skipped) = (Vec::new(), Vec::new());
        self.import_completed_downloads(&VideosConfig::now(), &mut problems, &mut skipped).await?;
        for left in &skipped {
            tracing::info!(plugin = ID, "skipped {left}");
        }
        match problems.as_slice() {
            [] => Ok(()),
            failed => Err(PluginError::Upstream(failed.join("; "))),
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        match id {
            "scan" => {
                let cfg = VideosConfig::now();
                answering::apart(async move { Videos.scan_with(&cfg).await }).await
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn fill(&self, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "videos-summary" {
            return Err(PluginError::Unsupported);
        }
        let all = VIDEOS.all().await?;
        let owned = all.iter().filter(|v| v.is_owned()).count();
        let wanted = all.len() - owned;
        let label = if wanted == 0 { "Videos library".into() } else { format!("Videos library · {wanted} wanted") };
        Ok(FillData::Stat { value: owned.to_string(), caption: Some(label), tone: Some(Tone::Ok), link: None })
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "storage" => {}
            broken::CHECK => return broken::check().await,
            _ => return Err(PluginError::Unsupported),
        }
        let cfg = VideosConfig::now();
        let root = PathBuf::from(&cfg.library_root);
        let at = root.clone();
        let look = move || match at.is_dir() || std::fs::create_dir_all(&at).is_ok() {
            true => CheckOutcome::ok(format!("Library directory {} ready", cfg.library_root)),
            false => CheckOutcome::failed(format!("Cannot access {}", cfg.library_root)),
        };
        Ok(answering::checked(&root, look).await)
    }

    fn doc_file(&self, path: &str) -> Option<palantarr_sdk::runtime::UiFile> {
        match path {
            "operating.md" => Some(palantarr_sdk::runtime::UiFile::markdown(DOC_OPERATING)),
            "README.md" => Some(palantarr_sdk::runtime::UiFile::markdown(DOC_README)),
            _ => None,
        }
    }
}

impl Videos {
    async fn resolve_asset_file(
        &self,
        cfg: &VideosConfig,
        asset_id: &str,
    ) -> Result<(PathBuf, &'static str, String), PluginError> {
        let of = asset_id.rsplit_once(':').and_then(|(id, n)| Some((id, n.parse::<usize>().ok()?)));
        let Some((id, n)) = of else {
            return Err(PluginError::BadRequest("invalid asset id".into()));
        };
        let Some(rec) = self.find_record(id).await? else {
            return Err(PluginError::BadRequest(format!("no video {id}")));
        };
        let Some(file) = rec.files().into_iter().nth(n) else {
            return Err(PluginError::BadRequest("video has no such local file".into()));
        };
        let path = resolve_inside(&cfg.library_root, &file.name)?;
        let (ct, _) = content_type_for_path(&file.name);
        Ok((path, ct, file_name(&file.name)))
    }
}

/// The last part of the path `rel`.
fn file_name(rel: &str) -> String {
    Path::new(rel).file_name().and_then(|n| n.to_str()).unwrap_or(rel).to_owned()
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Videos, Videos);

#[cfg(test)]
mod tests {
    use palantarr_sdk::Download;

    use super::*;

    #[test]
    fn manifest_is_valid_and_provider_agnostic() {
        let p = Videos;
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(m.offers.iter().any(|o| o.capability == service::ASSETS));
        assert!(m.needs.iter().all(|n| !n.required), "local-only libraries must need no brokered plugins");
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn its_fill_is_a_widget_on_home() {
        let slots: Vec<String> = Videos.manifest().fills.into_iter().map(|f| f.slot).collect();
        assert_eq!(slots, ["home.widget"]);
    }

    #[test]
    fn filename_helpers_extract_title_and_bracket_id() {
        assert_eq!(title_from_filename("Clip One [abc123].webm"), "Clip One");
        assert_eq!(
            title_from_filename("OVERGROWN\u{FF1A} a feature film [b29290cc-dc51-4a12-bcb2-2aa5fece7605].mp4"),
            "OVERGROWN: a feature film"
        );
        assert_eq!(bracket_id("Clip One [abc123].webm").as_deref(), Some("abc123"));
        assert_eq!(
            bracket_id("OVERGROWN [b29290cc-dc51-4a12-bcb2-2aa5fece7605].mp4").as_deref(),
            Some("b29290cc-dc51-4a12-bcb2-2aa5fece7605")
        );
        assert_eq!(bracket_id("home_clip_2025.mp4"), None);
    }

    #[test]
    fn owned_video_record_infers_video_asset_type() {
        let rec = VideoRecord {
            id: "clip-1".into(),
            title: "Home Clip".into(),
            status: OWNED.into(),
            file_path: Some("clip.webm".into()),
            size_bytes: Some(1024),
            ..Default::default()
        };
        let item = rec.to_item("video");
        assert!(item.available);
        assert_eq!(item.asset_types, vec!["video/webm"]);
    }

    #[test]
    fn only_settings_that_do_something_are_offered() {
        let keys: Vec<String> = config::settings().into_iter().map(|s| s.id).collect();
        assert_eq!(keys, ["libraryRoot", "mediaType", "mediaTypeLabel"]);
    }

    #[test]
    fn download_tag_distinguishes_direct_video_and_media_pages() {
        assert_eq!(download_tag("https://example.com/clip.mp4?dl=1"), protocol::HTTPS);
        assert_eq!(download_tag("http://example.com/clip.webm"), protocol::HTTP);
        assert_eq!(download_tag("https://example.com/watch?v=abc"), protocol::MEDIA_PAGE);
    }

    #[tokio::test]
    async fn scan_import_and_request_manage_local_video_files() {
        let dir = std::env::temp_dir().join(format!("palantarr-videos-test-{}", std::process::id()));
        let lib = dir.join("lib");
        let dl_dir = dir.join("dl");
        std::fs::create_dir_all(lib.join("Channel A")).unwrap();
        std::fs::create_dir_all(&dl_dir).unwrap();
        std::fs::write(lib.join("Channel A").join("First Clip.mp4"), b"video").unwrap();
        let incoming = dl_dir.join("Downloaded Clip [vid42].webm");
        std::fs::write(&incoming, b"video2").unwrap();

        let cfg = VideosConfig { library_root: lib.to_string_lossy().into_owned(), ..Default::default() };
        let p = Videos;
        let server = palantarr_sdk::testing::FakeServer::start().await;
        let scanned = server.within(p.scan_library_dir(&cfg, &mut vec![])).await.unwrap();
        assert_eq!(scanned, (1, 0));

        let mut records = vec![VideoRecord {
            id: "v42".into(),
            title: "https://example.com/v/vid42".into(),
            channel: Some("Creator".into()),
            status: DOWNLOADING.into(),
            download_id: Some("dl-1".into()),
            asked_as: vec!["vid42".into()],
            ..Default::default()
        }];
        let dl = Download {
            id: "dl-1".into(),
            title: "Downloaded Clip".into(),
            status: "completed".into(),
            path: Some(incoming.to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert!(p.try_import_download(&cfg, &mut records, &dl, &mut vec![], &mut vec![]).await.unwrap());
        assert_eq!(records[0].status, OWNED);
        assert_eq!(records[0].title, "Downloaded Clip");
        assert!(lib.join("Creator").join("Downloaded Clip.webm").is_file());

        let outcome = p
            .request_with(
                &cfg,
                &ItemRef {
                    media_type: "video".into(),
                    item_id: "https://example.com/w/1".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(outcome.status, RequestStatus::Requested);

        let mut wanted = VideoRecord {
            id: "w1".into(),
            title: "w1".into(),
            status: WANTED.into(),
            asked_as: vec!["https://example.com/w/1".into()],
            ..Default::default()
        };
        let mut problems = vec![];
        assert!(!p.retry_one_wanted(&cfg, &mut wanted, &mut problems).await.unwrap());
        assert_eq!(wanted.source_url.as_deref(), Some("https://example.com/w/1"));
        assert_eq!(p.retry_wanted(&cfg, &mut problems).await.unwrap(), 0);
        assert_eq!(p.import_completed_downloads(&cfg, &mut problems, &mut vec![]).await.unwrap(), 0);
        assert!(problems.is_empty(), "{problems:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
