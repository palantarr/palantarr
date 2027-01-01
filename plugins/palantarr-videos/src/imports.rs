//! Imports each finished download for the video that waited for it.

use std::path::Path;

use chrono::Utc;
use palantarr_file_ops::sanitize_segment;
use palantarr_manager::art::Arrival;
use palantarr_sdk::{
    BrokerRequest, Download,
    runtime::{self, PluginError},
    service,
};
use palantarr_titles::is_video_extension;
use serde_json::json;

use crate::{
    ART, FANART, ID, OWNED, VIDEOS, VideoRecord, Videos, VideosConfig, bracket_id, scan::apply_file_meta,
    title_from_filename, warned,
};

impl Videos {
    pub(crate) async fn try_import_download(
        &self,
        cfg: &VideosConfig,
        records: &mut [VideoRecord],
        dl: &Download,
        problems: &mut Vec<String>,
        skipped: &mut Vec<String>,
    ) -> Result<bool, PluginError> {
        if !dl.status.eq_ignore_ascii_case("completed") {
            return Ok(false);
        }
        let Some(src_path) = dl.path.as_deref().map(Path::new).filter(|p| p.is_file()) else {
            return Ok(false);
        };
        if !src_path.extension().and_then(|e| e.to_str()).is_some_and(is_video_extension) {
            return Ok(false);
        }
        let fname = src_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some(rec) = match_download_record(records, dl, fname) else { return Ok(false) };
        refresh_title_from_filename(rec, fname);
        let Some(rel) = import_video_file(src_path, &cfg.library_root, rec)? else {
            skipped.push(format!("{}: {} is here already, under both its names", src_path.display(), rec.title));
            return Ok(false);
        };
        let full = Path::new(&cfg.library_root).join(&rel);
        apply_file_meta(rec, &full, rel.clone());
        let arrival = Arrival {
            media_type: &cfg.media_type,
            external_ids: &rec.external_ids,
            src: src_path,
            // Only a video's own art is read there: any folder may be shared.
            downloads_root: "",
            library_root: &cfg.library_root,
            placed: &rel,
        };
        let settled = arrival.settled(&ART, &FANART).await;
        if let Some(problem) = settled.problem {
            problems.push(format!("{}: {problem}", rec.title));
        }
        rec.art = settled.art;
        rec.status = OWNED.into();
        rec.updated_at = Utc::now();
        VIDEOS.keep(&rec.id, rec).await?;
        Ok(true)
    }

    /// Imports each completed download the brokered `queue` lists that a
    /// wanted video is waiting for; what failed, each logged, in `problems`,
    /// and what's here already in `skipped`.
    /// The queues are read as a manager reads them
    /// ([`palantarr_manager::every_queue_of`]): a client whose queue
    /// couldn't be read beside one that answered (one not set up, say) is a
    /// warning; none answering, when some were asked, a problem.
    pub(crate) async fn import_completed_downloads(
        &self,
        cfg: &VideosConfig,
        problems: &mut Vec<String>,
        skipped: &mut Vec<String>,
    ) -> Result<usize, PluginError> {
        let Some(host) = runtime::host() else {
            return Ok(0);
        };
        let req = BrokerRequest::new(service::QUEUE).media_type(&cfg.media_type).payload(json!({}));
        let mut failed = Vec::new();
        let items = match host.call_capability(&req).await {
            Ok(resp) if resp.answers.is_empty() && resp.failures.is_empty() => vec![],
            Ok(resp) => match palantarr_manager::every_queue_of(resp) {
                Ok(queue) => {
                    for why in &queue.unread {
                        tracing::warn!(plugin = ID, failure = %why, "a download client's queue left out");
                    }
                    queue.items
                }
                Err(why) => {
                    failed.push(format!("the download queue: {why}"));
                    vec![]
                }
            },
            Err(e) => {
                failed.push(format!("the download queue couldn't be read: {e}"));
                vec![]
            }
        };
        let mut records = VIDEOS.all().await?;
        let mut imported = 0usize;
        for dl in &items {
            match self.try_import_download(cfg, &mut records, dl, &mut failed, skipped).await {
                Ok(true) => imported += 1,
                Ok(false) => {}
                Err(e) => failed.push(format!("download {} wasn't imported: {e}", dl.id)),
            }
        }
        warned(&failed);
        problems.extend(failed);
        Ok(imported)
    }
}

/// The wanted video `dl` is: the one it was submitted as, or the one asked
/// for by exactly the `[id]` its file is tagged with.
fn match_download_record<'a>(
    records: &'a mut [VideoRecord],
    dl: &Download,
    fname: &str,
) -> Option<&'a mut VideoRecord> {
    let bid = bracket_id(fname);
    records.iter_mut().find(|r| {
        !r.is_owned()
            && (r.download_id.as_deref() == Some(dl.id.as_str())
                || dl.item_id.as_deref() == Some(r.id.as_str())
                || bid.as_deref().is_some_and(|b| r.asked_as.iter().any(|a| a == b)))
    })
}

fn refresh_title_from_filename(rec: &mut VideoRecord, fname: &str) {
    let placeholder = rec.title.starts_with("http://")
        || rec.title.starts_with("https://")
        || rec.asked_as.iter().any(|a| a == &rec.title);
    if placeholder {
        let clean = title_from_filename(fname);
        if !clean.is_empty() {
            rec.title = clean;
        }
    }
}

/// Puts the downloaded `src` in the library as `{channel}/{title}.{ext}`,
/// hardlinked or else copied, as the managers import (the downloader keeps
/// its file). A file already there is never replaced: the video is then
/// `{title} [{id}]`, and none is put there when that is taken too: that
/// name is its own, so it's here.
fn import_video_file(src: &Path, library_root: &str, rec: &VideoRecord) -> Result<Option<String>, PluginError> {
    use palantarr_file_ops::{FileOpsError, hardlink_or_copy};
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let folder = rec.channel.as_deref().map(sanitize_segment).filter(|s| !s.is_empty());
    let named = |name: &str| {
        let name = Some(sanitize_segment(name)).filter(|s| !s.is_empty()).unwrap_or_else(|| "video".into());
        match &folder {
            Some(ch) => format!("{ch}/{name}.{ext}"),
            None => format!("{name}.{ext}"),
        }
    };
    for rel in [named(&rec.title), named(&format!("{} [{}]", rec.title, rec.id))] {
        match hardlink_or_copy(src, &Path::new(library_root).join(&rel)) {
            Ok(_) => return Ok(Some(rel)),
            Err(FileOpsError::AlreadyExists { .. }) => {}
            Err(e) => return Err(PluginError::Upstream(format!("import of {} failed: {e}", src.display()))),
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DOWNLOADING, WANTED};

    #[test]
    fn a_download_is_matched_by_its_id_or_an_exact_bracket_id_only() {
        let wanted = |id: &str, asked: &str| VideoRecord {
            id: id.into(),
            title: id.into(),
            status: WANTED.into(),
            asked_as: vec![asked.into()],
            ..Default::default()
        };
        let mut records = vec![wanted("w21", "https://example.com/v/21"), wanted("abc", "abc123")];
        let dl = |id: &str| Download { id: id.into(), status: "completed".into(), ..Default::default() };
        assert!(match_download_record(&mut records, &dl("x"), "Clip [1].mp4").is_none(), "a short id isn't a suffix");
        assert!(match_download_record(&mut records, &dl("x"), "Clip [123].mp4").is_none());
        let exact = match_download_record(&mut records, &dl("x"), "Clip [abc123].mp4").map(|r| r.id.clone());
        assert_eq!(exact.as_deref(), Some("abc"));
        records[0].download_id = Some("dl-9".into());
        let by_id = match_download_record(&mut records, &dl("dl-9"), "anything.mp4").map(|r| r.id.clone());
        assert_eq!(by_id.as_deref(), Some("w21"));
    }

    #[tokio::test]
    async fn a_second_video_of_the_same_title_never_replaces_the_first() {
        let tmp = palantarr_sdk::testing::TempDir::new("videos-clash");
        let (lib, dl_dir) = (tmp.path().join("lib"), tmp.path().join("dl"));
        std::fs::create_dir_all(lib.join("Creator")).unwrap();
        std::fs::create_dir_all(&dl_dir).unwrap();
        std::fs::write(lib.join("Creator").join("Clip.webm"), b"first").unwrap();
        let incoming = dl_dir.join("Clip [v2].webm");
        std::fs::write(&incoming, b"second").unwrap();
        let cfg = VideosConfig { library_root: lib.to_string_lossy().into_owned(), ..Default::default() };
        let mut records = vec![VideoRecord {
            id: "v2".into(),
            title: "Clip".into(),
            channel: Some("Creator".into()),
            status: DOWNLOADING.into(),
            download_id: Some("dl-2".into()),
            ..Default::default()
        }];
        let dl = Download {
            id: "dl-2".into(),
            status: "completed".into(),
            path: Some(incoming.to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert!(Videos.try_import_download(&cfg, &mut records, &dl, &mut vec![], &mut vec![]).await.unwrap());
        assert_eq!(std::fs::read(lib.join("Creator").join("Clip.webm")).unwrap(), b"first");
        let placed = records[0].file_path.clone().unwrap();
        assert_ne!(placed, "Creator/Clip.webm");
        assert_eq!(std::fs::read(lib.join(&placed)).unwrap(), b"second");
    }
}
