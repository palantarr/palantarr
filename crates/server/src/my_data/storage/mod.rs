//! Copies of all that's a user's, kept in storage of their own: each links
//! theirs, says when and how many, and turns it off. A plugin offering
//! `service::OWN_STORAGE` reaches it; the link is sealed, its user's alone,
//! and never told back but for what isn't a secret in it.
//!
//! What's kept of one is in [`links`], how it's reached in [`remote`], a
//! copy made in [`copying`] by the names in [`names`], when in [`tending`],
//! and one read back in [`bringing`].

mod bringing;
mod copying;
mod links;
mod names;
mod remote;
mod tending;

use axum::{
    Json, Router,
    extract::{FromRequestParts, Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use chrono::Utc;
use palantarr_api::own_storage::{
    BringCopy, ChangeStorage, CopyOptions, CopyWhen, FailingStorage, KeptCopies, LinkStorage, LinkedStorage,
    OwnStorages, StorageOffer, StorageTrouble,
};
use palantarr_sdk::StorageKind;
use palantarr_store::user_storage::UserStorage;

pub use self::{copying::Copies, tending::run};
use self::{
    links::{Link, kept, text},
    remote::Remote,
};
use super::{parts::LeaveOut, telling, themselves, turn};
use crate::{
    api::{AppState, error},
    auth::User,
    body::CallFailed,
    plugin_store::store_failed,
    sent::Sent,
    users::{Can, ToKeepSettings},
};

/// The most a user may link.
const LINKED_MAX: usize = 10;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/my-data/storage", get(all).post(link))
        .route("/api/v1/my-data/storage/trouble", get(trouble))
        .route("/api/v1/my-data/storage/{id}", patch(change).delete(unlink))
        .route("/api/v1/my-data/storage/{id}/copy", post(copy_now))
        .route("/api/v1/my-data/storage/{id}/copies", get(copies))
        .route("/api/v1/my-data/storage/{id}/bring", post(bring))
}

/// The one of `user`'s asked for: another's isn't there.
#[allow(clippy::result_large_err)]
async fn theirs(s: &AppState, user: &User, id: &str) -> Result<UserStorage, Response> {
    themselves(user)?;
    let all = s.store.storage_of(&user.id).await.map_err(store_failed)?;
    all.into_iter().find(|o| o.id == id).ok_or_else(|| error(StatusCode::NOT_FOUND, "that storage isn't linked"))
}

/// Whoever asks, who may keep settings, and the storage of theirs the path
/// names.
struct Theirs(User, UserStorage);

impl FromRequestParts<AppState> for Theirs {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, s: &AppState) -> Result<Self, Response> {
        let Can(user, _) = Can::<ToKeepSettings>::from_request_parts(parts, s).await?;
        let Path(id) = Path::<String>::from_request_parts(parts, s).await.map_err(IntoResponse::into_response)?;
        let one = theirs(s, &user, &id).await?;
        Ok(Theirs(user, one))
    }
}

fn shown(s: &AppState, one: &UserStorage) -> LinkedStorage {
    let link = Link::open(s.sealer.as_ref(), one);
    LinkedStorage { running: s.copies.now(&one.owner, &one.id), ..links::shown(one, link.as_ref(), Utc::now()) }
}

/// Refuses what couldn't be done with it, in the plugin's words.
fn undone(e: CallFailed) -> Response {
    error(StatusCode::UNPROCESSABLE_ENTITY, e.error)
}

/// `GET /api/v1/my-data/storage`: what can be linked, and what is.
async fn all(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>) -> Response {
    if let Err(r) = themselves(&user) {
        return r;
    }
    let linked = match s.store.storage_of(&user.id).await {
        Ok(linked) => linked,
        Err(e) => return store_failed(e),
    };
    let mut said = OwnStorages { linked: linked.iter().map(|one| shown(&s, one)).collect(), ..Default::default() };
    if s.sealer.is_none() {
        said.closed = Some("this server has no key to keep a sign-in under: an admin sets PALANTARR_SECRET_KEY".into());
    }
    let plugins = remote::reaching(&s).await;
    let asked = plugins.iter().map(|p| remote::kinds(&s, p));
    for (p, kinds) in plugins.iter().zip(futures::future::join_all(asked).await) {
        match kinds {
            Ok(k) => said.offered.push(StorageOffer {
                plugin: p.manifest.id.clone(),
                name: p.manifest.name.clone(),
                kinds: k.kinds,
                not_ready: k.not_ready,
            }),
            Err(e) => said.unasked.push(e.of(p.manifest.id.clone())),
        }
    }
    Json(said).into_response()
}

async fn kind_of(s: &AppState, plugin: &str, kind: &str) -> Result<StorageKind, CallFailed> {
    let on = remote::reaching(s).await.into_iter().find(|p| p.manifest.id == plugin);
    let p = on.ok_or_else(|| format!("{plugin} isn't running, or an admin turned it off"))?;
    let said = remote::kinds(s, &p).await?;
    if let Some(why) = said.not_ready {
        return Err(why.into());
    }
    let found = said.kinds.into_iter().find(|k| k.id == kind);
    Ok(found.ok_or_else(|| format!("{} doesn't reach that kind of storage", p.manifest.name))?)
}

/// Whether what's put there comes back as it was, and goes: the link as
/// the storage left it.
async fn tried(s: &AppState, plugin: &str, id: &str, link: Link) -> Result<Link, CallFailed> {
    let remote = Remote::open(s, plugin, &link.to).await?;
    let went = trial(&remote, &names::trial(id)).await;
    let changed = remote.close().await.changed;
    went?;
    Ok(link.renewed(changed).unwrap_or(link))
}

async fn trial(remote: &Remote, path: &str) -> Result<(), CallFailed> {
    let said = format!("palantarr made sure it can keep copies here, {}. It can be deleted.\n", Utc::now());
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let _ = tx.send(Ok(said.clone().into())).await;
    drop(tx);
    remote.put(path, said.len() as u64, rx).await?;
    let (mut reading, mut back) = (remote.get(path).await?, vec![]);
    while let Some(part) = reading.next().await? {
        back.extend_from_slice(&part);
        if back.len() > said.len() {
            break;
        }
    }
    remote.remove(path).await?;
    if back == said.as_bytes() { Ok(()) } else { Err("a file put there came back as another".to_owned().into()) }
}

/// `options` as they may be.
fn within(options: CopyOptions) -> CopyOptions {
    let leave_out = LeaveOut::of(options.leave_out).into();
    CopyOptions { keep: options.keep.clamp(1, CopyOptions::KEEP_MAX), leave_out, ..options }
}

/// Whether a copy by `new` holds or is something else than one by `old`.
fn copies_differ(old: &CopyOptions, new: &CopyOptions) -> bool {
    (old.form, &old.leave_out) != (new.form, &new.leave_out)
}

/// `POST /api/v1/my-data/storage`: links one, once it's seen to work, and
/// begins its first copy.
async fn link(
    Can(user, _): Can<ToKeepSettings>,
    State(s): State<AppState>,
    Sent(asked): Sent<LinkStorage>,
) -> Response {
    if let Err(r) = themselves(&user) {
        return r;
    }
    let Some(sealer) = s.sealer.clone() else {
        return error(StatusCode::CONFLICT, "this server has no key to keep a sign-in under (PALANTARR_SECRET_KEY)");
    };
    match s.store.storage_of(&user.id).await {
        Ok(all) if all.len() >= LINKED_MAX => {
            return error(StatusCode::CONFLICT, format!("at most {LINKED_MAX} can be linked: unlink one first"));
        }
        Ok(_) => {}
        Err(e) => return store_failed(e),
    }
    let kind = match kind_of(&s, &asked.plugin, &asked.kind).await {
        Ok(kind) => kind,
        Err(e) => return undone(e),
    };
    let filled = match Link::filled(&kind, &asked.values, None) {
        Ok(filled) => filled,
        Err(why) => return error(StatusCode::UNPROCESSABLE_ENTITY, why),
    };
    let options = within(asked.options);
    let mut random = [0u8; 6];
    getrandom::fill(&mut random).expect("the OS has randomness");
    let id = &hex::encode(random);
    let link = match tried(&s, &asked.plugin, id, filled).await {
        Ok(link) => link,
        Err(e) => return undone(e),
    };
    let one = UserStorage {
        owner: user.id.clone(),
        id: id.to_owned(),
        plugin: asked.plugin,
        link: link.seal(&sealer, &user.id, id),
        options: text(&options),
        state: "{}".into(),
    };
    if let Err(e) = s.store.add_storage(&one).await {
        return store_failed(e);
    }
    crate::telemetry::audit(&user.id, "my_data.storage.link", "storage", id, &one.plugin);
    if options.when != CopyWhen::Asked {
        begin(&s, user, one.clone());
    }
    (StatusCode::CREATED, Json(shown(&s, &one))).into_response()
}

/// Begins a copy, on its own: `false`, one is being made.
fn begin(s: &AppState, user: User, one: UserStorage) -> bool {
    let Some(making) = s.copies.begin(&one.owner, &one.id) else { return false };
    let s = s.clone();
    tokio::spawn(async move { copying::copy(&s, &user, &one, making).await });
    true
}

/// `PATCH /api/v1/my-data/storage/{id}`: another sign-in, seen to work, or
/// when and how.
async fn change(Theirs(user, one): Theirs, State(s): State<AppState>, Sent(asked): Sent<ChangeStorage>) -> Response {
    if let Some(values) = asked.values
        && let Err(r) = relinked(&s, &one, &values).await
    {
        return r;
    }
    if let Some(options) = asked.options
        && let Err(e) = as_asked(&s, &one, &within(options)).await
    {
        return store_failed(e);
    }
    crate::telemetry::audit(&user.id, "my_data.storage.change", "storage", &one.id, &one.plugin);
    match theirs(&s, &user, &one.id).await {
        Ok(one) => Json(shown(&s, &one)).into_response(),
        Err(r) => r,
    }
}

/// Keeps `options`: a copy being made that has something else in it stops,
/// and one as it's now to be is due.
async fn as_asked(s: &AppState, one: &UserStorage, options: &CopyOptions) -> palantarr_store::Result<()> {
    s.store.set_storage_options(&one.owner, &one.id, &text(options)).await?;
    if copies_differ(&kept(&one.options), options) {
        look_again(s, one).await?;
    }
    Ok(())
}

/// Stops the copy being made, if any; another is due.
async fn look_again(s: &AppState, one: &UserStorage) -> palantarr_store::Result<()> {
    s.copies.stop(&one.owner, &one.id);
    let state = links::State { failed: None, checked_at: None, ..kept(&one.state) };
    s.store.set_storage_state(&one.owner, &one.id, &text(&state)).await
}

#[allow(clippy::result_large_err)]
async fn relinked(
    s: &AppState,
    one: &UserStorage,
    values: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<(), Response> {
    let refused = |why: String| error(StatusCode::UNPROCESSABLE_ENTITY, why);
    let sealer = s.sealer.as_ref();
    let was = Link::open(sealer, one).map_err(refused)?;
    let kind = kind_of(s, &one.plugin, &was.to.kind).await.map_err(undone)?;
    let filled = Link::filled(&kind, values, Some(&was)).map_err(refused)?;
    let link = tried(s, &one.plugin, &one.id, filled).await.map_err(undone)?;
    s.copies.stop(&one.owner, &one.id);
    let sealed = sealer.map(|k| link.seal(k, &one.owner, &one.id)).unwrap_or_default();
    match s.store.relink_storage(&one.owner, &one.id, &one.link, &sealed).await {
        Ok(true) => {}
        Ok(false) => return Err(error(StatusCode::CONFLICT, "it changed meanwhile: try again")),
        Err(e) => return Err(store_failed(e)),
    }
    // What failed was the sign-in before: it's looked at again now.
    look_again(s, one).await.map_err(store_failed)
}

/// `DELETE /api/v1/my-data/storage/{id}`: forgets it; the copies there are
/// left.
async fn unlink(Can(user, _): Can<ToKeepSettings>, State(s): State<AppState>, Path(id): Path<String>) -> Response {
    if let Err(r) = themselves(&user) {
        return r;
    }
    s.copies.stop(&user.id, &id);
    match s.store.remove_storage(&user.id, &id).await {
        Ok(true) => {
            crate::telemetry::audit(&user.id, "my_data.storage.unlink", "storage", &id, "");
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "that storage isn't linked"),
        Err(e) => store_failed(e),
    }
}

/// `POST /api/v1/my-data/storage/{id}/copy`: begins a copy now.
async fn copy_now(Theirs(user, one): Theirs, State(s): State<AppState>) -> Response {
    begin(&s, user, one.clone());
    (StatusCode::ACCEPTED, Json(shown(&s, &one))).into_response()
}

/// `GET /api/v1/my-data/storage/{id}/copies`: the whole ones there.
async fn copies(Theirs(_, one): Theirs, State(s): State<AppState>) -> Response {
    let read = async {
        let link = Link::open(s.sealer.as_ref(), &one)?;
        let remote = Remote::open(&s, &one.plugin, &link.to).await?;
        let files = remote.files(None, Some(2)).await;
        copying::renew(&s, &one, &link, remote).await;
        Ok(names::there(files?.iter().map(|f| f.path.as_str()), &one.id).whole)
    };
    match read.await {
        Ok(copies) => Json(KeptCopies { copies }).into_response(),
        Err(e) => undone(e),
    }
}

/// `POST /api/v1/my-data/storage/{id}/bring`: a copy there, brought back as
/// an archive sent here is; NDJSON, a `BringLine` each.
async fn bring(Theirs(user, one): Theirs, State(s): State<AppState>, Sent(asked): Sent<BringCopy>) -> Response {
    let Some((copy, _)) = names::read(&asked.copy) else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "that isn't the name of a copy");
    };
    let turn = match turn(&s, &user) {
        Ok(turn) => turn,
        Err(r) => return r,
    };
    crate::telemetry::audit(&user.id, "my_data.storage.bring", "storage", &one.id, &one.plugin);
    telling(turn, async move |tx| {
        let link = Link::open(s.sealer.as_ref(), &one)?;
        let remote = Remote::open(&s, &one.plugin, &link.to).await.map_err(|e| e.error)?;
        let path = s.archives.made_for(&s.store, &user.id).await.map_err(|e| bringing::kept(&e))?;
        let fetched = bringing::fetch(&remote, &copy, (&s.store, &path), &tx).await;
        copying::renew(&s, &one, &link, remote).await;
        if let Err(why) = fetched {
            s.archives.remove(&s.store, &user.id).await;
            return Err(why);
        }
        super::bring_sent(&s, &user, &tx).await
    })
}

/// `GET /api/v1/my-data/storage/trouble`: what they should know of it,
/// wherever they are.
async fn trouble(user: User, State(s): State<AppState>) -> Response {
    if themselves(&user).is_err() || !user.may("own_settings") {
        return Json(StorageTrouble::default()).into_response();
    }
    match troubled(&s, &user).await {
        Ok(said) => Json(said).into_response(),
        Err(e) => store_failed(e),
    }
}

/// Whether a plugin here reaches storage now: not one waiting for an admin.
async fn ready(s: &AppState) -> bool {
    for p in remote::reaching(s).await {
        if remote::kinds(s, &p).await.is_ok_and(|k| k.not_ready.is_none() && !k.kinds.is_empty()) {
            return true;
        }
    }
    false
}

async fn troubled(s: &AppState, user: &User) -> palantarr_store::Result<StorageTrouble> {
    let linked = s.store.storage_of(&user.id).await?;
    if linked.is_empty() {
        let kept = s.store.files_of(&user.id).await?.0 > 0 || !s.store.held_of(&user.id).await?.is_empty();
        return Ok(StorageTrouble { uncopied: kept && s.sealer.is_some() && ready(s).await, failing: vec![] });
    }
    let now = Utc::now();
    let failing = linked.iter().filter_map(|one| {
        let failed = kept::<links::State>(&one.state).failed.filter(|f| f.refused || f.long(now))?;
        let label = Link::open(s.sealer.as_ref(), one).map_or_else(|_| one.plugin.clone(), |l| l.label);
        Some(FailingStorage { label, since: failed.since })
    });
    Ok(StorageTrouble { failing: failing.collect(), uncopied: false })
}
