//! What a media manager meets through a server, faked: a catalogue, an
//! indexer and a download client, for any media type.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use palantarr_sdk::{
    CatalogueLookup, CatalogueLookupRequest, CatalogueTitle, Download, DownloadSubmitRequest, IndexerSearchResponse,
    Manifest, OfferedCapability, Release,
    runtime::{self, Plugin, PluginError},
};
use serde_json::{Value, json};

/// The catalogue's titles, the indexer's releases, and what the client was
/// handed.
#[derive(Clone, Default)]
pub struct Feeds {
    pub titles: Vec<CatalogueTitle>,
    pub releases: Vec<Release>,
    pub submitted: Arc<Mutex<Vec<DownloadSubmitRequest>>>,
}

/// A usenet release called `title`.
pub fn release(title: &str) -> Release {
    Release {
        title: title.into(),
        protocol: "nzb".into(),
        size_bytes: 1,
        download_url: Some(format!("https://indexer.example/{title}.nzb")),
        ..Default::default()
    }
}

impl Feeds {
    /// The names of the releases handed to the client, in order.
    pub fn handed(&self) -> Vec<String> {
        self.submitted.lock().unwrap().iter().filter_map(|s| s.name.clone()).collect()
    }

    /// Waits until the client has been handed `n` releases; their names.
    pub async fn handed_at_least(&self, n: usize) -> Vec<String> {
        palantarr_sdk::testing::eventually(|| async { self.handed() }, |h| h.len() >= n).await
    }

    /// The client finished a download for `media_type` at `path` (a file or
    /// a folder), for no title in particular: emitted through the server.
    pub async fn finish(host: &runtime::Host, media_type: &str, path: &std::path::Path) {
        Feeds::finish_for(host, media_type, None, path).await;
    }

    /// [`Feeds::finish`], for the title `item_id` names, if any: the
    /// download is called by its path's last part.
    /// The event's id.
    pub async fn finish_for(
        host: &runtime::Host,
        media_type: &str,
        item_id: Option<&str>,
        path: &std::path::Path,
    ) -> String {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let done = Download {
            id: name.clone(),
            title: name,
            status: "completed".into(),
            media_type: Some(media_type.into()),
            item_id: item_id.map(Into::into),
            path: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        host.emit_event(&done.event(palantarr_sdk::events::DOWNLOAD_COMPLETED)).await.unwrap().id
    }

    /// The client gives up on `release`, handed for `item_id`: `kind` is
    /// `download.failed` or `download.stalled`, emitted through the server.
    pub async fn give_up(host: &runtime::Host, kind: &str, media_type: &str, item_id: &str, release: &str) {
        let gone = Download {
            id: release.into(),
            title: release.into(),
            status: "failed".into(),
            media_type: Some(media_type.into()),
            item_id: Some(item_id.into()),
            error: Some("can't unpack".into()),
            ..Default::default()
        };
        host.emit_event(&gone.event(kind)).await.unwrap();
    }
}

#[async_trait]
impl Plugin for Feeds {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "feeds".into(),
            name: "Feeds".into(),
            version: "0".into(),
            offers: vec![
                OfferedCapability::new("catalogue.lookup"),
                OfferedCapability::new("indexer.search"),
                OfferedCapability::new("download.submit").tag("nzb"),
            ],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        let bad = |e: serde_json::Error| PluginError::BadRequest(e.to_string());
        match capability {
            "catalogue.lookup" => {
                let asked: CatalogueLookupRequest = serde_json::from_value(payload).map_err(bad)?;
                let item = self.titles.iter().find(|t| asked.id.as_deref() == Some(t.id.as_str())).cloned();
                Ok(json!(CatalogueLookup { item }))
            }
            "indexer.search" => Ok(json!(IndexerSearchResponse { results: self.releases.clone() })),
            "download.submit" => {
                let asked: DownloadSubmitRequest = serde_json::from_value(payload).map_err(bad)?;
                let mut submitted = self.submitted.lock().unwrap();
                submitted.push(asked);
                Ok(json!({ "id": submitted.len().to_string() }))
            }
            _ => Err(PluginError::Unsupported),
        }
    }
}
