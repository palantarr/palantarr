//! Storage of a user's own, as a plugin serves it (see
//! [`crate::OwnStorage`]).

use std::sync::Arc;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use futures::StreamExt as _;
use serde::Deserialize;
use tokio::sync::mpsc;

use super::routes::streamed;
use crate::{
    FileBytes, OwnStorage, StorageClosed, StorageLink, StorageOpened, StoredFiles,
    plugin::{Plugin, PluginError},
    stored_path_ok,
};

pub(super) fn routes<P: Plugin>() -> Router<Arc<P>> {
    Router::new()
        .route("/v1/own-storage", post(open::<P>))
        .route("/v1/own-storage/{id}", delete(close::<P>))
        .route("/v1/own-storage/{id}/files", get(files::<P>))
        .route("/v1/own-storage/{id}/file/{*path}", get(read::<P>).put(put::<P>).delete(remove::<P>))
}

fn of<P: Plugin>(p: &P) -> Result<&dyn OwnStorage, PluginError> {
    p.own_storage().ok_or(PluginError::Unsupported)
}

fn inside(path: &str) -> Result<(), PluginError> {
    if stored_path_ok(path) { Ok(()) } else { Err(PluginError::BadRequest(format!("{path:?} isn't a path in it"))) }
}

async fn open<P: Plugin>(
    State(p): State<Arc<P>>,
    Json(link): Json<StorageLink>,
) -> Result<Json<StorageOpened>, PluginError> {
    of(&*p)?.open(link).await.map(Json)
}

async fn close<P: Plugin>(State(p): State<Arc<P>>, Path(id): Path<String>) -> Result<Json<StorageClosed>, PluginError> {
    of(&*p)?.close(&id).await.map(Json)
}

#[derive(Deserialize)]
struct Listed {
    under: Option<String>,
    depth: Option<u32>,
}

async fn files<P: Plugin>(
    State(p): State<Arc<P>>,
    Path(id): Path<String>,
    Query(q): Query<Listed>,
) -> Result<Json<StoredFiles>, PluginError> {
    q.under.as_deref().map_or(Ok(()), inside)?;
    of(&*p)?.files(&id, q.under.as_deref(), q.depth).await.map(Json)
}

async fn put<P: Plugin>(
    State(p): State<Arc<P>>,
    Path((id, path)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Result<StatusCode, PluginError> {
    inside(&path)?;
    let size = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok());
    let size = size.ok_or_else(|| PluginError::BadRequest("say how long the file is".into()))?;
    let (tx, chunks) = mpsc::channel(2);
    // Ends with the call: nobody takes the chunks once it's answered.
    tokio::spawn(async move {
        let mut bytes = body.into_data_stream();
        while let Some(chunk) = bytes.next().await {
            if tx.send(chunk.map(|b| b.to_vec()).map_err(|e| e.to_string())).await.is_err() {
                return;
            }
        }
    });
    of(&*p)?.put(&id, &path, FileBytes { size, chunks }).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn read<P: Plugin>(State(p): State<Arc<P>>, Path((id, path)): Path<(String, String)>) -> Response {
    let read = async {
        inside(&path)?;
        of(&*p)?.get(&id, &path).await
    };
    read.await.map_or_else(IntoResponse::into_response, streamed)
}

async fn remove<P: Plugin>(
    State(p): State<Arc<P>>,
    Path((id, path)): Path<(String, String)>,
) -> Result<StatusCode, PluginError> {
    inside(&path)?;
    of(&*p)?.remove(&id, &path).await?;
    Ok(StatusCode::NO_CONTENT)
}
