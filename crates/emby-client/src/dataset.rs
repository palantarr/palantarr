//! How many of each kind the server has.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_media_server::Gets;
use palantarr_sdk::integration::Datasets;
use palantarr_sdk::{DatasetRows, runtime::PluginError};
use serde_json::json;

use crate::{Client, Config, Server, upstream::ItemCounts};

#[async_trait]
impl<S: Server> Datasets for Client<S> {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "counts" {
            return Err(PluginError::Unsupported);
        }
        let counts: ItemCounts = self.get(c, "Items/Counts", &[]).await?;
        let pairs = [
            ("Movies", counts.movie_count),
            ("Series", counts.series_count),
            ("Episodes", counts.episode_count),
            ("Collections", counts.box_set_count),
            ("Albums", counts.album_count),
            ("Songs", counts.song_count),
            ("Books", counts.book_count),
        ];
        let rows = pairs
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(kind, count)| BTreeMap::from([("kind".into(), json!(kind)), ("count".into(), json!(count))]))
            .collect();
        Ok(DatasetRows { rows })
    }
}
