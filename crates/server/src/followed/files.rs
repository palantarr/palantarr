//! Files kept for the device's user, going with the documents that name
//! them ([`crate::user_files`]): to the server followed before a document
//! is, and from it before one is written here, so neither side ever has a
//! document whose bytes it could still get. A part at a time, gone on with
//! from where either side had got to.
//!
//! Only the user signed in there is asked for, by a document of theirs: a
//! file is kept there for them and one plugin, and isn't there to anyone
//! else.

use palantarr_sdk::{UserFile, UserFileState, http::encode_component as enc};
use palantarr_store::{plugin_data::Scope, sync::Change};
use reqwest::{Method, StatusCode, header};

use crate::{
    api::AppState,
    body::{self, PLUGIN_ERROR_MAX},
    follow::{Follow, stored},
};

/// The part sent or asked for at a time: within what a proxy takes unless
/// it's told to take more, and what a slow line moves in one call's time.
const PART: u64 = 1 << 20;

/// What became of a file sent or asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Moved {
    /// Both sides have it.
    Held,
    /// It can't be, for now, and why: the rest goes on.
    Not(String),
}

/// The file `c` names, if its collection's documents do: as `plugin` said
/// here, or, one never registered here, as the document looks.
pub(crate) fn named(s: &AppState, c: &Change) -> Option<UserFile> {
    let declared = s.registry.user_collection(&c.plugin, &c.collection).is_none_or(|d| d.files);
    c.body.as_deref().filter(|_| declared).and_then(UserFile::named_in)
}

fn at(plugin: &str, file: &UserFile) -> String {
    format!("/api/v1/sync/files/{}/{}", enc(plugin), file.sha256)
}

/// Sends `file`, kept here for `plugin`. An error: the server can't be
/// reached, or storage failed.
pub(crate) async fn send(s: &AppState, f: &Follow, plugin: &str, file: &UserFile) -> Result<Moved, String> {
    let (scope, path) = (Scope { plugin, owner: &f.owner }, at(plugin, file));
    let mut r = f.send(f.call(Method::GET, &format!("{path}/state?size={}", file.size))).await?;
    let mut got = None;
    loop {
        if !r.status().is_success() {
            return not(f, r).await;
        }
        let state: UserFileState = body::json(r, PLUGIN_ERROR_MAX).await.map_err(|e| format!("{}: {e}", f.server))?;
        if state.held {
            return Ok(Moved::Held);
        }
        if got.replace(state.got) == Some(state.got) {
            return Ok(Moved::Not(format!("{} takes no more of the file {}", f.server, file.sha256)));
        }
        let part = s.store.user_file_part(scope, &file.sha256, state.got, PART).await.map_err(stored)?;
        let Some(part) = part else {
            return Ok(Moved::Not(format!("the file {} isn't on this device to send", file.sha256)));
        };
        let to = format!("{path}?size={}&at={}", file.size, state.got);
        r = f
            .send(f.call(Method::PUT, &to).header(header::CONTENT_TYPE, "application/octet-stream").body(part))
            .await?;
    }
}

/// Fetches `file` for `plugin`, to be kept here.
pub(crate) async fn fetch(s: &AppState, f: &Follow, plugin: &str, file: &UserFile) -> Result<Moved, String> {
    let scope = Scope { plugin, owner: &f.owner };
    let mut state = s.store.user_file_state(scope, file).await.map_err(stored)?;
    while !state.held {
        let part = format!("{}?from={}&len={PART}", at(plugin, file), state.got);
        let r = f.send(f.call(Method::GET, &part)).await?;
        if !r.status().is_success() {
            return not(f, r).await;
        }
        let part = body::read(r, PART as usize).await.map_err(|e| format!("{}: {e}", f.server))?;
        let before = state.got;
        state = match s.store.add_to_user_file(scope, file, before, part).await.map_err(stored)? {
            Ok(state) => state,
            Err(why) => return Ok(Moved::Not(format!("the file {} from {}: {why}", file.sha256, f.server))),
        };
        if !state.held && state.got <= before {
            return Ok(Moved::Not(format!("{} has only a part of the file {}", f.server, file.sha256)));
        }
    }
    Ok(Moved::Held)
}

/// Fetches the files documents here name that aren't here: those that
/// couldn't be when the document came. It says nothing of one that still
/// can't: that was logged then, and its plugin finds it missing.
pub(crate) async fn fetch_missing(s: &AppState, f: &Follow) -> Result<(), String> {
    for (plugin, collection) in s.registry.file_collections() {
        let scope = Scope { plugin: &plugin, owner: &f.owner };
        for file in s.store.files_not_held(scope, &collection).await.map_err(stored)? {
            if let Moved::Not(why) = fetch(s, f, &plugin, &file).await? {
                tracing::debug!(%plugin, %why, "following: a file still can't be fetched");
            }
        }
    }
    Ok(())
}

/// Why `r` is no part of a file: an answer that may be another soon is an
/// error, so the pass stops and tries again.
async fn not(f: &Follow, r: reqwest::Response) -> Result<Moved, String> {
    let status = r.status();
    let why = format!("{} didn't move a file: {}", f.server, body::refusal(r).await);
    let soon = status.is_server_error() && status != StatusCode::INSUFFICIENT_STORAGE
        || matches!(status.as_u16(), 408 | 425 | 429);
    if soon { Err(why) } else { Ok(Moved::Not(why)) }
}
