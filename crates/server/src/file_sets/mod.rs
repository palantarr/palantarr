//! The files a plugin needs and doesn't ship ([`palantarr_sdk::FileSet`]),
//! kept for it: an admin approves a set once (`fetches.<set>`), with no
//! launcher, since nothing of it runs here; the plugin then asks for a file,
//! and the server fetches it from its address on the public internet, as
//! the plugin watches how far it's got. Its size and SHA-256 are checked
//! before anything reads it, and again the first time it's read after a
//! start. A set declared otherwise than approved is refused until approved
//! again.
//!
//! Kept in the data folder by plugin, set and digest; what's no longer
//! declared goes as the new set is approved, all of it as it's revoked or
//! its plugin removed.
//!
//! On a device, one that nobody decided on there is its server's to approve
//! and to hand over ([`followed`]).

pub(crate) mod followed;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_api::{FileSetView, PluginGrantView};
use palantarr_sdk::{
    FileSet, Manifest, SetFile, SetFileState,
    disk::discard,
    outbound::{self, Reach},
    sync::Locked as _,
    under_way::UnderWay,
};
use palantarr_store::broker_grants::{CapabilityGrant, ProgramApproval};
use sha2::{Digest as _, Sha256};
use tokio::{io::AsyncSeekExt as _, sync::Semaphore};

use self::followed::There;
use crate::{
    api::{AppState, error, refused},
    auth::PluginCaller,
    broker::calling,
    program_downloads,
    programs::Refused,
};

/// How many files are fetched at once, every plugin's.
const AT_ONCE: usize = 2;

/// Where sets' files are kept, and how the ones being fetched are
/// going. Without a data folder, none are.
#[derive(Clone, Default)]
pub struct FileSets(Option<Arc<Kept>>);

struct Kept {
    dir: PathBuf,
    source: Source,
    /// By where each will be kept: those being fetched, and those that failed.
    going: Mutex<BTreeMap<PathBuf, Going>>,
    /// The last fetch's number.
    last: AtomicU64,
    /// Those found to be what their digest says since the server started.
    checked: Mutex<BTreeSet<PathBuf>>,
    turns: Semaphore,
}

#[derive(Clone, Debug)]
enum Going {
    /// By the fetch of this number, so much of it there.
    Fetching(u64, u64),
    Failed(String),
}

/// Where files are fetched from.
#[derive(Clone)]
enum Source {
    /// Its own address, on the public internet, every redirect included.
    Public,
    /// This server, by its address's path (tests).
    StandIn(String),
}

impl Source {
    /// The address `url` is fetched from, and with what.
    fn of(&self, url: &str) -> Result<(reqwest::Client, String), String> {
        let parsed = reqwest::Url::parse(url).map_err(|e| format!("{url}: {e}"))?;
        match self {
            Source::Public if outbound::url_reaches(&parsed, Reach::Public) => {
                Ok((crate::oci::public().clone(), url.to_owned()))
            }
            Source::Public => Err(format!("{url} isn't on the public internet")),
            Source::StandIn(base) => Ok((reqwest::Client::new(), format!("{base}{}", parsed.path()))),
        }
    }
}

impl FileSets {
    /// Kept in `dir`, fetched from the public internet alone.
    pub fn keeping_in(dir: impl Into<PathBuf>) -> Self {
        Self::fetching(dir.into(), Source::Public)
    }

    /// Kept in `dir`, each fetched from `server` by its address's path, in
    /// place of its address: for tests.
    pub fn fetched_from(dir: impl Into<PathBuf>, server: impl Into<String>) -> Self {
        Self::fetching(dir.into(), Source::StandIn(server.into()))
    }

    fn fetching(dir: PathBuf, source: Source) -> Self {
        // What a server stopped midway left half fetched.
        if let Err(e) = removed(&dir, &|name| name.starts_with('.')) {
            tracing::warn!(folder = %dir.display(), error = %e, "half-fetched files not removed");
        }
        let (going, checked, turns) = (Mutex::default(), Mutex::default(), Semaphore::new(AT_ONCE));
        FileSets(Some(Arc::new(Kept { dir, source, going, last: AtomicU64::new(0), checked, turns })))
    }

    /// Whether a file of this digest and size is kept for `plugin`'s `set`.
    pub(crate) fn has(&self, plugin: &str, set: &str, sha256: &str, size: u64) -> bool {
        let Some(kept) = &self.0 else { return false };
        std::fs::metadata(kept.dir.join(plugin).join(set).join(sha256)).is_ok_and(|m| m.len() == size)
    }

    /// Forgets every file of `plugin`'s, or of its one `set`.
    pub async fn forget(&self, plugin: &str, set: Option<&str>) {
        if let Some(kept) = &self.0 {
            let folder = set.map_or_else(|| kept.dir.join(plugin), |s| kept.dir.join(plugin).join(s));
            kept.remove(&folder, |_| true).await;
        }
    }
}

impl Kept {
    fn at(&self, plugin: &str, set: &str, file: &SetFile) -> PathBuf {
        self.dir.join(plugin).join(set).join(&file.sha256)
    }

    /// How much of `file`, kept at `at`, is there.
    async fn state(&self, file: &SetFile, at: &Path) -> SetFileState {
        let size = file.size;
        // Before looking whether it's held: one fetched in between would be
        // neither held nor being fetched.
        let going = self.going.locked().get(at).cloned();
        if let Some(Going::Fetching(_, got)) = going {
            return SetFileState { got, size, fetching: true, ..Default::default() };
        }
        let unread = match self.held(file, at).await {
            Ok(true) => return SetFileState { held: true, got: size, size, ..Default::default() },
            Ok(false) => None,
            Err(why) => Some(why),
        };
        let failed = match going {
            Some(Going::Failed(why)) => Some(why),
            _ => unread,
        };
        SetFileState { size, failed, ..Default::default() }
    }

    /// Whether `file` is at `at`, whole and as its digest says: read
    /// through once a run of the server. One that isn't is removed; one that
    /// can't be read now stays as it is, and why is said.
    async fn held(&self, file: &SetFile, at: &Path) -> Result<bool, String> {
        let there = match tokio::fs::metadata(at).await {
            Ok(there) => there,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(unread(at, &e)),
        };
        if there.len() == file.size && self.checked.locked().contains(at) {
            return Ok(true);
        }
        let read = at.to_owned();
        let read = tokio::task::spawn_blocking(move || program_downloads::sha256_of(&read)).await;
        let sha256 = read.map_err(std::io::Error::other).and_then(|read| read).map_err(|e| unread(at, &e))?;
        if sha256 == file.sha256 {
            self.checked.locked().insert(at.to_owned());
            return Ok(true);
        }
        tracing::warn!(path = %at.display(), "a set's file isn't what its digest says: removed, to be fetched again");
        if let Err(e) = tokio::fs::remove_file(at).await {
            tracing::warn!(path = %at.display(), error = %e, "it couldn't be removed: the one fetched takes its place");
        }
        Ok(false)
    }

    /// Fetches `file` to `at`, unless it's being fetched.
    fn fetch(self: &Arc<Self>, plugin: &str, set: &str, file: SetFile, at: PathBuf, there: Option<There>) {
        let fetch = self.last.fetch_add(1, Ordering::Relaxed);
        {
            let mut going = self.going.locked();
            if matches!(going.get(&at), Some(Going::Fetching(..))) {
                return;
            }
            going.insert(at.clone(), Going::Fetching(fetch, 0));
        }
        let (kept, plugin, set) = (self.clone(), plugin.to_owned(), set.to_owned());
        let under_way = UnderWay::new({
            let (kept, at) = (self.clone(), at.clone());
            move |why| {
                let mut going = kept.going.locked();
                if is_going(&going, &at, fetch) {
                    tracing::warn!(file = %at.display(), %why, "file not fetched");
                    going.insert(at, Going::Failed(why));
                }
            }
        });
        tokio::spawn(async move {
            // Named first, so whatever holds a lock is gone before it.
            let under_way = under_way;
            let _turn = kept.turns.acquire().await;
            let done = kept.fetched(&file, &at, fetch, there.as_ref()).await;
            let SetFile { path, url, size, .. } = &file;
            let mut going = kept.going.locked();
            if !is_going(&going, &at, fetch) {
                if let Ok(part) = &done {
                    discard(part);
                }
                tracing::info!(%plugin, %set, file = %path, "file no longer wanted");
                return;
            }
            let done = done.and_then(|part| {
                std::fs::rename(&part, &at).map_err(|e| {
                    discard(&part);
                    unkept(&e)
                })
            });
            match done {
                Ok(()) => {
                    kept.checked.locked().insert(at.clone());
                    going.remove(&at);
                    tracing::info!(%plugin, %set, file = %path, %url, size, "file fetched");
                }
                Err(why) => {
                    tracing::warn!(%plugin, %set, file = %path, %url, %why, "file not fetched");
                    going.insert(at, Going::Failed(why));
                }
            }
            drop(going);
            under_way.over();
        });
    }

    /// `file` fetched by `fetch`, checked, beside where it's kept (`at`):
    /// an error once it's no longer wanted. From the server followed, if
    /// it's had from `there`.
    async fn fetched(&self, file: &SetFile, at: &Path, fetch: u64, there: Option<&There>) -> Result<PathBuf, String> {
        if !is_going(&self.going.locked(), at, fetch) {
            return Err("it's no longer wanted".into());
        }
        let folder = at.parent().ok_or("it has no folder")?;
        tokio::fs::create_dir_all(folder).await.map_err(|e| unkept(&e))?;
        let part = program_downloads::beside(at);
        let got = |got| {
            let mut going = self.going.locked();
            if is_going(&going, at, fetch) {
                going.insert(at.to_owned(), Going::Fetching(fetch, got));
            }
        };
        let done = if let Some(there) = there {
            there.fetched(file, &part, &got).await
        } else {
            let (http, from) = self.source.of(&file.url)?;
            let pin = program_downloads::Pin { url: &from, sha256: &file.sha256, size: Some(file.size) };
            program_downloads::download(&http, pin, &part, &got).await
        };
        if done.is_err() || !is_going(&self.going.locked(), at, fetch) {
            discard(&part);
        }
        done.map(|_| part)
    }

    /// Removes the files in `folder` (and the folders in it) that `goes`
    /// says to by their names, and it once it's empty. One being fetched is
    /// no longer.
    async fn remove(&self, folder: &Path, goes: impl Fn(&str) -> bool + Send + 'static) {
        let stays =
            |at: &PathBuf| !at.starts_with(folder) || !at.file_name().is_some_and(|name| goes(&name.to_string_lossy()));
        self.checked.locked().retain(&stays);
        self.going.locked().retain(|at, _| stays(at));
        // One half fetched is its own fetch's to remove.
        let goes = move |name: &str| !name.starts_with('.') && goes(name);
        let root = folder.to_owned();
        let removed = tokio::task::spawn_blocking(move || removed(&root, &goes)).await;
        match removed {
            Ok(Err(e)) => tracing::warn!(folder = %folder.display(), error = %e, "sets' files not removed"),
            Err(e) => tracing::warn!(folder = %folder.display(), error = %e, "sets' files not removed"),
            Ok(Ok(())) => {}
        }
    }
}

/// Whether the file kept at `at` is still being fetched by `fetch`.
fn is_going(going: &BTreeMap<PathBuf, Going>, at: &Path, fetch: u64) -> bool {
    matches!(going.get(at), Some(Going::Fetching(by, _)) if *by == fetch)
}

/// Says that the file kept at `at` can't be read now, and why.
fn unread(at: &Path, e: &std::io::Error) -> String {
    tracing::warn!(path = %at.display(), error = %e, "a set's file can't be read: left as it is");
    format!("its copy on the server can't be read: {e}")
}

fn unkept(e: &std::io::Error) -> String {
    format!("it can't be kept on the server: {e}")
}

fn removed(folder: &Path, goes: &dyn Fn(&str) -> bool) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            removed(&entry.path(), goes)?;
        } else if goes(&entry.file_name().to_string_lossy()) {
            std::fs::remove_file(entry.path())?;
        }
    }
    // told: it isn't empty, something stays.
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

// --- Approving ---

/// The approval of a plugin's file set.
pub fn fetches_grant(set: &str) -> String {
    format!("{}{set}", Manifest::FETCHES_APPROVAL)
}

/// The digest of `set`'s files as declared: what's approved.
fn declared(set: &FileSet) -> String {
    hex::encode(Sha256::digest(serde_json::to_vec(&set.files).expect("files serialize")))
}

/// `grant`, for `set`, with what the admin approving it is shown of its files.
pub fn shown(set: &FileSet, grant: PluginGrantView, stored: &[CapabilityGrant]) -> PluginGrantView {
    let approved = stored.iter().find(|g| g.consumer == grant.consumer && g.capability == grant.capability);
    let changed = approved.is_some_and(|g| g.approved && !approves(g, set));
    let hosts = set.files.iter().filter_map(|f| Some(reqwest::Url::parse(&f.url).ok()?.host_str()?.to_owned()));
    let from: BTreeSet<String> = hosts.collect();
    let files = FileSetView { count: set.files.len(), size: set.size(), from: from.into_iter().collect(), changed };
    PluginGrantView { effective_allowed: grant.effective_allowed && !changed, files: Some(files), ..grant }
}

/// Whether `grant` approves `set`'s files as declared now.
fn approves(grant: &CapabilityGrant, set: &FileSet) -> bool {
    grant.approved && grant.program.as_ref().is_some_and(|a| a.declared == declared(set))
}

/// What `consumer`'s set `name` is approved as: nothing is fetched by it.
/// Those kept that it no longer names go.
pub async fn approval(s: &AppState, consumer: &str, name: &str) -> Result<ProgramApproval, Refused> {
    let Some(set) = s.registry.find(consumer).and_then(|p| p.manifest.file_set(name).cloned()) else {
        return Err(Box::new(error(StatusCode::NOT_FOUND, format!("{consumer} declares no file set {name:?}"))));
    };
    let Some(kept) = &s.file_sets.0 else {
        return Err(Box::new(error(StatusCode::UNPROCESSABLE_ENTITY, NOWHERE)));
    };
    let named: BTreeSet<String> = set.files.iter().map(|f| f.sha256.clone()).collect();
    kept.remove(&kept.dir.join(consumer).join(name), move |name| !named.contains(name)).await;
    let sha256 = declared(&set);
    Ok(ProgramApproval { path: String::new(), sha256: sha256.clone(), declared: sha256 })
}

const NOWHERE: &str = "this server has no folder to keep a plugin's files in: set PALANTARR_DATA_DIR";

/// Why `plugin` may not have `set`'s files, unless it's approved as
/// declared now.
async fn unapproved(s: &AppState, plugin: &str, set: &FileSet) -> Option<Response> {
    let capability = fetches_grant(&set.name);
    let (name, how) = (&set.name, "an admin approves it on the Plugins page");
    let why = match s.store.grant(plugin, &capability).await {
        Err(e) => return Some(crate::plugin_store::store_failed(e)),
        Ok(Some(g)) if approves(&g, set) => {
            return None;
        }
        Ok(Some(g)) if g.approved => format!("{plugin}'s {name} changed since it was approved: {how} again"),
        Ok(Some(_)) => format!("an admin revoked {plugin}'s {name}"),
        Ok(None) => format!("{plugin}'s {name} isn't approved yet: {how}"),
    };
    tracing::warn!(%plugin, set = %name, %why, "file refused");
    Some(refused(capability, why))
}

// --- The plugin port ---

/// The routes on the plugin port ([`followed::routes`] are the app's).
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/file-sets/{set}/state/{*path}", get(state).post(fetch))
        .route("/api/v1/file-sets/{set}/files/{*path}", get(read))
}

type At = UrlPath<(String, String)>;

/// A file the calling plugin may have: where it's kept.
struct Asked {
    kept: Arc<Kept>,
    plugin: String,
    set: String,
    file: SetFile,
    at: PathBuf,
    /// The server followed's, on a device it's had from there.
    there: Option<There>,
}

impl Asked {
    /// Fetches it, unless it's here or being fetched: how much of it is there.
    async fn fetched(&self) -> SetFileState {
        if self.kept.held(&self.file, &self.at).await != Ok(true) {
            let (file, at, there) = (self.file.clone(), self.at.clone(), self.there.clone());
            self.kept.fetch(&self.plugin, &self.set, file, at, there);
        }
        self.kept.state(&self.file, &self.at).await
    }
}

/// The file at `path` of the calling plugin's `set`, as it declares it
/// now and an admin approved.
async fn asked(s: &AppState, caller: &PluginCaller, set: &str, path: &str) -> Result<Asked, Refused> {
    allowed(s, &calling(s, caller)?.manifest, set, path).await
}

/// The file at `path` of the plugin of `m`'s `set`, as it declares it
/// now and an admin approved, here or on the server this one follows (which
/// says so as it's asked for it).
async fn allowed(s: &AppState, m: &Manifest, set: &str, path: &str) -> Result<Asked, Refused> {
    let missing = || Box::new(error(StatusCode::NOT_FOUND, format!("{} declares no file {path:?} of {set:?}", m.id)));
    let declared = m.file_set(set).ok_or_else(missing)?;
    let file = declared.file(path).ok_or_else(missing)?.clone();
    let there = match &s.follows {
        Some(f) if followed::undecided(s, &m.id, set).await => Some(There::new(f, &m.id, set, path)),
        _ => None,
    };
    if there.is_none()
        && let Some(refused) = unapproved(s, &m.id, declared).await
    {
        return Err(Box::new(refused));
    }
    let kept = s.file_sets.0.clone().ok_or_else(|| Box::new(error(StatusCode::NOT_IMPLEMENTED, NOWHERE)))?;
    let at = kept.at(&m.id, set, &file);
    Ok(Asked { kept, plugin: m.id.clone(), set: set.to_owned(), file, at, there })
}

/// `GET /api/v1/file-sets/{set}/state/{path}`: how much of it is there.
async fn state(caller: PluginCaller, State(s): State<AppState>, UrlPath((set, path)): At) -> Response {
    match asked(&s, &caller, &set, &path).await {
        Ok(a) => Json(a.kept.state(&a.file, &a.at).await).into_response(),
        Err(refused) => *refused,
    }
}

/// `POST /api/v1/file-sets/{set}/state/{path}`: fetches it, unless it's
/// here or being fetched: how much of it is there.
async fn fetch(caller: PluginCaller, State(s): State<AppState>, UrlPath((set, path)): At) -> Response {
    match asked(&s, &caller, &set, &path).await {
        Ok(a) => Json(a.fetched().await).into_response(),
        Err(refused) => *refused,
    }
}

/// `GET /api/v1/file-sets/{set}/files/{path}`: it, or the part `Range`
/// asks for.
async fn read(
    caller: PluginCaller,
    State(s): State<AppState>,
    UrlPath((set, path)): At,
    headers: HeaderMap,
) -> Response {
    match asked(&s, &caller, &set, &path).await {
        Ok(a) => handed(&a, &headers).await,
        Err(refused) => *refused,
    }
}

/// `asked`, once it's here, or the part `headers` ask for.
async fn handed(asked: &Asked, headers: &HeaderMap) -> Response {
    let Asked { kept, file, at, .. } = asked;
    let path = &file.path;
    match kept.held(file, at).await {
        Ok(true) => {}
        Ok(false) => {
            return error(StatusCode::NOT_FOUND, format!("{path} isn't here yet: ask for it to be fetched"));
        }
        Err(why) => return error(StatusCode::INTERNAL_SERVER_ERROR, format!("{path}: {why}")),
    }
    part_of(at, path, file.size, headers).await
}

/// The file at `at`, `size` bytes, called `path` in what's said of it, or the
/// part `headers` ask for.
pub(crate) async fn part_of(at: &Path, path: &str, size: u64, headers: &HeaderMap) -> Response {
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let Ok(range) = palantarr_sdk::http::byte_range(range, size) else {
        let past = [(header::CONTENT_RANGE, format!("bytes */{size}"))];
        return (StatusCode::RANGE_NOT_SATISFIABLE, past).into_response();
    };
    let (start, end) = range.unwrap_or((0, size - 1));
    let opened = async {
        let mut opened = tokio::fs::File::open(at).await?;
        opened.seek(std::io::SeekFrom::Start(start)).await?;
        std::io::Result::Ok(opened)
    };
    let opened = match opened.await {
        Ok(opened) => opened,
        Err(e) => {
            tracing::warn!(path = %at.display(), error = %e, "file not read");
            return error(StatusCode::INTERNAL_SERVER_ERROR, format!("{path} can't be read: see the server log"));
        }
    };
    let length = end - start + 1;
    let body = Body::from_stream(crate::body::taken(crate::offline::read(opened, length, ())));
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
        (header::CONTENT_LENGTH, length.to_string()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
    ];
    match range {
        None => (headers, body).into_response(),
        Some(_) => {
            let part = [(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))];
            (StatusCode::PARTIAL_CONTENT, headers, part, body).into_response()
        }
    }
}
