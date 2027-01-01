//! The files of a plugin's sets ([`SetFile`](crate::SetFile)) a
//! [`FakeServer`] holds or can fetch, as the real one: read only once held,
//! and held only once asked for.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;

use super::{FakeServer, Shared};
use crate::SetFileState;

#[derive(Default)]
pub(super) struct Files {
    /// By set and path: a file's bytes, and how much of it is there.
    files: BTreeMap<(String, String), (Vec<u8>, SetFileState)>,
    /// Whether every call is refused, the set not approved.
    unapproved: bool,
}

impl FakeServer {
    /// `bytes` can be fetched as the file at `path` of `set`: asked to,
    /// it's being fetched till [`Self::set_file_arrives`].
    pub fn set_file(&self, set: &str, path: &str, bytes: &[u8]) {
        let state = SetFileState { size: bytes.len() as u64, ..Default::default() };
        let at = (set.to_owned(), path.to_owned());
        self.shared.file_sets.lock().unwrap().files.insert(at, (bytes.to_vec(), state));
    }

    /// The file being fetched is held now, or `failed`.
    pub fn set_file_arrives(&self, set: &str, path: &str, failed: Option<&str>) {
        let mut files = self.shared.file_sets.lock().unwrap();
        let (_, state) = files.files.get_mut(&(set.to_owned(), path.to_owned())).expect("a file it can fetch");
        let held = failed.is_none();
        let got = if held { state.size } else { 0 };
        *state = SetFileState { held, got, size: state.size, fetching: false, failed: failed.map(str::to_owned) };
    }

    /// Whether every set's files are refused as not approved.
    pub fn refuse_file_sets(&self, refused: bool) {
        self.shared.file_sets.lock().unwrap().unapproved = refused;
    }
}

pub(super) fn routes() -> Router<Arc<Shared>> {
    Router::new()
        .route("/api/v1/file-sets/{set}/state/{*path}", get(state).post(fetch))
        .route("/api/v1/file-sets/{set}/files/{*path}", get(read))
}

type At = Path<(String, String)>;

fn refusal(status: StatusCode, why: &str) -> Response {
    (status, Json(json!({ "error": why }))).into_response()
}

/// `then` with the file at `at`, unless it's refused or there's none.
fn with(s: &Shared, at: &(String, String), then: impl FnOnce(&[u8], &mut SetFileState) -> Response) -> Response {
    let mut files = s.file_sets.lock().unwrap();
    if files.unapproved {
        let body = json!({ "error": "an admin approves it first", "permission": format!("fetches.{}", at.0) });
        return (StatusCode::FORBIDDEN, Json(body)).into_response();
    }
    match files.files.get_mut(at) {
        Some((bytes, state)) => then(bytes, state),
        None => refusal(StatusCode::NOT_FOUND, "it declares no such file"),
    }
}

async fn state(State(s): State<Arc<Shared>>, Path(at): At) -> Response {
    with(&s, &at, |_, state| Json(state.clone()).into_response())
}

async fn fetch(State(s): State<Arc<Shared>>, Path(at): At) -> Response {
    with(&s, &at, |_, state| {
        if !state.held {
            *state = SetFileState { fetching: true, size: state.size, ..Default::default() };
        }
        Json(state.clone()).into_response()
    })
}

async fn read(State(s): State<Arc<Shared>>, Path(at): At, headers: HeaderMap) -> Response {
    with(&s, &at, |bytes, state| {
        if !state.held {
            return refusal(StatusCode::NOT_FOUND, "it isn't here yet");
        }
        let asked = headers.get(header::RANGE).and_then(|r| r.to_str().ok()?.strip_prefix("bytes=")?.split_once('-'));
        let Some((Ok(from), Ok(to))) = asked.map(|(from, to)| (from.parse::<usize>(), to.parse::<usize>())) else {
            return bytes.to_vec().into_response();
        };
        if from >= bytes.len() {
            return refusal(StatusCode::RANGE_NOT_SATISFIABLE, "past its end");
        }
        (StatusCode::PARTIAL_CONTENT, bytes[from..bytes.len().min(to + 1)].to_vec()).into_response()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostError;

    #[tokio::test]
    async fn a_file_is_fetched_once_asked_for_and_read_once_held() {
        let server = FakeServer::start().await;
        let host = server.host();
        // A whole number of parts, and one with an end of its own.
        for size in [8 << 20, (8 << 20) + 3] {
            let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            server.set_file("cores", "a/b.data", &bytes);
            assert_eq!(host.set_file("cores", "a/b.data").await.unwrap(), None);
            let asked = host.set_file_state("cores", "a/b.data").await.unwrap();
            assert!(!asked.fetching && !asked.held, "asking fetches nothing: {asked:?}");
            assert!(host.fetch_set_file("cores", "a/b.data").await.unwrap().fetching);
            server.set_file_arrives("cores", "a/b.data", None);
            assert!(host.set_file_state("cores", "a/b.data").await.unwrap().held);
            assert!(host.set_file("cores", "a/b.data").await.unwrap().unwrap() == bytes);
        }
    }

    #[tokio::test]
    async fn a_file_not_approved_is_refused_naming_the_approval() {
        let server = FakeServer::start().await;
        server.set_file("cores", "a", b"a");
        server.refuse_file_sets(true);
        let refused = server.host().fetch_set_file("cores", "a").await.unwrap_err();
        assert!(matches!(refused, HostError::PermissionDenied { permission, .. } if permission == "fetches.cores"));
    }
}
