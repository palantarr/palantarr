//! The users' files a [`FakeServer`] keeps, as the real one: whole and as
//! their digest says before they're held, and held before a document names
//! them. And its calls cut off, as a server that stops at a bad moment.

use std::sync::Arc;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};

use super::{FakeServer, Reach, Shared, failed_write};
use crate::{USER_FILE_MAX_BYTES, USER_FILE_PART_BYTES, UserFile, UserFileState};

/// When a [`FakeServer`]'s calls are cut off, and what's still done of the
/// one they're cut off at.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CutOff {
    /// How many more calls are answered; unset, all are.
    left: Option<usize>,
    done: bool,
}

impl FakeServer {
    /// The file `sha256` kept for `user`, once it's held.
    pub fn user_file(&self, user: &str, sha256: &str) -> Option<Vec<u8>> {
        let files = self.shared.files.lock().unwrap();
        files.get(&(user.to_owned(), sha256.to_owned())).filter(|bytes| digest(bytes) == sha256).cloned()
    }

    /// Forgets the file `sha256` kept for `user`.
    pub fn lose_user_file(&self, user: &str, sha256: &str) {
        self.shared.files.lock().unwrap().remove(&(user.to_owned(), sha256.to_owned()));
    }

    /// Answers `calls` more calls, of any kind, then fails each; `None`,
    /// answers them all. The first it fails has been `done` all the same,
    /// its answer lost, or it hasn't.
    pub fn cut_off_after(&self, calls: Option<usize>, done: bool) {
        *self.shared.cut_off.lock().unwrap() = CutOff { left: calls, done };
    }
}

pub(super) async fn cut_off(State(s): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let (answered, done) = {
        let mut cut = s.cut_off.lock().unwrap();
        match cut.left {
            Some(0) => (false, std::mem::take(&mut cut.done)),
            left => {
                cut.left = left.map(|n| n - 1);
                (true, true)
            }
        }
    };
    if answered {
        return next.run(request).await;
    }
    if done {
        let _ = next.run(request).await;
    }
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "cut off" }))).into_response()
}

pub(super) fn routes() -> Router<Arc<Shared>> {
    Router::new()
        .route("/api/v1/files/{scope}/{sha256}", get(read).put(add))
        .route("/api/v1/files/{scope}/{sha256}/state", get(state))
        .route("/api/v1/files/users/{user}/{sha256}", get(read).put(add))
        .route("/api/v1/files/users/{user}/{sha256}/state", get(state))
        .layer(DefaultBodyLimit::max(USER_FILE_PART_BYTES))
}

/// Why a document isn't written: it names a file that isn't held.
pub(super) fn not_held(s: &Shared, owner: &str, document: &serde_json::Value) -> Option<Response> {
    let file = UserFile::named_in(&document.to_string())?;
    let files = s.files.lock().unwrap();
    let held = files.get(&(owner.to_owned(), file.sha256.clone())).is_some_and(|b| digest(b) == file.sha256);
    (!held).then(|| refusal(StatusCode::UNPROCESSABLE_ENTITY, "the file isn't here: send its bytes first"))
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn refusal(status: StatusCode, why: &str) -> Response {
    (status, Json(json!({ "error": why }))).into_response()
}

fn stands(bytes: &[u8], sha256: &str) -> Response {
    Json(UserFileState { held: digest(bytes) == sha256, got: bytes.len() as u64 }).into_response()
}

#[derive(serde::Deserialize)]
struct Asked {
    #[serde(default)]
    size: u64,
    #[serde(default)]
    at: u64,
    #[serde(default)]
    from: u64,
    #[serde(default)]
    len: u64,
}

/// The digest a call names, whatever else its path does.
#[derive(serde::Deserialize)]
struct Named {
    sha256: String,
}

async fn state(State(s): State<Arc<Shared>>, r: Reach, Path(Named { sha256 }): Path<Named>) -> Response {
    match s.files.lock().unwrap().get(&(r.owner, sha256.clone())) {
        Some(bytes) => stands(bytes, &sha256),
        None => Json(UserFileState::default()).into_response(),
    }
}

async fn read(
    State(s): State<Arc<Shared>>,
    r: Reach,
    Path(Named { sha256 }): Path<Named>,
    Query(q): Query<Asked>,
) -> Response {
    let files = s.files.lock().unwrap();
    let Some(bytes) = files.get(&(r.owner, sha256.clone())).filter(|b| digest(b) == sha256) else {
        return refusal(StatusCode::NOT_FOUND, "no such file");
    };
    let at = |n: u64| usize::try_from(n).unwrap().min(bytes.len());
    bytes[at(q.from)..at(q.from + q.len)].to_vec().into_response()
}

async fn add(
    State(s): State<Arc<Shared>>,
    r: Reach,
    Path(Named { sha256 }): Path<Named>,
    Query(q): Query<Asked>,
    part: Bytes,
) -> Response {
    if let Some(failed) = failed_write(&s, "files") {
        return failed;
    }
    if q.size > USER_FILE_MAX_BYTES {
        return refusal(StatusCode::PAYLOAD_TOO_LARGE, "too large");
    }
    let at = (r.owner, sha256.clone());
    let mut files = s.files.lock().unwrap();
    let bytes = files.entry(at.clone()).or_default();
    if bytes.len() as u64 == q.at && digest(bytes) != sha256 {
        bytes.extend(&part);
        if bytes.len() as u64 >= q.size && digest(bytes) != sha256 {
            files.remove(&at);
            return refusal(StatusCode::UNPROCESSABLE_ENTITY, "not the file's bytes");
        }
    }
    stands(bytes, &sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{UserFileRefused, runtime::Expect};

    #[tokio::test]
    async fn a_users_file_is_held_once_whole_and_named_only_then() {
        let server = FakeServer::start().await;
        let ada = server.host().store_of("ada");
        let file = UserFile { sha256: digest(b"a save"), size: 6 };
        let named = json!({ "file": file });
        assert!(ada.put("files", "a", &named, Expect::Any).await.is_err(), "its bytes come first");
        let got = |held, got| Ok(UserFileState { held, got });
        assert_eq!(ada.put_file_part(&file, 0, b"a s").await.unwrap(), got(false, 3));
        assert_eq!(ada.put_file_part(&file, 0, b"a s").await.unwrap(), got(false, 3));
        assert_eq!(ada.file_part(&file.sha256, 0, 6).await.unwrap(), None);
        assert_eq!(ada.put_file_part(&file, 3, b"ale").await.unwrap(), Err(UserFileRefused::Differs));
        assert_eq!(ada.put_file_part(&file, 0, b"a save").await.unwrap(), got(true, 6));
        assert_eq!(ada.file_part(&file.sha256, 2, 100).await.unwrap().unwrap(), b"save");
        assert_eq!(ada.put("files", "a", &named, Expect::Any).await.unwrap(), Ok(1));
        assert!(server.host().store_of("bo").file_part(&file.sha256, 0, 1).await.unwrap().is_none());
        assert!(server.host().store().file_state(&file).await.is_err(), "not the plugin's own");
        server.lose_user_file("ada", &file.sha256);
        assert_eq!((server.user_file("ada", &file.sha256), ada.file_state(&file).await.unwrap().held), (None, false));
    }

    #[tokio::test]
    async fn calls_are_cut_off_before_or_after_they_are_done() {
        let server = FakeServer::start().await;
        let store = server.host().store();
        // Its first call registers it.
        assert!(store.get::<u8>("c", "none").await.unwrap().is_none());
        for done in [false, true] {
            server.cut_off_after(Some(1), done);
            let key = format!("{done}");
            assert!(store.get::<u8>("c", &key).await.unwrap().is_none());
            assert!(store.put("c", &key, &1u8, Expect::Any).await.is_err());
            assert!(store.get::<u8>("c", &key).await.is_err());
            server.cut_off_after(None, false);
            assert_eq!(store.get::<u8>("c", &key).await.unwrap().is_some(), done);
        }
    }
}
