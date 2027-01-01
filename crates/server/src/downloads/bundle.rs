//! All of an item's files at once, as one `.zip` that streams: from its
//! plugin, or from this device when it's kept here (see
//! [`crate::offline`]).

use std::{
    collections::{HashMap, HashSet},
    io,
    sync::Arc,
};

use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures::{StreamExt as _, TryStreamExt as _, stream, stream::BoxStream};
use palantarr_sdk::{MediaAsset, under_way::to_its_end};
use serde::Deserialize;
use tokio::sync::mpsc;

use super::{
    ItemPath, Purpose, ZipStream, authorized_assets, dedupe_filename, files,
    plugin_file::{PluginFile, Source},
    sanitize_filename, sent_on, size_of,
};
use crate::{
    api::{AppState, error},
    auth::User,
    grants::{AssetGrant, Granted},
    media_address::By,
    offline,
    registry::Plugin,
    users::{Can, ToDownloadMedia},
};

#[derive(Deserialize, Default)]
pub struct BundleQuery {
    #[serde(default)]
    pub roles: Option<String>,
    #[serde(default)]
    pub by: By,
}

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/bundle`
///
/// Streams a STORE-mode `.zip` archive of all matching item assets without
/// buffering the entire archive in memory.
pub async fn download_bundle(
    Can(user, _): Can<ToDownloadMedia>,
    State(s): State<AppState>,
    item: ItemPath,
    Query(q): Query<BundleQuery>,
) -> Response {
    bundled(&s, user, item, q.roles.as_deref(), Some(q.by)).await
}

/// The item's files of `roles` as a `.zip` for `user`: asked for `by` the
/// app's address, which may send it on, or here and nowhere else.
pub(super) async fn bundled(
    s: &AppState,
    user: User,
    Path((plugin_id, media_type, item_id)): ItemPath,
    roles: Option<&str>,
    by: Option<By>,
) -> Response {
    let item = (plugin_id.as_str(), media_type.as_str(), item_id.as_str());
    let (from, assets) = if let Some(kept) = offline::kept_assets(s, item.0, item.1, item.2) {
        if let Some(refused) = offline::refused(s, Purpose::Download) {
            return refused;
        }
        (From::Kept { plugin: plugin_id.clone(), media_type: media_type.clone(), item_id: item_id.clone() }, kept)
    } else {
        match authorized_assets(s, &user, item.0, item.1, item.2).await {
            Ok((plugin, assets)) => (From::Plugin(plugin), assets),
            Err(r) => return r,
        }
    };
    let mut assets = files(assets);
    if let Some(raw_roles) = roles {
        let wanted: HashSet<String> =
            raw_roles.split(',').map(|r| r.trim().to_ascii_lowercase()).filter(|r| !r.is_empty()).collect();
        if !wanted.is_empty() {
            assets.retain(|a| wanted.contains(a.role.as_str()));
        }
    }
    if assets.is_empty() {
        return error(StatusCode::NOT_FOUND, "no matching downloadable assets for this item");
    }
    if let (Some(by), From::Plugin(_)) = (by, &from) {
        let size = assets.iter().map(size_of).sum();
        let (plugin, media_type, item_id) = (plugin_id.clone(), media_type.clone(), item_id.clone());
        let what = Granted::Bundle { roles: roles.map(str::to_owned) };
        match sent_on(s, size, by, AssetGrant { user: user.clone(), plugin, media_type, item_id, what }).await {
            Ok(Some(answer)) | Err(answer) => return answer,
            Ok(None) => {}
        }
    }

    let bundle_name = format!("{}.zip", sanitize_filename(&format!("{media_type}-{item_id}"), "bundle"));
    crate::telemetry::audit(
        &user.id,
        "media.download_bundle",
        "item",
        &format!("{plugin_id}:{media_type}:{item_id}"),
        &format!("assets={}", assets.len()),
    );

    let (tx, rx) = mpsc::channel(4);
    let s = s.clone();
    tokio::spawn(async move {
        // Ended with no more said, it would be taken for whole.
        if let Err(why) = to_its_end(send_bundle(&tx, assets, from, s, user)).await {
            let _ = tx.send(Err(io::Error::other(why))).await;
        }
    });

    let zip_stream = stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|item| (item, rx)) });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, palantarr_sdk::plugin::attachment_disposition(&bundle_name))
        .header(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"))
        .body(Body::from_stream(crate::body::taken(zip_stream)))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Where an item's files are.
enum From {
    Plugin(Arc<Plugin>),
    /// On this device.
    Kept {
        plugin: String,
        media_type: String,
        item_id: String,
    },
}

impl From {
    /// The bytes of its file `asset_id`, for `user`; or why there are none.
    async fn open(
        &self,
        s: &AppState,
        user: &User,
        asset_id: String,
    ) -> Result<BoxStream<'static, io::Result<Bytes>>, String> {
        match self {
            From::Plugin(plugin) => {
                let source = Source {
                    http: s.registry.http().clone(),
                    grants: s.grants.clone(),
                    user: user.clone(),
                    plugin: plugin.clone(),
                    asset_id,
                };
                let file = PluginFile::open(source, None).await?;
                if !file.status().is_success() {
                    return Err(file.refusal().await.to_string());
                }
                Ok(file.into_stream().boxed())
            }
            From::Kept { plugin, media_type, item_id } => {
                let item = (plugin.as_str(), media_type.as_str(), item_id.as_str());
                let all = HeaderMap::new();
                // As a part: the bundle was audited, not each file of it.
                let kept = offline::kept_file(s, user, item, (&asset_id, None), &all, Purpose::Part).await;
                let kept = kept.filter(|r| r.status().is_success()).ok_or("no longer kept here")?;
                Ok(kept.into_body().into_data_stream().map_err(io::Error::other).boxed())
            }
        }
    }
}

/// Sends `assets`, held where `from` says, for `user`, down `tx` as a STORE-mode
/// `.zip`, one entry at a time; what couldn't be fetched is listed in a
/// `MISSING.txt` entry. Stops when the receiver goes.
async fn send_bundle(
    tx: &mpsc::Sender<io::Result<Bytes>>,
    assets: Vec<MediaAsset>,
    from: From,
    s: AppState,
    user: User,
) {
    let mut zip = ZipStream::default();
    let mut seen_names: HashMap<String, usize> = HashMap::new();
    // What couldn't be fetched, said in the bundle rather than left out
    // unnoticed.
    let mut missing: Vec<String> = Vec::new();

    for asset in assets {
        let label = sanitize_filename(&asset.filename, &asset.id);
        let mut file = match from.open(&s, &user, asset.id).await {
            Ok(file) => file,
            Err(e) => {
                missing.push(format!("{label}: {e}"));
                continue;
            }
        };

        let clean = dedupe_filename(label, &mut seen_names);
        if tx.send(Ok(Bytes::from(zip.begin(clean.into_bytes())))).await.is_err() {
            return;
        }
        let mut crc = crc32fast::Hasher::new();
        let mut size: u64 = 0;
        while let Some(chunk) = file.next().await {
            match chunk {
                Ok(chunk) => {
                    crc.update(&chunk);
                    size += chunk.len() as u64;
                    zip.wrote(chunk.len());
                    if tx.send(Ok(chunk)).await.is_err() {
                        return;
                    }
                }
                // Part of a file is already sent: the archive can't be
                // finished honestly, so the download fails.
                Err(e) => {
                    let _ = tx.send(Err(e)).await;
                    return;
                }
            }
        }
        if tx.send(Ok(Bytes::from(zip.end(crc.finalize(), size)))).await.is_err() {
            return;
        }
    }

    if !missing.is_empty() {
        let note = format!("These files couldn't be fetched:\n\n{}\n", missing.join("\n")).into_bytes();
        let name = dedupe_filename("MISSING.txt".into(), &mut seen_names);
        let mut parts = vec![zip.begin(name.into_bytes())];
        zip.wrote(note.len());
        let crc = crc32fast::hash(&note);
        let size = note.len() as u64;
        parts.push(note);
        parts.push(zip.end(crc, size));
        for part in parts {
            if tx.send(Ok(Bytes::from(part))).await.is_err() {
                return;
            }
        }
    }
    let _ = tx.send(Ok(Bytes::from(zip.finish()))).await;
}
