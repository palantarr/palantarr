//! Scanning the library: each video file kept as a video, its extras with it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use palantarr_manager::{Extras, art, broken, file_tags};
use palantarr_sdk::{answering, runtime::PluginError};
use palantarr_titles::disc;

use crate::{ART, OWNED, VIDEOS, VideoRecord, Videos, VideosConfig, title_from_filename, video_id};

/// How long the library may take to answer before a scan leaves it.
const ANSWERED_IN: Duration = Duration::from_secs(10);
/// How many folders below `libraryRoot` a scan looks (channel, then title).
const SCAN_DEPTH: usize = 4;

impl Videos {
    /// Keeps each video file under `library_root` no record has yet, and
    /// what cover ([`ART`]) and extras are with each now: how many of each
    /// it found. Folders that couldn't be read are in `problems`.
    pub(crate) async fn scan_library_dir(
        &self,
        cfg: &VideosConfig,
        problems: &mut Vec<String>,
    ) -> Result<(usize, usize), PluginError> {
        let root = Path::new(&cfg.library_root);
        if let Err(silent) = answering::answers(root, ANSWERED_IN).await {
            problems.push(silent.to_string());
            return Ok((0, 0));
        }
        if !root.exists() {
            if let Err(e) = std::fs::create_dir_all(root) {
                problems.push(format!("libraryRoot {} couldn't be made: {e}", root.display()));
            }
            return Ok((0, 0));
        }
        let files = palantarr_manager::files_in(root, SCAN_DEPTH, disc::is_library_video, problems).await;
        let paths = files.iter().filter_map(|f| f.strip_prefix(root).ok());
        file_tags::keep_library(root, paths.map(|p| p.to_string_lossy().replace('\\', "/")).collect()).await?;
        broken::look_over(root).await?;
        let mut existing = VIDEOS.all().await?;
        let extras = extras_among(root, &files, &mut existing).await?;
        let mut count = 0usize;
        for full in extras.without(root, files) {
            let Ok(rel) = full.strip_prefix(root) else { continue };
            count += 1;
            let rel = rel.to_string_lossy().replace('\\', "/");
            let known = existing.iter().find(|r| r.file_path.as_deref() == Some(rel.as_str()));
            keep(cfg, &full, rel, &extras, known).await?;
        }
        Ok((count, extras.len()))
    }
}

/// The extras among the library's `files`. One of the `kept` videos whose
/// file is one goes, where a scan made it of that; the file of one somebody
/// asked for stays its own.
async fn extras_among(root: &Path, files: &[PathBuf], kept: &mut Vec<VideoRecord>) -> Result<Extras, PluginError> {
    let mut extras = Extras::among(root, files).await;
    for v in kept.clone() {
        let Some(file) = v.file_path.as_deref().filter(|f| extras.has(f)) else { continue };
        if v.is_a_scans() {
            tracing::info!(video = v.id, file, "no longer a video of its own: it's an extra of another");
            VIDEOS.forget(&v.id).await?;
            kept.retain(|k| k.id != v.id);
        } else {
            extras.leave(file);
        }
    }
    Ok(extras)
}

/// Keeps the video file `full`, at `rel` in the library, `known` or new,
/// with what's beside it.
async fn keep(
    cfg: &VideosConfig,
    full: &Path,
    rel: String,
    extras: &Extras,
    known: Option<&VideoRecord>,
) -> Result<(), PluginError> {
    let (lib, file) = (cfg.library_root.clone(), rel.clone());
    let art = palantarr_manager::off_runtime(move || art::beside(&lib, &file, &ART)).await?;
    let extras = extras.of(&rel);
    if let Some(known) = known {
        if known.art != art || known.extras != extras {
            VIDEOS.keep(&known.id, &VideoRecord { art, extras, updated_at: Utc::now(), ..known.clone() }).await?;
        }
        return Ok(());
    }
    let named = Path::new(disc::named(&rel));
    let fname = named.file_name().and_then(|n| n.to_str()).unwrap_or(&rel);
    let channel = named.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_owned);
    let mut rec = VideoRecord {
        id: video_id(&rel),
        title: title_from_filename(fname),
        channel,
        art,
        extras,
        status: OWNED.into(),
        updated_at: Utc::now(),
        ..Default::default()
    };
    apply_file_meta(&mut rec, full, rel);
    VIDEOS.keep(&rec.id, &rec).await
}

pub(crate) fn apply_file_meta(rec: &mut VideoRecord, full: &Path, rel: String) {
    rec.file_path = Some(rel);
    rec.size_bytes = palantarr_manager::size_of(full);
    if let Ok(probed) = palantarr_probe::probe(full)
        && let Some(info) = probed.read()
    {
        rec.resolution = info
            .streams
            .iter()
            .find(|s| s.kind == palantarr_probe::Kind::Video)
            .and_then(|s| s.height)
            .map(|h| format!("{h}p"));
        rec.duration_secs = info.duration_secs.map(|d| d.round() as u64);
    }
}
