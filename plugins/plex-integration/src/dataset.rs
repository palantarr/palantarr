//! The Plex library dataset.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_media_server::Gets;
use palantarr_sdk::integration::Datasets;
use palantarr_sdk::{DatasetRows, runtime::PluginError};
use serde_json::json;

use crate::{
    Config, Plex,
    upstream::{Envelope, MetadataList, Sections},
};

#[async_trait]
impl Datasets for Plex {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "sections" {
            return Err(PluginError::Unsupported);
        }
        let sections: Envelope<Sections> = self.get(c, "library/sections", &[]).await?;
        let mut rows = Vec::new();
        for dir in sections.container.directories {
            let list: Envelope<MetadataList> = self
                .get(
                    c,
                    &format!("library/sections/{}/all", dir.key),
                    &[("X-Plex-Container-Start", "0".into()), ("X-Plex-Container-Size", "0".into())],
                )
                .await?;
            let count =
                list.container.total_size.or(list.container.size).unwrap_or(list.container.metadata.len() as i64);
            let title = if dir.title.is_empty() { format!("Section {}", dir.key) } else { dir.title };
            rows.push(BTreeMap::from([
                ("section".into(), json!(title)),
                ("kind".into(), json!(dir.kind)),
                ("items".into(), json!(count)),
            ]));
        }
        Ok(DatasetRows { rows })
    }
}
