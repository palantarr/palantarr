//! A cover for each video that has none ([`coverless`]).

use palantarr_manager::coverless::{self, Coverless, Covers};
use palantarr_sdk::{ArtworkRole, runtime::PluginError};

use crate::{ART, ID, VIDEOS, VideoRecord, Videos, VideosConfig};

impl Videos {
    /// Asks the artwork sources for a cover of each video with a file and
    /// none, or one taken from that: what's found is the video's. What stopped one is in `skipped`:
    /// the scan itself went well.
    pub(crate) async fn find_covers(
        &self,
        cfg: &VideosConfig,
        skipped: &mut Vec<String>,
    ) -> Result<Covers, PluginError> {
        let owned = VIDEOS.all().await?.into_iter().filter(VideoRecord::is_owned);
        let owned = owned.filter_map(|v| {
            let file = v.file_path?;
            let (dir, wanted) = ART.wanted(ArtworkRole::Cover, &file)?;
            Some(Coverless { id: v.id, title: v.title, external_ids: v.external_ids, file, dir, wanted, art: v.art })
        });
        let mut asking = coverless::ask(ID, &cfg.media_type, &cfg.library_root, owned.collect()).await?;
        while let Some(asked) = asking.next().await {
            let asked = asked?;
            for problem in asked.problems {
                tracing::warn!(plugin = ID, video = %asked.title, "{problem}");
                skipped.push(format!("{}: {problem}", asked.title));
            }
            if let (Some(art), Some(video)) = (asked.art, self.find_record(&asked.id).await?) {
                let video = VideoRecord { art: Some(art), updated_at: chrono::Utc::now(), ..video };
                VIDEOS.keep(&video.id, &video).await?;
            }
        }
        Ok(asking.covers())
    }
}
