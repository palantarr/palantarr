//! A download after its import. An import links (or copies) a finished
//! download into the library, so the download keeps a second name in the
//! downloads folder. Once its import is whole, its client is asked to
//! remove it: then, if it isn't seeding ([`Download::seeding`], the
//! client's to say); else once its client says it's done seeding
//! ([`sweep`]). Its files go with it unless they're in the library.

use std::collections::BTreeSet;

use palantarr_sdk::{BrokerRequest, Download, DownloadQueue, DownloadRemoveRequest, runtime::PluginError, service};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{Collection, History, Keyed, catalogue::answered};

/// A download imported whole, kept on its client while it seeds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seeding {
    /// `<client>/<download>`.
    pub id: String,
    /// The plugin that reported it.
    pub client: String,
    /// The client's id for it.
    pub download: String,
    pub title: String,
    /// Whether its files go with it: not when they're in the library.
    pub delete_files: bool,
}

impl Keyed for Seeding {
    const COLLECTION: &'static str = "seeding";
    fn key(&self) -> &str {
        &self.id
    }
}

/// What becomes of finished download `d`, reported by plugin `client`,
/// once the manager of `media_type` has imported it whole: not seeding, its
/// client is asked to remove it; seeding, it's kept to be removed once it's
/// done ([`sweep`]). A removal that fails is said in `history`. Its files
/// go with it unless they're under `library_root`.
pub async fn settle(
    history: &History,
    media_type: &str,
    client: &str,
    d: &Download,
    library_root: &str,
) -> Result<(), PluginError> {
    let download = d.id.trim();
    if download.is_empty() {
        return Ok(());
    }
    let left = Seeding {
        id: format!("{client}/{download}"),
        client: client.to_owned(),
        download: download.to_owned(),
        title: d.title.clone(),
        delete_files: !d.path.as_deref().is_some_and(|p| in_library(p, library_root)),
    };
    if d.seeding {
        Collection::<Seeding>::default().put(&left).await
    } else {
        remove(history, media_type, &left).await;
        Ok(())
    }
}

/// Removes each download kept seeding ([`settle`]) whose client says it's
/// done; one its client no longer has is forgotten, one whose client can't
/// be asked kept. How many were removed.
pub async fn sweep(history: &History, media_type: &str) -> Result<usize, PluginError> {
    let kept = Collection::<Seeding>::default();
    let seeding = kept.list().await?;
    let clients: BTreeSet<&str> = seeding.iter().map(|s| s.client.as_str()).collect();
    let mut removed = 0;
    for client in clients {
        let has = match queue_of(client, media_type).await {
            Ok(has) => has,
            Err(why) => {
                tracing::warn!(client, %why, "seeding downloads not checked");
                continue;
            }
        };
        for s in seeding.iter().filter(|s| s.client == client) {
            let gone = match has.iter().find(|d| d.id == s.download) {
                Some(d) if d.seeding => false,
                Some(_) => {
                    let did = remove(history, media_type, s).await;
                    removed += usize::from(did);
                    did
                }
                None => true,
            };
            if gone {
                kept.delete(&s.id).await?;
            }
        }
    }
    Ok(removed)
}

/// Whether `path` (as the manager sees it) is under `library_root`.
fn in_library(path: &str, library_root: &str) -> bool {
    let root = library_root.trim();
    !root.is_empty() && palantarr_sdk::local_path(path.trim()).starts_with(palantarr_sdk::local_path(root))
}

/// What plugin `client` has (`queue`, as far as `media_type` reaches); why
/// not, it not answering.
async fn queue_of(client: &str, media_type: &str) -> Result<Vec<Download>, String> {
    let resp = answered(BrokerRequest::new(service::QUEUE).plugin(client).media_type(media_type)).await?;
    let answer = resp.answers.into_iter().find(|a| a.plugin == client).ok_or("no answer")?;
    let queue: DownloadQueue = serde_json::from_value(answer.payload).map_err(|e| format!("unreadable queue: {e}"))?;
    Ok(queue.items)
}

/// Asks `s`'s client to remove it: whether it did. Why not is said in
/// `history`.
async fn remove(history: &History, media_type: &str, s: &Seeding) -> bool {
    let req = DownloadRemoveRequest { id: s.download.clone(), delete_files: s.delete_files };
    let failed = match answered(
        BrokerRequest::new(service::DOWNLOAD_REMOVE).plugin(&s.client).media_type(media_type).payload(json!(req)),
    )
    .await
    {
        Ok(resp) if resp.answers.iter().any(|a| a.plugin == s.client) => return true,
        Ok(_) => "no answer".to_owned(),
        Err(why) => why,
    };
    history.record_failure(&s.title, format!("Couldn't remove {} from {}: {failed}", s.title, s.client)).await;
    false
}
