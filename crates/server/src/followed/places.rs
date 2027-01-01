//! Where the device's user got to in an item of the server followed's:
//! kept here first, as a document of theirs (see [`crate::places`]), then
//! sent on; with the server out of reach it waits in the change log, as
//! any document written here does, and goes with a pass ([`send`]). That
//! server says which place stands when it was reached on both sides, so
//! nothing is judged by this device's clock.
//!
//! Whose each is, is in it: the user signed in there as it was reached.
//! Signed in there as someone else since, it's neither answered nor sent
//! until they're back.

use std::{collections::BTreeMap, sync::Mutex, time::Duration};

use axum::{
    Json,
    body::Body,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use palantarr_api::{MergedProgress, PlaceReached, ProgressWriteResult, RefusedPlace};
use palantarr_sdk::{DOC_MAX_BYTES, FromPlugin, ProgressItem, ProgressUpdate, sync::Locked as _};
use palantarr_store::{
    StoreError,
    sync::{Base, Change},
};

use super::{
    pass::{json, needs, path_of},
    passed,
};
use crate::{
    api::{AppState, error},
    body::PLUGIN_ANSWER_MAX,
    follow::{Follow, NoAnswer, Waits, followed, stored, waiting},
    offline::ItemKey,
    places::{PLACES, Place, key, stored as last},
    plugin_store::store_failed,
};

/// How long a viewer waits for the server, when what's here would do.
const WAIT: Duration = Duration::from_secs(5);

/// A place refused as it was at `version`, whose it is and what's said of it.
struct Refusal {
    version: i64,
    user: String,
    said: RefusedPlace,
}

/// The places the server refused, until they're tried again: by plugin and
/// key.
#[derive(Default)]
pub(crate) struct Refusals(Mutex<BTreeMap<(String, String), Refusal>>);

impl Refusals {
    /// They're tried again by the next pass.
    pub fn again(&self) {
        self.0.locked().clear();
    }

    /// Those of `user`'s, to be shown.
    pub fn shown(&self, user: Option<&str>) -> Vec<RefusedPlace> {
        let all = self.0.locked();
        all.values().filter(|r| Some(r.user.as_str()) == user).map(|r| r.said.clone()).collect()
    }

    fn at(c: &Change) -> (String, String) {
        (c.plugin.clone(), c.key.clone())
    }

    fn has(&self, c: &Change) -> bool {
        self.0.locked().get(&Self::at(c)).is_some_and(|r| r.version == c.version)
    }

    fn note(&self, c: &Change, place: &Place, error: String) {
        tracing::warn!(plugin = %c.plugin, item = %place.update.item_id, %error, "the server refused a place reached here");
        let said = RefusedPlace {
            plugin: c.plugin.clone(),
            media_type: place.update.media_type.clone(),
            item_id: place.update.item_id.clone(),
            error,
        };
        self.0.locked().insert(Self::at(c), Refusal { version: c.version, user: place.user.clone(), said });
    }

    fn forget(&self, c: &Change) {
        self.0.locked().remove(&Self::at(c));
    }
}

/// Whether the place `c`, changed here, is to be sent now: `user`'s, who's
/// signed in there, and not refused as it is.
pub(crate) fn waits(f: &Follow, c: &Change, base: Option<Base>) -> Waits {
    let Some(place) = Place::of(c).filter(|p| !p.user.is_empty()) else { return Waits::No };
    if f.screens().user().as_ref() != Some(&place.user) || f.refusals().has(c) {
        return Waits::Held;
    }
    Waits::Yes(base)
}

/// What became of a place sent.
pub(crate) enum Sent {
    /// The server has it, or one reached later, taken here in its place.
    Settled(ProgressWriteResult),
    /// It won't take it.
    Refused(StatusCode, String),
    /// It couldn't just now.
    Failed(String),
}

/// Sends the place `c` left: an error, the server gave no answer, or it
/// couldn't be noted here.
pub(crate) async fn send(s: &AppState, f: &Follow, c: &Change) -> Result<Sent, String> {
    let Some(place) = Place::of(c) else { return Ok(Sent::Settled(ProgressWriteResult::default())) };
    let of = ItemKey::new(&c.plugin, &place.update.media_type, &place.update.item_id);
    let update = ProgressUpdate { reached_at: Some(c.written_at), ..place.update.clone() };
    let reached = PlaceReached { update, sent_at: Some(Utc::now()), user: Some(place.user.clone()) };
    let r = f.send(f.call(Method::PUT, &of.place()).json(&reached)).await?;
    let status = r.status();
    if !status.is_success() {
        let why = crate::body::refusal(r).await.to_string();
        // Late or too many isn't no.
        if status.is_client_error() && !matches!(status.as_u16(), 408 | 409 | 425 | 429) {
            f.refusals().note(c, &place, why.clone());
            return Ok(Sent::Refused(status, why));
        }
        return Ok(Sent::Failed(format!("{} couldn't take a place: {why}", f.server)));
    }
    let result: ProgressWriteResult =
        crate::body::json(r, PLUGIN_ANSWER_MAX).await.map_err(|e| format!("{}: {e}", f.server))?;
    f.refusals().forget(c);
    match result.later.clone() {
        Some(stands) => {
            passed::note(s, f, c, Place::from_item(&place.user, stands.clone())).await?;
            take(s, f, &of, &place.user, stands, c.version).await?;
        }
        None => {
            // The server's own copy, as it dated it, is the next pull's.
            let base = Base { local: c.version, remote: 0 };
            s.store.set_sync_base(followed(f, c), Some(base)).await.map_err(stored)?;
        }
    }
    Ok(Sent::Settled(result))
}

/// Keeps `item`, the server's word on where `user` got to in `of`, over
/// version `over` here, as in step; one saved here meanwhile stays.
async fn take(s: &AppState, f: &Follow, of: &ItemKey, user: &str, item: ProgressItem, over: i64) -> Result<(), String> {
    let at = item.last_at.unwrap_or_else(Utc::now);
    let place = Place::from_item(user, item);
    let key = place.key();
    let doc = palantarr_store::sync::Followed {
        server: &f.server,
        scope: palantarr_store::plugin_data::Scope { plugin: &of.plugin, owner: &f.owner },
        collection: PLACES,
        key: &key,
    };
    let text = place.text().map_err(stored)?;
    let taken = s.store.put_text(doc.scope, PLACES, &key, &text, at, Some(over)).await.map_err(stored)?;
    let Ok(local) = taken else { return Ok(()) };
    s.store.set_sync_base(doc, Some(Base { local, remote: 0 })).await.map_err(stored)
}

/// Answers a call for the place in `of`: reads it, or saves the one in
/// `body`.
pub(super) async fn answer(
    s: &AppState,
    f: &Follow,
    of: &ItemKey,
    (method, uri): (&Method, &Uri),
    body: Body,
) -> Response {
    let Some(user) = f.screens().seen(f).await.and_then(|seen| seen.user.clone()) else {
        let why = "who's signed in there isn't known yet".to_owned();
        return needs(f, method, &NoAnswer::Unreached { why, sent: false });
    };
    if *method == Method::GET {
        return read(s, f, of, &user.id, uri).await;
    }
    let Ok(body) = axum::body::to_bytes(body, DOC_MAX_BYTES).await else {
        return error(StatusCode::PAYLOAD_TOO_LARGE, format!("over {DOC_MAX_BYTES} bytes, or cut short"));
    };
    match serde_json::from_slice::<ProgressUpdate>(&body) {
        Ok(update) => save(s, f, of, &user.id, update).await,
        Err(e) => error(StatusCode::UNPROCESSABLE_ENTITY, format!("not a place: {e}")),
    }
}

/// Keeps the place here, then sends it: only the server refusing it, or
/// it not being kept, is said.
async fn save(s: &AppState, f: &Follow, of: &ItemKey, user: &str, update: ProgressUpdate) -> Response {
    if let Some(problem) = update.problems() {
        return error(StatusCode::BAD_REQUEST, problem);
    }
    let update = ProgressUpdate { media_type: of.media_type.clone(), item_id: of.item_id.clone(), ..update };
    let place = Place::new(user, update);
    let scope = palantarr_store::plugin_data::Scope { plugin: &of.plugin, owner: &f.owner };
    let key = place.key();
    let kept = async {
        let _ = s.store.put_text(scope, PLACES, &key, &place.text()?, Utc::now(), None).await?;
        last(&s.store, scope.plugin, scope.owner, &key).await
    };
    let c = match kept.await {
        Ok(Some(c)) => c,
        Ok(None) => return store_failed(StoreError::File("a place just kept isn't there".into())),
        Err(e) => return store_failed(e),
    };
    match tokio::time::timeout(WAIT, send(s, f, &c)).await {
        Ok(Ok(Sent::Settled(result))) => Json(result).into_response(),
        Ok(Ok(Sent::Refused(status, why))) => error(status, why),
        Ok(Ok(Sent::Failed(why)) | Err(why)) => {
            tracing::info!(error = %why, "a place is kept here, to go once the server takes it");
            Json(ProgressWriteResult::default()).into_response()
        }
        Err(_) => {
            tracing::info!(server = %f.server, "a place is kept here: the server didn't answer in time");
            Json(ProgressWriteResult::default()).into_response()
        }
    }
}

/// Where `user` got to in `of`: the server's word, once what waits here
/// went; out of its reach, what's here.
async fn read(s: &AppState, f: &Follow, of: &ItemKey, user: &str, uri: &Uri) -> Response {
    let here = match last(&s.store, &of.plugin, &f.owner, &key(user, &of.media_type, &of.item_id)).await {
        Ok(here) => here,
        Err(e) => return store_failed(e),
    };
    let known = known(f, of, user, here.as_ref());
    let (waited, reachable) = sent_first(s, f, here.as_ref()).await;
    let answer = match reachable {
        true => asked(f, uri, known.is_some()).await,
        false => Err(NoAnswer::late()),
    };
    match (answer, known) {
        (Ok(r), known) if r.status().is_success() => {
            theirs(s, f, of, user, r, known.flatten().filter(|_| waited)).await
        }
        (Ok(r), _) => json(f, &Method::GET, r).await,
        (Err(e), Some(known)) => {
            tracing::debug!(error = %e.said(&f.server), "a place answered from here");
            Json(MergedProgress { items: known.into_iter().collect(), failures: vec![] }).into_response()
        }
        (Err(e), None) => needs(f, &Method::GET, &e),
    }
}

/// What can be said here of where `user` got to in `of`: the later of the
/// place `here` and the one it was kept with, if any; none, only the
/// server can say (it isn't kept, nor was a place in it).
fn known(f: &Follow, of: &ItemKey, user: &str, here: Option<&Change>) -> Option<Option<FromPlugin<ProgressItem>>> {
    let as_kept = f.offline().and_then(|o| o.place_as_kept(of, user));
    let here = here.and_then(|c| Place::of(c).map(|p| p.shown(c.written_at)));
    if as_kept.is_none() && here.is_none() {
        return None;
    }
    let latest = here.into_iter().chain(as_kept.flatten()).max_by_key(|i| i.last_at);
    Some(latest.map(|item| FromPlugin { plugin: of.plugin.clone(), item }))
}

/// The server's answer at `uri`, waited for no longer than [`WAIT`] where
/// there's one `here`; one that failed is none.
async fn asked(f: &Follow, uri: &Uri, here: bool) -> Result<reqwest::Response, NoAnswer> {
    let asked = f.ask(f.call(Method::GET, path_of(uri)));
    let r = match here {
        true => tokio::time::timeout(WAIT, asked).await.unwrap_or_else(|_| Err(NoAnswer::late()))?,
        false => asked.await?,
    };
    if r.status().is_server_error() {
        return Err(NoAnswer::gateway(r.status()));
    }
    Ok(r)
}

/// The place `here` sent, if it waits: whether it still does, and whether
/// the server answers.
async fn sent_first(s: &AppState, f: &Follow, here: Option<&Change>) -> (bool, bool) {
    let Some(c) = here else { return (false, true) };
    match waiting(s, f, c).await {
        Ok(Waits::Yes(_)) => {}
        Ok(_) => return (false, true),
        Err(_) => return (true, true),
    }
    match tokio::time::timeout(WAIT, send(s, f, c)).await {
        Ok(Ok(sent)) => (!matches!(sent, Sent::Settled(_)), true),
        Ok(Err(_)) | Err(_) => (true, false),
    }
}

/// The server's answer `r`, with the place still `waiting` here in its
/// order; none waiting, the latest there is kept here.
async fn theirs(
    s: &AppState,
    f: &Follow,
    of: &ItemKey,
    user: &str,
    r: reqwest::Response,
    waiting: Option<FromPlugin<ProgressItem>>,
) -> Response {
    let mut there: MergedProgress = match crate::body::json(r, PLUGIN_ANSWER_MAX).await {
        Ok(there) => there,
        Err(e) => return error(StatusCode::BAD_GATEWAY, format!("{}: {e}", f.host())),
    };
    if let Some(waiting) = waiting {
        there.items.push(waiting);
        there.items.sort_by_key(|i| std::cmp::Reverse(i.item.last_at));
    } else if let Some(first) = there.items.first()
        && let Err(e) = learnt(s, f, of, user, first.item.clone()).await
    {
        tracing::warn!(error = %e, "the server's place isn't kept here");
    }
    Json(there).into_response()
}

/// Keeps `item`, unless it's what's here, or one was saved here since.
async fn learnt(s: &AppState, f: &Follow, of: &ItemKey, user: &str, item: ProgressItem) -> Result<(), String> {
    let key = key(user, &of.media_type, &of.item_id);
    let here = last(&s.store, &of.plugin, &f.owner, &key).await.map_err(stored)?;
    let Some(c) = here else { return take(s, f, of, user, item, 0).await };
    let same = Place::of(&c) == Some(Place::from_item(user, item.clone()));
    let since = item.last_at.is_some_and(|at| at < c.written_at) || !matches!(waiting(s, f, &c).await?, Waits::No);
    if same || since {
        return Ok(());
    }
    take(s, f, of, user, item, c.version).await
}
