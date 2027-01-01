//! *Download my data* and *Bring it back*: all that's a user's here, as an
//! archive that needs no palantarr to read, and that archive taken back,
//! here or on another server. Only ever the caller's own.
//!
//! What's in it is said in one place each: the format ([`format`]), what's
//! gathered ([`take`]), how it's written ([`send`]), and copies of it kept
//! in storage of theirs ([`storage`]); then how one that
//! anyone may have written is read ([`archive`]) and brought back
//! ([`bring`]).

mod archive;
mod bring;
mod format;
mod parts;
mod send;
mod storage;
mod tables;
mod take;
mod titles;
mod upload;

use std::io::ErrorKind;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use palantarr_api::my_data::{BringLine, Brought, MyData, MyDataUpload};
use palantarr_sdk::under_way::to_its_end;
use serde::Deserialize;
use tokio::sync::{OwnedMutexGuard, mpsc};

pub(crate) use self::format::UNMATCHED;
use self::{
    archive::Archive,
    parts::LeaveOut,
    take::Taken,
    upload::{NotTaken, disk_failed},
};
pub use self::{
    storage::{Copies, run as tend},
    upload::Archives,
};
use crate::{
    api::{AppState, error},
    auth::User,
    plugin_store::store_failed,
    users::{Can, ToKeepSettings},
};

/// Where the parts of an archive are sent.
pub(crate) const UPLOAD: &str = "/api/v1/my-data/upload";
/// About what an entry's name and headers take in the archive.
const ENVELOPE: u64 = 300;

/// The routes, on the UI's port.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/my-data", get(summary))
        .route("/api/v1/my-data/archive", get(download))
        .route(UPLOAD, put(part).layer(DefaultBodyLimit::max(upload::PART_MAX)))
        .route("/api/v1/my-data/bring", post(bring_back))
        .route("/api/v1/my-data/match", post(look_again))
        .merge(storage::routes())
}

/// Refuses anyone but the user themselves: a plugin acting for them, or
/// nobody in particular.
#[allow(clippy::result_large_err)]
fn themselves(user: &User) -> Result<(), Response> {
    if user.is_anonymous() {
        return Err(error(StatusCode::FORBIDDEN, "nothing is kept for someone not signed in"));
    }
    match user.via {
        Some(_) => Err(error(StatusCode::FORBIDDEN, "only the user themselves may take or bring their data")),
        None => Ok(()),
    }
}

/// `GET /api/v1/my-data`: what's theirs here, and what isn't given and why.
async fn summary(user: User, State(s): State<AppState>) -> Response {
    if let Err(r) = themselves(&user) {
        return r;
    }
    let read = async {
        palantarr_store::Result::Ok((
            take::take(&s, &user, &LeaveOut::default()).await?,
            bring::waits(&s.store, &user).await?,
        ))
    };
    match read.await {
        Ok((t, waiting)) => {
            let may_bring = user.may("own_settings");
            Json(MyData { waiting, may_bring, ..summed(t) }).into_response()
        }
        Err(e) => store_failed(e),
    }
}

/// What `t` comes to.
fn summed(t: Taken) -> MyData {
    let records: usize = t.records.values().map(Vec::len).sum();
    let documents = t.held.iter().map(|h| h.documents.unsigned_abs()).sum::<u64>() + records as u64;
    let kept: u64 = t.held.iter().map(|h| h.bytes.unsigned_abs()).sum();
    let parts = parts::all(&t);
    MyData {
        parts,
        settings: t.settings.settings.len(),
        places: t.places.len(),
        tags: t.tags.len(),
        documents,
        files: t.files.0,
        bytes: kept + t.files.1 + ENVELOPE * (documents + t.files.0 + t.places.len() as u64),
        left_out: t.left_out,
        unasked: t.unasked,
        waiting: vec![],
        may_bring: false,
    }
}

#[derive(Deserialize)]
struct Wanted {
    #[serde(default)]
    leave_out: String,
}

/// `GET /api/v1/my-data/archive?leave_out=`: the archive, as it's written.
async fn download(user: User, State(s): State<AppState>, Query(q): Query<Wanted>) -> Response {
    if let Err(r) = themselves(&user) {
        return r;
    }
    let leave_out = LeaveOut::of(q.leave_out.split(',').map(str::to_owned));
    let taken = match take::take(&s, &user, &leave_out).await {
        Ok(taken) => taken,
        Err(e) => return store_failed(e),
    };
    crate::telemetry::audit(&user.id, "my_data.download", "user", &user.id, "");
    let name = format!("my-data-{}.zip", chrono::Utc::now().format("%Y-%m-%d"));
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(send::send(s, user, taken, tx));
    let headers = [
        (header::CONTENT_TYPE, "application/zip".to_owned()),
        (header::CONTENT_DISPOSITION, palantarr_sdk::plugin::attachment_disposition(&name)),
        (header::CACHE_CONTROL, "no-store".to_owned()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        // A proxy (nginx) passes it on as it comes.
        (HeaderName::from_static("x-accel-buffering"), "no".to_owned()),
    ];
    (headers, passing(rx)).into_response()
}

fn passing<E: std::error::Error + Send + Sync + 'static>(rx: mpsc::Receiver<Result<Bytes, E>>) -> Body {
    let lines = futures::stream::unfold(rx, |mut rx| async move { Some((rx.recv().await?, rx)) });
    Body::from_stream(crate::body::taken(lines))
}

#[derive(Deserialize)]
struct Part {
    at: u64,
    size: u64,
}

/// The user's turn with their archive, or that something has it.
#[allow(clippy::result_large_err)]
fn turn(s: &AppState, user: &User) -> Result<OwnedMutexGuard<()>, Response> {
    themselves(user)?;
    s.archives.turn(&user.id).ok_or_else(|| error(StatusCode::CONFLICT, "your data is being brought back already"))
}

/// `PUT /api/v1/my-data/upload?at=&size=`: the next part of an archive.
async fn part(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Query(q): Query<Part>,
    part: Bytes,
) -> Response {
    let _turn = match turn(&s, &user) {
        Ok(turn) => turn,
        Err(r) => return r,
    };
    match s.archives.add(&s.store, &user.id, (q.at, q.size), &part).await {
        Ok(got) => Json(MyDataUpload { got }).into_response(),
        Err(NotTaken::Elsewhere { got }) => {
            error(StatusCode::CONFLICT, format!("{got} bytes of it are here: go on from there, or begin again"))
        }
        Err(NotTaken::TooLarge) => error(StatusCode::PAYLOAD_TOO_LARGE, "it's larger than an archive may be"),
        Err(NotTaken::Failed(e)) => {
            let status = match e.kind() {
                ErrorKind::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
            error(status, disk_failed(&e, "it couldn't be kept: see the server log"))
        }
    }
}

/// `POST /api/v1/my-data/bring`: the archive sent, brought back; NDJSON, a
/// [`BringLine`] each.
async fn bring_back(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>) -> Response {
    let turn = match turn(&s, &user) {
        Ok(turn) => turn,
        Err(r) => return r,
    };
    if !s.archives.path(&s.store, &user.id).exists() {
        return error(StatusCode::NOT_FOUND, "send the archive first");
    }
    crate::telemetry::audit(&user.id, "my_data.bring", "user", &user.id, "");
    telling(turn, async move |tx| bring_sent(&s, &user, &tx).await)
}

/// Brings back the archive that's here for `user`.
async fn bring_sent(s: &AppState, user: &User, tx: &mpsc::Sender<BringLine>) -> Result<Brought, String> {
    let archive = match Archive::open(&s.archives.path(&s.store, &user.id)).await {
        Ok(archive) => archive,
        Err(e) => {
            s.archives.remove(&s.store, &user.id).await;
            return Err(e);
        }
    };
    // Kept if it stops: it's asked for again without being sent again.
    let brought = bring::bring(s, user, archive, tx).await?;
    s.archives.remove(&s.store, &user.id).await;
    Ok(brought)
}

/// `POST /api/v1/my-data/match`: looks again for what waits.
async fn look_again(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>) -> Response {
    let turn = match turn(&s, &user) {
        Ok(turn) => turn,
        Err(r) => return r,
    };
    telling(turn, async move |tx| bring::again(&s, &user, &tx).await)
}

/// Does `work` in a task of its own, which goes on if nobody reads, and
/// answers with its lines as they come.
fn telling<F>(turn: OwnedMutexGuard<()>, work: impl FnOnce(mpsc::Sender<BringLine>) -> F + Send + 'static) -> Response
where
    F: Future<Output = Result<Brought, String>> + Send + 'static,
{
    let (tx, mut lines) = mpsc::channel::<BringLine>(16);
    let (out, rx) = mpsc::channel::<Result<Bytes, std::convert::Infallible>>(16);
    tokio::spawn(async move {
        while let Some(line) = lines.recv().await {
            let mut bytes = serde_json::to_vec(&line).expect("a line of it is plain JSON");
            bytes.push(b'\n');
            if out.send(Ok(bytes.into())).await.is_err() {
                return;
            }
        }
    });
    tokio::spawn(async move {
        let done = to_its_end(async { work(tx.clone()).await }).await;
        let last = match done.unwrap_or_else(Err) {
            Ok(brought) => BringLine::Brought(brought),
            Err(error) => {
                tracing::warn!(%error, "my data: it wasn't all brought back");
                BringLine::Failed { error }
            }
        };
        drop(turn);
        let _ = tx.send(last).await;
    });
    let headers =
        [(header::CONTENT_TYPE, "application/x-ndjson"), (HeaderName::from_static("x-accel-buffering"), "no")];
    (headers, passing(rx)).into_response()
}
